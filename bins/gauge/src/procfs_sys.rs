//! Whole-machine `/proc`, `/sys`, PSI, zram, cgroup v2 controller, and `statvfs` edge readers
//! using explicit capability-bound directory file descriptors (`rustix::fs::openat`).

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use collet_proc::parse::{
    parse_cgroup_cpu_stat, parse_cgroup_io_stat, parse_cgroup_memory_max, parse_psi_resource,
    parse_zram_mm_stat,
};
use collet_proc::{
    CgroupPath, CgroupStats, MountUsage, PsiReading, PsiResource, ZramStats, ratio_bps,
};
use rustix::fs::{Dir, Mode, OFlags, openat};
use rustix::io::{Errno, read};

/// Capability-bound directory file descriptors minted strictly at `#[tauten::startup]`.
pub struct ProcDirCaps {
    pub proc_dir: OwnedFd,
    pub sys_dir: Option<OwnedFd>,
    pub etc_dir: Option<OwnedFd>,
}

/// Open a subdirectory relative to a capability directory fd (`O_RDONLY | O_DIRECTORY | O_CLOEXEC`).
pub fn open_subdir(dir: BorrowedFd<'_>, rel: &str) -> io::Result<OwnedFd> {
    openat(
        dir,
        rel,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io::Error::from)
}

/// Read up to `max_bytes` from a file relative to `dir` into reusable `buf`.
pub fn read_at_scratch(
    dir: BorrowedFd<'_>,
    rel: &str,
    buf: &mut Vec<u8>,
    max_bytes: usize,
) -> io::Result<usize> {
    buf.clear();
    let fd = openat(dir, rel, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty())
        .map_err(io::Error::from)?;
    let mut total: usize = 0;
    let mut chunk = [0u8; 4096];
    while total < max_bytes {
        let want = (max_bytes - total).min(chunk.len());
        let Some(slice) = chunk.get_mut(..want) else {
            break;
        };
        match read(&fd, &mut *slice) {
            Ok(0) => break,
            Ok(n) => {
                if let Some(read_bytes) = slice.get(..n) {
                    buf.extend_from_slice(read_bytes);
                }
                total = total.saturating_add(n);
            }
            Err(Errno::INTR) => continue,
            Err(e) => return Err(io::Error::from(e)),
        }
    }
    Ok(total)
}

/// Read a UTF-8 text file relative to `dir` into reusable `buf`.
pub fn read_text_at<'a>(
    dir: BorrowedFd<'_>,
    rel: &str,
    buf: &'a mut Vec<u8>,
    max_bytes: usize,
) -> io::Result<&'a str> {
    let _ = read_at_scratch(dir, rel, buf, max_bytes)?;
    core::str::from_utf8(buf).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-utf8"))
}

/// Collect entry names from a directory fd (skipping `.` and `..`).
pub fn list_dir_names(dir_fd: OwnedFd) -> Vec<String> {
    let Ok(mut iter) = Dir::read_from(dir_fd) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for entry in &mut iter {
        let Ok(ent) = entry else { continue };
        let Ok(s) = ent.file_name().to_str() else {
            continue;
        };
        if s != "." && s != ".." {
            names.push(s.to_string());
        }
    }
    names
}

fn read_single_psi(dir: BorrowedFd<'_>, name: &str, scratch: &mut Vec<u8>) -> Option<PsiResource> {
    let text = read_text_at(dir, name, scratch, 4096).ok()?;
    parse_psi_resource(text).ok()
}

/// Read `/proc/pressure/{cpu,memory,io}`, returning `PsiReading::default()` on WSL2/non-PSI kernels.
pub fn read_psi(proc_dir: BorrowedFd<'_>, scratch: &mut Vec<u8>) -> PsiReading {
    let Ok(pdir) = open_subdir(proc_dir, "pressure") else {
        return PsiReading::default();
    };
    PsiReading {
        cpu: read_single_psi(pdir.as_fd(), "cpu", scratch),
        memory: read_single_psi(pdir.as_fd(), "memory", scratch),
        io: read_single_psi(pdir.as_fd(), "io", scratch),
    }
}

/// Read and sum `/sys/block/zram*/mm_stat` across active zram devices (`None` if none present).
pub fn read_zram(sys_dir: BorrowedFd<'_>, scratch: &mut Vec<u8>) -> Option<ZramStats> {
    let block_fd = open_subdir(sys_dir, "block").ok()?;
    let names = list_dir_names(open_subdir(sys_dir, "block").ok()?);
    let mut found = false;
    let mut orig: u64 = 0;
    let mut compr: u64 = 0;
    for name in names {
        if !name.starts_with("zram") {
            continue;
        }
        let rel = format!("{name}/mm_stat");
        if let Ok(text) = read_text_at(block_fd.as_fd(), &rel, scratch, 1024)
            && let Ok(z) = parse_zram_mm_stat(text)
        {
            found = true;
            orig = orig.saturating_add(z.orig_data_bytes);
            compr = compr.saturating_add(z.compr_data_bytes);
        }
    }
    found.then_some(ZramStats {
        orig_data_bytes: orig,
        compr_data_bytes: compr,
    })
}

fn is_real_local_fs(fs_type: &str, mount_point: &str) -> bool {
    matches!(
        fs_type,
        "ext4" | "ext3" | "ext2" | "btrfs" | "xfs" | "zfs" | "f2fs" | "bcachefs" | "overlay"
    ) && (mount_point == "/"
        || mount_point == "/home"
        || mount_point == "/var"
        || mount_point == "/boot")
}

