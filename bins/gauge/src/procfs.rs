//! Synchronous low-overhead Linux `/proc` + cgroup v2 + PSI edge snapshotter (RFC-0002 §2.2, §2.5, §5).
//!
//! Uses capability-bound directory file descriptors (`openat` + `read`) into a single reusable
//! 16 KiB scratch buffer (zero ambient `std::fs` calls under `TAU-S050`), memoized `/etc/passwd`
//! and `GroveHintCache` (`CONTAINER_ID` single-read per container scope), clean `ENOENT`/`ESRCH`
//! vanishing-PID handling, and lazy single-PID `smaps_rollup`/`fd` reads strictly when the
//! Process Inspector is open.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::os::fd::{AsFd, BorrowedFd};

use collet_proc::net::parse_proc_net_sockets;
use collet_proc::parse::{
    parse_diskstats, parse_environ_var, parse_loadavg, parse_meminfo, parse_passwd_map,
    parse_proc_stat, parse_smaps_rollup, parse_task_cgroup, parse_task_cmdline, parse_task_io,
    parse_task_stat, parse_task_statm, parse_task_status, parse_uptime_ms,
};
use collet_proc::{
    BoundPortRow, CgroupPath, GroupKey, GroveHint, HostInfo, InspectorDetail, ProcessRecord,
    ProcessRef, SnapshotTasks, SocketProto, SystemSnapshot, TaskMemory, TaskTiming, ValidPid,
    container_scope_prefix, join_listening_sockets, parse_socket_inode_link,
};
use rustix::fs::{AtFlags, readlinkat, statat};

use crate::procfs_sys::{
    ProcDirCaps, list_dir_names, open_subdir, read_at_scratch, read_cgroup_stats,
    read_cpu_freq_mhz, read_host_uname, read_hwmon_temp_mdeg, read_mounts_statvfs, read_psi,
    read_text_at, read_zram,
};

const SCRATCH_CAP: usize = 16 * 1024;

/// Controls optional scan work (e.g. `--summary` skips `/proc/<pid>/io`; ports only scanned for `--ports` or `F6`).
#[derive(Clone, Copy, Debug)]
pub struct ScanOptions {
    pub include_io: bool,
    pub include_threads: bool,
    pub include_mounts: bool,
    pub include_ports: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            include_io: true,
            include_threads: false,
            include_mounts: false,
            include_ports: false,
        }
    }
}

/// Outcome of reading a single `/proc/<pid>` directory during a non-atomic scan.
#[derive(Debug)]
pub enum TaskReadOutcome {
    Alive(Box<ProcessRecord>),
    Vanished,
}

#[derive(Default)]
struct PasswdCache {
    mtime: Option<(i64, u64)>,
    map: BTreeMap<u32, String>,
}

impl PasswdCache {
    fn resolve(
        &mut self,
        etc_dir: Option<BorrowedFd<'_>>,
        scratch: &mut Vec<u8>,
        uid: u32,
    ) -> String {
        if let Some(dir) = etc_dir {
            let cur_mtime = statat(dir, "passwd", AtFlags::empty())
                .ok()
                .map(|st| (st.st_mtime, st.st_mtime_nsec));
            if (self.map.is_empty() || cur_mtime != self.mtime)
                && let Ok(text) = read_text_at(dir, "passwd", scratch, 256 * 1024)
            {
                self.map = parse_passwd_map(text);
                self.mtime = cur_mtime;
            }
        }
        self.map
            .get(&uid)
            .cloned()
            .unwrap_or_else(|| uid.to_string())
    }
}

#[derive(Default)]
struct GroveHintCache {
    entries: BTreeMap<CgroupPath, (ProcessRef, Option<GroveHint>)>,
}

impl GroveHintCache {
    fn discover_if_needed(
        &mut self,
        proc_dir: BorrowedFd<'_>,
        scope_prefix: &CgroupPath,
        leader: ProcessRef,
        scratch: &mut Vec<u8>,
    ) {
        if let Some((cached_leader, _)) = self.entries.get(scope_prefix)
            && *cached_leader == leader
        {
            return;
        }
        let rel = format!("{}/environ", leader.pid.as_u32());
        let hint = read_at_scratch(proc_dir, &rel, scratch, 64 * 1024)
            .ok()
            .and_then(|_| parse_environ_var(scratch, "CONTAINER_ID"))
            .map(|grove_name| GroveHint {
                path: scope_prefix.clone(),
                key: GroupKey::Grove(grove_name),
            });
        self.entries.insert(scope_prefix.clone(), (leader, hint));
    }

