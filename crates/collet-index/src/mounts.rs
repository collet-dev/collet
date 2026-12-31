//! Pure classification of slow mounts (9p/DrvFS, CIFS, NFS) from `/proc/self/mountinfo`
//! text, so a caller can tell a `/mnt/c/...` directory is slow without touching it
//! (RFC-0004 §2.3.1, ADR-0008).

/// Filesystem types on which a single `open`/`readdir` costs milliseconds.
const SLOW_FS_TYPES: &[&str] = &["9p", "drvfs", "cifs", "smb3", "nfs", "nfs4"];

/// `statfs` `f_type` of 9p, which is what DrvFS (`/mnt/c`) is mounted as under WSL2.
pub const V9FS_MAGIC: i64 = 0x0102_1997;
const CIFS_MAGIC: i64 = 0xFF53_4D42_u32 as i64;
const SMB2_MAGIC: i64 = 0xFE53_4D42_u32 as i64;
const NFS_MAGIC: i64 = 0x6969;

/// Whether a `statfs` `f_type` names one of the slow filesystems: 9p/DrvFS, CIFS, SMB or
/// NFS. It is the same set as the `mountinfo` types, for a caller that already holds an
/// open descriptor.
#[must_use]
pub const fn is_slow_fs_magic(f_type: i64) -> bool {
    matches!(f_type, V9FS_MAGIC | CIFS_MAGIC | SMB2_MAGIC | NFS_MAGIC)
}

/// Parse `mountinfo` into `(mount point, is slow)` pairs, one per mount.
///
/// Mount points are kept as written (a space stays `\040`): a `$PATH` directory below
/// such a mount is then taken for native, which the caller's own `statfs` corrects.
#[must_use]
pub fn parse_slow_mounts(mountinfo: &str) -> Vec<(&str, bool)> {
    mountinfo
        .split('\n')
        .filter_map(|line| {
            let (head, tail) = line.split_once(" - ")?;
            let mount_point = head.split(' ').nth(4)?;
            let fs_type = tail.split(' ').next()?;
            Some((mount_point, SLOW_FS_TYPES.contains(&fs_type)))
        })
        .collect()
}

/// Whether the deepest mount containing `path` is a slow one.
#[must_use]
pub fn path_on_slow_mount(mounts: &[(&str, bool)], path: &str) -> bool {
    mounts
        .iter()
        .filter(|(mount, _)| {
            path.strip_prefix(mount)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || *mount == "/")
        })
        .max_by_key(|(mount, _)| mount.len())
        .is_some_and(|(_, slow)| *slow)
}

/// Whether `name`, found in a `$PATH` directory on the filesystem `f_type`, is a command,
/// when that can be said without asking the filesystem. `None` on a native filesystem,
/// where the caller asks `access(X_OK)`.
///
/// A slow mount is never `stat()`-ed. DrvFS marks every file executable, so there the name
/// decides (`.exe` or extension-less, ADR-0004); on CIFS, SMB and NFS every entry counts.
#[must_use]
pub fn slow_mount_admits(f_type: i64, name: &str) -> Option<bool> {
    if f_type == V9FS_MAGIC {
        Some(crate::prefix::is_drvfs_command_name(name))
    } else {
        is_slow_fs_magic(f_type).then_some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTINFO: &str = "\
77 107 8:48 / / rw,relatime - ext4 /dev/sdd rw,discard
96 77 0:63 / /mnt/c rw,noatime - 9p C:\\134 rw,aname=drvfs;path=C:\\;uid=1000
97 96 8:64 / /mnt/c/linux\\040disk rw - ext4 /dev/sde rw
98 77 0:70 / /srv/share rw shared:5 master:2 - cifs //nas/share rw
99 77 0:71 / /mnt/cache rw - tmpfs none rw
garbage line without separator
";

    #[test]
    fn deepest_mount_decides_whether_a_path_directory_is_slow() {
        let mounts = parse_slow_mounts(MOUNTINFO);
        assert_eq!(mounts.len(), 5);
        assert!(path_on_slow_mount(&mounts, "/mnt/c/WINDOWS/system32"));
        assert!(path_on_slow_mount(&mounts, "/mnt/c"));
        assert!(path_on_slow_mount(&mounts, "/srv/share/bin"));
        assert!(!path_on_slow_mount(&mounts, "/usr/bin"));
        // A sibling that merely shares the textual prefix is not on the 9p mount.
        assert!(!path_on_slow_mount(&mounts, "/mnt/cache/bin"));
        // A native filesystem mounted below a slow one wins.
        assert!(!path_on_slow_mount(&mounts, "/mnt/c/linux\\040disk/bin"));
        assert!(!path_on_slow_mount(&[], "/mnt/c/WINDOWS"));
    }

    #[test]
    fn drvfs_admits_by_name_other_slow_mounts_admit_all_and_native_asks_the_filesystem() {
        for (name, runnable) in [
            ("notepad.exe", true),
            ("code", true),
            ("kernel32.dll", false),
            ("desktop.ini", false),
            ("README.txt", false),
        ] {
            assert_eq!(
                slow_mount_admits(V9FS_MAGIC, name),
                Some(runnable),
                "{name}"
            );
        }
        assert_eq!(slow_mount_admits(NFS_MAGIC, "notes.txt"), Some(true));
        assert_eq!(slow_mount_admits(CIFS_MAGIC, "tool"), Some(true));
        // ext4: the name says nothing, the caller checks the execute bit.
        assert_eq!(slow_mount_admits(0xEF53, "kernel32.dll"), None);
    }
}
