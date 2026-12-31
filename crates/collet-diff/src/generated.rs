//! Generated lock files recognised by exact basename.
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

/// Basenames written by a package manager, never by hand. Matching is exact and case-sensitive:
/// a name that merely looks like a lock file (`app.lock`, `Cargo.lock.orig`) is reviewed.
const LOCK_FILES: &[&str] = &[
    ".terraform.lock.hcl",
    "Cargo.lock",
    "Gemfile.lock",
    "Package.resolved",
    "Pipfile.lock",
    "Podfile.lock",
    "bun.lock",
    "bun.lockb",
    "composer.lock",
    "conan.lock",
    "deno.lock",
    "flake.lock",
    "go.sum",
    "go.work.sum",
    "gradle.lockfile",
    "mix.lock",
    "npm-shrinkwrap.json",
    "package-lock.json",
    "packages.lock.json",
    "pdm.lock",
    "pnpm-lock.yaml",
    "poetry.lock",
    "pubspec.lock",
    "uv.lock",
    "yarn.lock",
];

/// Whether `path` names a generated lock file.
#[must_use]
pub fn is_generated_lockfile(path: &str) -> bool {
    let base = path.rsplit_once('/').map_or(path, |(_, base)| base);
    LOCK_FILES.contains(&base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_files_match_by_exact_basename_at_any_depth() {
        for path in LOCK_FILES {
            assert!(is_generated_lockfile(path), "{path}");
            assert!(is_generated_lockfile(&format!("a/b/{path}")), "{path}");
        }
    }

    #[test]
    fn lookalikes_are_reviewed() {
        for path in [
            "",
            "app.lock",
            "cargo.lock",
            "Cargo.lock.orig",
            "my-Cargo.lock",
            "Cargo.lock/notes.md",
            "package.json",
            "go.mod",
            "src/lock.rs",
            "yarn.lock.bak",
        ] {
            assert!(!is_generated_lockfile(path), "{path}");
        }
    }
}