    fn retain_active(&mut self, active_scopes: &BTreeSet<CgroupPath>) {
        self.entries.retain(|k, _| active_scopes.contains(k));
    }

    fn active_hints(&self) -> Vec<GroveHint> {
        self.entries
            .values()
            .filter_map(|(_, h)| h.clone())
            .collect()
    }
}

/// Synchronous `/proc` + `/sys/fs/cgroup` scanner holding capability fds, scratch buffer, and caches.
pub struct ProcScanner {
    caps: ProcDirCaps,
    scratch: Vec<u8>,
    page_size: u64,
    user_hz: u64,
    active_grove: Option<String>,
    host_uname: (String, String, String),
    passwd_cache: PasswdCache,
    grove_cache: GroveHintCache,
}

impl ProcScanner {
    /// Construct a scanner from startup-minted directory capabilities (`TAU-S050` clean).
    #[must_use]
    pub fn from_caps(
        caps: ProcDirCaps,
        page_size: u64,
        user_hz: u64,
        active_grove: Option<String>,
    ) -> Self {
        Self {
            caps,
            scratch: Vec::with_capacity(SCRATCH_CAP),
            page_size: page_size.max(4096),
            user_hz: user_hz.max(1),
            active_grove,
            host_uname: read_host_uname(),
            passwd_cache: PasswdCache::default(),
            grove_cache: GroveHintCache::default(),
        }
    }

    /// Kernel `USER_HZ` (`sysconf(_SC_CLK_TCK)`) queried at startup.
    #[must_use]
    pub const fn user_hz(&self) -> u64 {
        self.user_hz
    }

