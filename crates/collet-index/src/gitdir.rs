//! Pure parsing of the two small files that tell where a repository's data lives when
//! `.git` is not a directory: the `.git` file of a linked worktree or submodule, and the
//! `commondir` file inside a worktree's own git directory (RFC-0004 §2.3.2).
//!
//! Branches, tags and `packed-refs` are kept in the common directory, so a completer that
//! reads refs from a worktree's own git directory finds none of them.

/// Path a `.git` file points at (`gitdir: <path>`), relative to the folder holding it
/// unless absolute.
#[must_use]
pub fn gitfile_target(raw: &str) -> Option<&str> {
    let target = raw.trim().strip_prefix("gitdir:")?.trim();
    (!target.is_empty()).then_some(target)
}

/// Path a `commondir` file points at, relative to the git directory holding it unless
/// absolute. `None` for an empty file, which means the git directory is the common one.
#[must_use]
pub fn commondir_target(raw: &str) -> Option<&str> {
    let target = raw.trim();
    (!target.is_empty()).then_some(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gitfile_and_commondir_give_the_paths_git_wrote() {
        assert_eq!(
            gitfile_target("gitdir: /repo/.git/worktrees/topic\n"),
            Some("/repo/.git/worktrees/topic")
        );
        assert_eq!(
            gitfile_target("gitdir:../.git/modules/sub"),
            Some("../.git/modules/sub")
        );
        assert_eq!(gitfile_target("gitdir: \n"), None);
        assert_eq!(gitfile_target("ref: refs/heads/main\n"), None);
        assert_eq!(commondir_target("../..\n"), Some("../.."));
        assert_eq!(commondir_target("\n"), None);
    }
}