/// Query real local filesystems (`/`, `/home`, `/var`, `/boot`) via `rustix::fs::statvfs`.
pub fn read_mounts_statvfs(proc_dir: BorrowedFd<'_>, scratch: &mut Vec<u8>) -> Vec<MountUsage> {
    let Ok(text) = read_text_at(proc_dir, "self/mounts", scratch, 65_536) else {
        return Vec::new();
    };
    let mut seen: Vec<String> = Vec::new();
    let mut mounts: Vec<MountUsage> = Vec::new();
    for line in text.lines() {
        let mut iter = line.split_whitespace();
        let _dev = iter.next();
        let Some(mp) = iter.next() else { continue };
        let Some(fs_type) = iter.next() else { continue };
        if !is_real_local_fs(fs_type, mp) || seen.iter().any(|s| s == mp) {
            continue;
        }
        if let Ok(st) = rustix::fs::statvfs(mp) {
            let frsize = st.f_frsize;
            let total = st.f_blocks.saturating_mul(frsize);
            if total == 0 {
                continue;
            }
            let avail = st.f_bavail.saturating_mul(frsize).min(total);
            let free = st.f_bfree.saturating_mul(frsize).min(total);
            let used = total.saturating_sub(free);
            seen.push(mp.to_string());
            mounts.push(MountUsage {
                mount_point: mp.to_string(),
                fs_type: fs_type.to_string(),
                total_bytes: total,
                used_bytes: used,
                available_bytes: avail,
                used_bps: ratio_bps(used, total),
            });
        }
    }
    mounts.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    mounts
}

/// Read current CPU frequency in MHz from cpufreq sysfs (`None` on WSL2/VMs without cpufreq).
pub fn read_cpu_freq_mhz(sys_dir: BorrowedFd<'_>, scratch: &mut Vec<u8>) -> Option<u32> {
    let text = read_text_at(
        sys_dir,
        "devices/system/cpu/cpu0/cpufreq/scaling_cur_freq",
        scratch,
        64,
    )
    .ok()?;
    let khz = text.trim().parse::<u64>().ok()?;
    u32::try_from(khz / 1000).ok()
}

/// Read package/CPU thermal sensor in millidegrees Celsius (`None` when absent on WSL2/VMs).
pub fn read_hwmon_temp_mdeg(sys_dir: BorrowedFd<'_>, scratch: &mut Vec<u8>) -> Option<i32> {
    let hwmon_fd = open_subdir(sys_dir, "class/hwmon").ok()?;
    let names = list_dir_names(open_subdir(sys_dir, "class/hwmon").ok()?);
    for dev in names {
        let name_rel = format!("{dev}/name");
        let name = read_text_at(hwmon_fd.as_fd(), &name_rel, scratch, 64)
            .ok()
            .map(|s| s.trim().to_string());
        let is_cpu = matches!(
            name.as_deref(),
            Some("coretemp" | "k10temp" | "zenpower" | "acpitz" | "x86_pkg_temp")
        );
        if !is_cpu {
            continue;
        }
        let temp_rel = format!("{dev}/temp1_input");
        if let Ok(raw) = read_text_at(hwmon_fd.as_fd(), &temp_rel, scratch, 64)
            && let Ok(mdeg) = raw.trim().parse::<i32>()
        {
            return Some(mdeg);
        }
    }
    None
}

/// Read cgroup v2 controller accounting files under `/sys/fs/cgroup/<path>`.
pub fn read_cgroup_stats(
    sys_dir: BorrowedFd<'_>,
    cgroup: &CgroupPath,
    scratch: &mut Vec<u8>,
) -> Option<CgroupStats> {
    let rel = if cgroup.segments().is_empty() {
        "fs/cgroup".to_string()
    } else {
        format!("fs/cgroup/{}", cgroup.segments().join("/"))
    };
    let dir = open_subdir(sys_dir, &rel).ok()?;
    let fd = dir.as_fd();
    let memory_current_bytes = read_text_at(fd, "memory.current", scratch, 64)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok());
    let memory_max_bytes = read_text_at(fd, "memory.max", scratch, 64)
        .ok()
        .and_then(parse_cgroup_memory_max);
    let cpu_usage_usec = read_text_at(fd, "cpu.stat", scratch, 4096)
        .ok()
        .and_then(parse_cgroup_cpu_stat);
    let pids_current = read_text_at(fd, "pids.current", scratch, 64)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok());
    let io_tot = read_text_at(fd, "io.stat", scratch, 4096)
        .ok()
        .and_then(parse_cgroup_io_stat);
    let cpuset_effective = read_text_at(fd, "cpuset.cpus.effective", scratch, 128)
        .ok()
        .map(|s| collet_term::sanitize(s.trim()))
        .filter(|s| !s.is_empty());

    Some(CgroupStats {
        memory_current_bytes,
        memory_max_bytes,
        cpu_usage_usec,
        pids_current,
        io_read_bytes: io_tot.map(|t| t.read_bytes),
        io_write_bytes: io_tot.map(|t| t.write_bytes),
        cpuset_effective,
    })
}

/// Read kernel hostname, release, and arch using `rustix::system::uname`.
pub fn read_host_uname() -> (String, String, String) {
    let u = rustix::system::uname();
    let host = collet_term::sanitize(&u.nodename().to_string_lossy());
    let rel = collet_term::sanitize(&u.release().to_string_lossy());
    let arch = collet_term::sanitize(&u.machine().to_string_lossy());
    (host, rel, arch)
}