    /// Lightweight `/proc/stat`-only baseline read for `--summary` 25 ms micro-delta windows.
    pub fn scan_cpu_baseline(&mut self, captured_at_unix_ms: u64) -> io::Result<SystemSnapshot> {
        let pfd = self.caps.proc_dir.as_fd();
        let stat_text = read_text_at(pfd, "stat", &mut self.scratch, 65_536)?;
        let stat = parse_proc_stat(stat_text)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "malformed /proc/stat"))?;
        let logical_cpus = u32::try_from(stat.per_core.len().max(1)).unwrap_or(1);
        Ok(SystemSnapshot {
            captured_at_unix_ms,
            sample_window_us: 1,
            scan_duration_us: 0,
            host: HostInfo {
                hostname: self.host_uname.0.clone(),
                kernel_release: self.host_uname.1.clone(),
                arch: self.host_uname.2.clone(),
                uptime_ms: 0,
                logical_cpus,
                active_grove: self.active_grove.clone(),
            },
            stat,
            loadavg: collet_proc::LoadAvg::default(),
            mem: collet_proc::MemInfo::default(),
            zram: None,
            disk_io: None,
            psi: collet_proc::PsiReading::default(),
            mounts: Vec::new(),
            tasks: SnapshotTasks::default(),
        })
    }

    /// Read a single `/proc/<pid>` directory fd into a normalized [`TaskReadOutcome`].
    pub fn read_task_fd(&mut self, task_dir: BorrowedFd<'_>, include_io: bool) -> TaskReadOutcome {
        let Ok(stat_text) = read_text_at(task_dir, "stat", &mut self.scratch, 4096) else {
            return TaskReadOutcome::Vanished;
        };
        let Ok(stat) = parse_task_stat(stat_text) else {
            return TaskReadOutcome::Vanished;
        };

        let statm = read_text_at(task_dir, "statm", &mut self.scratch, 512)
            .ok()
            .and_then(|t| parse_task_statm(t).ok());
        let status = read_text_at(task_dir, "status", &mut self.scratch, 8192)
            .ok()
            .map(parse_task_status)
            .unwrap_or_default();
        let cgroup = read_text_at(task_dir, "cgroup", &mut self.scratch, 4096)
            .map(parse_task_cgroup)
            .unwrap_or_else(|_| CgroupPath::root());

        let (command, is_kernel_thread) =
            match read_at_scratch(task_dir, "cmdline", &mut self.scratch, 8192) {
                Ok(_) => parse_task_cmdline(&self.scratch, &stat.comm),
                Err(_) => (format!("[{}]", stat.comm), true),
            };

        // MN2 absence discipline: EACCES on /proc/<pid>/io yields None (never 0).
        let io = if include_io {
            read_text_at(task_dir, "io", &mut self.scratch, 2048)
                .ok()
                .and_then(|t| parse_task_io(t).ok())
        } else {
            None
        };

        let rss_bytes = status
            .vm_rss_bytes
            .unwrap_or_else(|| stat.rss_pages.saturating_mul(self.page_size));
        let shared_bytes = statm
            .map(|m| m.shared_pages.saturating_mul(self.page_size))
            .unwrap_or(0);
        let uid = status.uid.unwrap_or(0);
        let etc_fd = self.caps.etc_dir.as_ref().map(AsFd::as_fd);
        let user = self.passwd_cache.resolve(etc_fd, &mut self.scratch, uid);

        TaskReadOutcome::Alive(Box::new(ProcessRecord {
            id: ProcessRef::new(stat.pid, stat.start_ticks),
            ppid: stat.ppid,
            pgid: stat.pgrp,
            uid,
            user,
            state: stat.state,
            comm: stat.comm,
            command,
            cgroup,
            timing: TaskTiming {
                cpu_ticks: stat.cpu_ticks,
                nice: stat.nice,
                threads: status.threads.unwrap_or(stat.num_threads),
                is_kernel_thread,
            },
            mem: TaskMemory {
                rss_bytes,
                shared_bytes,
                vsize_bytes: stat.vsize_bytes,
                swap_bytes: status.vm_swap_bytes,
            },
            io,
        }))
    }

    fn scan_processes(&mut self, opts: ScanOptions) -> Vec<ProcessRecord> {
        let Ok(list_fd) = open_subdir(self.caps.proc_dir.as_fd(), ".") else {
            return Vec::new();
        };
        let names = list_dir_names(list_fd);
        let mut by_pid: BTreeMap<ValidPid, ProcessRecord> = BTreeMap::new();
        for name in names {
            let Ok(raw_pid) = name.parse::<u32>() else {
                continue;
            };
            if ValidPid::try_new(raw_pid).is_none() {
                continue;
            }
            let Ok(pid_fd) = open_subdir(self.caps.proc_dir.as_fd(), &name) else {
                continue;
            };
            if let TaskReadOutcome::Alive(rec) = self.read_task_fd(pid_fd.as_fd(), opts.include_io)
            {
                let keep = by_pid
                    .get(&rec.id.pid)
                    .is_none_or(|prev| rec.id.start_ticks >= prev.id.start_ticks);
                if keep {
                    by_pid.insert(rec.id.pid, *rec);
                }
            }
            if opts.include_threads {
                self.scan_threads(pid_fd.as_fd(), raw_pid, opts.include_io, &mut by_pid);
            }
        }
        let mut procs: Vec<ProcessRecord> = by_pid.into_values().collect();
        procs.sort_by_key(|r| r.id);
        procs
    }

    fn scan_threads(
        &mut self,
        pid_fd: BorrowedFd<'_>,
        leader_pid: u32,
        include_io: bool,
        by_pid: &mut BTreeMap<ValidPid, ProcessRecord>,
    ) {
        let Ok(task_fd) = open_subdir(pid_fd, "task") else {
            return;
        };
        let Ok(list_fd) = open_subdir(task_fd.as_fd(), ".") else {
            return;
        };
        for tid_name in list_dir_names(list_fd) {
            let Ok(raw_tid) = tid_name.parse::<u32>() else {
                continue;
            };
            if raw_tid == leader_pid || ValidPid::try_new(raw_tid).is_none() {
                continue;
            }
            if let Ok(tid_fd) = open_subdir(task_fd.as_fd(), &tid_name)
                && let TaskReadOutcome::Alive(rec) = self.read_task_fd(tid_fd.as_fd(), include_io)
            {
                by_pid.entry(rec.id.pid).or_insert(*rec);
            }
        }
    }

    fn update_grove_hints(&mut self, procs: &[ProcessRecord]) -> BTreeSet<CgroupPath> {
        let mut earliest_leader: BTreeMap<CgroupPath, ProcessRef> = BTreeMap::new();
        for rec in procs {
            let Some(scope) = container_scope_prefix(&rec.cgroup) else {
                continue;
            };
            let replace = earliest_leader
                .get(&scope)
                .is_none_or(|cur| rec.id.start_ticks < cur.start_ticks);
            if replace {
                earliest_leader.insert(scope, rec.id);
            }
        }
        let active_scopes: BTreeSet<CgroupPath> = earliest_leader.keys().cloned().collect();
        for (scope, leader) in &earliest_leader {
            self.grove_cache.discover_if_needed(
                self.caps.proc_dir.as_fd(),
                scope,
                *leader,
                &mut self.scratch,
            );
        }
        self.grove_cache.retain_active(&active_scopes);
        active_scopes
    }

    fn scan_ports(&mut self, procs: &[ProcessRecord]) -> Vec<BoundPortRow> {
        let pfd = self.caps.proc_dir.as_fd();
        let tables: [(&str, SocketProto); 4] = [
            ("net/tcp", SocketProto::Tcp),
            ("net/tcp6", SocketProto::Tcp6),
            ("net/udp", SocketProto::Udp),
            ("net/udp6", SocketProto::Udp6),
        ];
        let mut raw = Vec::new();
        for (rel, proto) in tables {
            if let Ok(text) = read_text_at(pfd, rel, &mut self.scratch, 256 * 1024) {
                raw.extend(parse_proc_net_sockets(proto, text));
            }
        }
        if raw.is_empty() {
            return Vec::new();
        }
        let mut inode_owners: BTreeMap<u64, ProcessRef> = BTreeMap::new();
        for rec in procs {
            let rel_fd = format!("{}/fd", rec.id.pid.as_u32());
            let Ok(fd_dir) = open_subdir(pfd, &rel_fd) else {
                continue;
            };
            let Ok(list_fd) = open_subdir(fd_dir.as_fd(), ".") else {
                continue;
            };
            for fd_name in list_dir_names(list_fd) {
                if let Ok(link) = readlinkat(fd_dir.as_fd(), &fd_name, Vec::new())
                    && let Some(inode) = parse_socket_inode_link(&link.to_string_lossy())
                {
                    inode_owners.entry(inode).or_insert(rec.id);
                }
            }
        }
        join_listening_sockets(&raw, &inode_owners)
    }

    /// Perform a full synchronous machine + process snapshot.
    pub fn scan(
        &mut self,
        captured_at_unix_ms: u64,
        sample_window_us: u64,
        scan_duration_us: u64,
        opts: ScanOptions,
    ) -> io::Result<SystemSnapshot> {
        let pfd = self.caps.proc_dir.as_fd();
        let stat_text = read_text_at(pfd, "stat", &mut self.scratch, 65_536)?;
        let stat = parse_proc_stat(stat_text)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "malformed /proc/stat"))?;

        let mem_text = read_text_at(pfd, "meminfo", &mut self.scratch, 16_384)?;
        let mem = parse_meminfo(mem_text)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "malformed /proc/meminfo"))?;

        let loadavg = read_text_at(pfd, "loadavg", &mut self.scratch, 256)
            .ok()
            .and_then(|t| parse_loadavg(t).ok())
            .unwrap_or_default();
        let uptime_ms = read_text_at(pfd, "uptime", &mut self.scratch, 256)
            .ok()
            .and_then(|t| parse_uptime_ms(t).ok())
            .unwrap_or(0);
        let disk_io = read_text_at(pfd, "diskstats", &mut self.scratch, 65_536)
            .ok()
            .map(parse_diskstats);

        let psi = read_psi(pfd, &mut self.scratch);
        let (zram, freq_mhz, temp_mdeg_c) = match self.caps.sys_dir.as_ref() {
            Some(sfd) => (
                read_zram(sfd.as_fd(), &mut self.scratch),
                read_cpu_freq_mhz(sfd.as_fd(), &mut self.scratch),
                read_hwmon_temp_mdeg(sfd.as_fd(), &mut self.scratch),
            ),
            None => (None, None, None),
        };
        let mounts = if opts.include_mounts {
            read_mounts_statvfs(pfd, &mut self.scratch)
        } else {
            Vec::new()
        };

        let processes = self.scan_processes(opts);
        let ports = if opts.include_ports {
            self.scan_ports(&processes)
        } else {
            Vec::new()
        };
        let active_scopes = self.update_grove_hints(&processes);
        let mut cgroup_stats = BTreeMap::new();
        if let Some(ref sfd) = self.caps.sys_dir {
            for scope in &active_scopes {
                if let Some(st) = read_cgroup_stats(sfd.as_fd(), scope, &mut self.scratch) {
                    cgroup_stats.insert(scope.clone(), st);
                }
            }
        }

        let logical_cpus = u32::try_from(stat.per_core.len().max(1)).unwrap_or(1);
        Ok(SystemSnapshot {
            captured_at_unix_ms,
            sample_window_us,
            scan_duration_us,
            host: HostInfo {
                hostname: self.host_uname.0.clone(),
                kernel_release: self.host_uname.1.clone(),
                arch: self.host_uname.2.clone(),
                uptime_ms,
                logical_cpus,
                active_grove: self.active_grove.clone(),
            },
            stat,
            loadavg,
            mem,
            zram,
            disk_io,
            psi,
            mounts,
            tasks: SnapshotTasks {
                processes,
                grove_hints: self.grove_cache.active_hints(),
                cgroup_stats,
                freq_mhz,
                temp_mdeg_c,
                ports,
            },
        })
    }

    /// Lazy single-PID inspector probe (`smaps_rollup`, `cwd`, `fd/` count) bracketed by
    /// pre/post `start_ticks` verification so recycled PIDs never leak stale details.
    pub fn read_inspector_detail(&mut self, target: ProcessRef) -> Option<InspectorDetail> {
        let pid_name = target.pid.as_u32().to_string();
        let pid_fd = open_subdir(self.caps.proc_dir.as_fd(), &pid_name).ok()?;
        let pre = read_text_at(pid_fd.as_fd(), "stat", &mut self.scratch, 4096)
            .ok()
            .and_then(|t| parse_task_stat(t).ok())?;
        if pre.start_ticks != target.start_ticks {
            return None;
        }

        let smaps = read_text_at(pid_fd.as_fd(), "smaps_rollup", &mut self.scratch, 8192)
            .ok()
            .and_then(|t| parse_smaps_rollup(t).ok());
        let open_fds = open_subdir(pid_fd.as_fd(), "fd")
            .ok()
            .map(|fd_dir| u32::try_from(list_dir_names(fd_dir).len()).unwrap_or(u32::MAX));
        let cwd = readlinkat(pid_fd.as_fd(), "cwd", Vec::new())
            .ok()
            .map(|c| collet_term::sanitize(&c.to_string_lossy()));
        let cg = read_text_at(pid_fd.as_fd(), "cgroup", &mut self.scratch, 4096)
            .map(parse_task_cgroup)
            .unwrap_or_else(|_| CgroupPath::root());
        let cpuset_effective = self.caps.sys_dir.as_ref().and_then(|sfd| {
            read_cgroup_stats(sfd.as_fd(), &cg, &mut self.scratch).and_then(|s| s.cpuset_effective)
        });

        let post = read_text_at(pid_fd.as_fd(), "stat", &mut self.scratch, 4096)
            .ok()
            .and_then(|t| parse_task_stat(t).ok())?;
        if post.start_ticks != target.start_ticks {
            return None;
        }

        Some(InspectorDetail {
            id: target,
            smaps,
            open_fds,
            cwd,
            cpuset_effective,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use collet_proc::StartTicks;
    use rustix::fs::{Mode, OFlags, open};
    use tempfile::TempDir;

    use super::*;

    fn write_file(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        fs::write(path, bytes).expect("write fixture");
    }

    fn open_dir(path: &Path) -> rustix::fd::OwnedFd {
        open(
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .expect("open test dir")
    }

    #[test]
    fn synthetic_proc_fixture_covers_grove_cache_missing_psi_eacces_io_and_lazy_inspector() {
        let tmp = TempDir::new().expect("tempdir");
        let proc_root = tmp.path().join("proc");
        let sys_root = tmp.path().join("sys");
        let etc_root = tmp.path().join("etc");
        fs::create_dir_all(&sys_root).expect("sys dir");

        write_file(
            &etc_root.join("passwd"),
            b"root:x:0:0:root:/root:/bin/sh\ntarek:x:1000:1000::/home/tarek:/bin/bash\n",
        );
        write_file(
            &proc_root.join("stat"),
            b"cpu  1000 10 200 5000 50 0 0 0 0 0\ncpu0 500 5 100 2500 25 0 0 0 0 0\ncpu1 500 5 100 2500 25 0 0 0 0 0\n",
        );
        write_file(
            &proc_root.join("meminfo"),
            b"MemTotal: 16000000 kB\nMemAvailable: 10000000 kB\nCached: 2000000 kB\nSReclaimable: 500000 kB\n",
        );
        write_file(&proc_root.join("loadavg"), b"1.42 1.18 0.96 1/200 1842\n");
        write_file(&proc_root.join("uptime"), b"3600.50 7200.00\n");

        let p1842 = proc_root.join("1842");
        write_file(
            &p1842.join("stat"),
            b"1842 (rustc (stage2)) R 1840 1840 1840 0 -1 0 0 0 0 0 50 10 0 0 20 0 4 0 948120 2000000 1000 0\n",
        );
        write_file(&p1842.join("statm"), b"500 250 50 0 0 0 0\n");
        write_file(
            &p1842.join("status"),
            b"Uid:\t1000\t1000\t1000\t1000\nVmRSS:\t4096 kB\nVmSwap:\t0 kB\nThreads:\t4\n",
        );
        write_file(
            &p1842.join("cgroup"),
            b"0::/user.slice/user-1000.slice/libpod-8f3c1a9e.scope/container\n",
        );
        write_file(&p1842.join("cmdline"), b"rustc\0--crate-name\0collet\0");
        write_file(
            &p1842.join("environ"),
            b"HOME=/root\0CONTAINER_ID=alder-dev\0",
        );
        write_file(
            &p1842.join("smaps_rollup"),
            b"Pss: 3000 kB\nPrivate_Clean: 1000 kB\nPrivate_Dirty: 1500 kB\nShared_Clean: 500 kB\nShared_Dirty: 0 kB\nReferenced: 2000 kB\n",
        );
        fs::create_dir_all(p1842.join("fd")).expect("fd dir");
        write_file(&p1842.join("fd/0"), b"");
        write_file(&p1842.join("fd/1"), b"");
        std::os::unix::fs::symlink("socket:[55123]", p1842.join("fd/3")).expect("socket symlink");
        write_file(
            &proc_root.join("net/tcp"),
            b"  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
               0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 55123 1 0\n",
        );

        // Vanishing/malformed PID directory 9999 (missing stat)
        fs::create_dir_all(proc_root.join("9999")).expect("vanished pid dir");

        let caps = ProcDirCaps {
            proc_dir: open_dir(&proc_root),
            sys_dir: Some(open_dir(&sys_root)),
            etc_dir: Some(open_dir(&etc_root)),
        };
        let mut scanner = ProcScanner::from_caps(caps, 4096, 100, Some("alder-dev".into()));
        let opts = ScanOptions {
            include_ports: true,
            ..ScanOptions::default()
        };
        let snap = scanner
            .scan(1_700_000_000_000, 1_000_000, 250, opts)
            .expect("scan synthetic proc");
        assert_eq!(snap.tasks.ports.len(), 1);
        assert_eq!(snap.tasks.ports[0].local_port, 8080);
        assert_eq!(
            snap.tasks.ports[0].owner,
            Some(ProcessRef::new(
                ValidPid::clamped(1842),
                StartTicks(948_120)
            ))
        );
        assert!(
            snap.psi.is_unsupported(),
            "missing /proc/pressure must be unsupported"
        );
        assert_eq!(
            snap.tasks.processes.len(),
            1,
            "vanished pid 9999 must be skipped cleanly"
        );
        let rec = &snap.tasks.processes[0];
        assert_eq!(rec.user, "tarek");
        assert_eq!(rec.io, None, "unreadable/missing io must be None, never 0");
        assert_eq!(snap.tasks.grove_hints.len(), 1);
        assert_eq!(
            snap.tasks.grove_hints[0].key,
            GroupKey::Grove("alder-dev".into())
        );

        let target = ProcessRef::new(ValidPid::clamped(1842), StartTicks(948_120));
        let detail = scanner
            .read_inspector_detail(target)
            .expect("inspector detail");
        assert_eq!(detail.open_fds, Some(3));
        assert_eq!(detail.smaps.expect("smaps").pss_bytes, 3000 * 1024);

        let wrong_ticks = ProcessRef::new(ValidPid::clamped(1842), StartTicks(999_999));
        assert!(scanner.read_inspector_detail(wrong_ticks).is_none());
    }
}
