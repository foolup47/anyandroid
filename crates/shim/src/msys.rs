//! Which `bash` this build runs, decided rather than inherited.
//!
//! Why: on the Windows runner `Command::new("bash")` resolves to `C:\Windows\System32\bash.exe`, which is the WSL launcher.
//! It starts, fails in a way that reads like a missing compiler, and `scripts/windows-cc.sh` never runs at all - so the shim
//! DLL never builds and nine rows report a cause that is not the cause (docs/DECISIONS.md entry 867). The order here is the
//! one a Windows host actually needs: an explicit environment variable, then the Git/MSYS installations the runner has, then
//! PATH with the directory that holds the WSL launcher removed. `System32\bash.exe` is never accepted, whatever PATH says,
//! because accepting it is what failed.
//!
//! The decision is a pure function of what exists, so it is tested on a host that has no Windows at all: `resolve` takes the
//! environment, the PATH entries and a predicate, and every test drives it with a fabricated filesystem.

use std::path::{Path, PathBuf};

/// The variable that names the shell outright.
pub const ENV_VAR: &str = "ANYANDROID_BASH";

/// The path this build hands the shell, relative to the crate root and with no drive letter in it.
///
/// Why a constant: build.rs runs the shell with the crate root as its working directory, and an absolute Windows path is a
/// path MSYS cannot open - `D:\a\anyandroid\anyandroid\scripts\windows-cc.sh` reaches bash as text it does not resolve,
/// so the discovery script is reported missing on the one host that needs it. Relative to the working directory is a path
/// both hosts can open, and it is checked here rather than in build.rs because a test can read a constant and cannot read a
/// `Command` (docs/DECISIONS.md entry 870).
pub const SCRIPT_ARG: &str = "scripts/windows-cc.sh";

/// Find an external program by name, or refuse with every place it looked.
///
/// Why: the Windows build failed four times, one program at a time - cl was not on PATH, then the shell was the WSL
/// launcher, then the script path was one MSYS could not open, then the archiver was a bare `lib` the job did not have. A
/// program invoked by bare name is looked up by the host, and when the host does not have it the failure reads as something
/// else. This finds the program and, when it cannot, names every candidate and every directory it tried, the way the shell
/// resolver does (docs/DECISIONS.md entry 871).
pub fn find_tool(
    what: &str,
    candidates: &[&str],
    path_dirs: &[PathBuf],
    exists: &dyn Fn(&Path) -> bool,
) -> Result<PathBuf, String> {
    let mut tried: Vec<String> = Vec::new();
    for dir in path_dirs {
        for name in candidates {
            let candidate = dir.join(name);
            if exists(&candidate) {
                return Ok(candidate);
            }
            tried.push(candidate.to_string_lossy().into_owned());
        }
    }
    Err(format!(
        "the {what} could not be found, and every path this build looked at is listed here: {}",
        if tried.is_empty() {
            "there was no PATH to search".to_string()
        } else {
            tried.join("; ")
        }
    ))
}

/// Whether a path is the WSL launcher, which is never the shell this build wants.
pub fn is_wsl_launcher(path: &Path) -> bool {
    let text = path.to_string_lossy().to_lowercase().replace('/', "\\");
    text.ends_with("\\windows\\system32\\bash.exe")
        || text.ends_with("\\windows\\sysnative\\bash.exe")
}

/// Whether a PATH entry is the directory the WSL launcher lives in, which is skipped whole rather than by filename: a shell
/// found beside it is the one that fails, and a directory that holds it is not a directory to trust.
fn is_system32(dir: &Path) -> bool {
    let text = dir.to_string_lossy().to_lowercase().replace('/', "\\");
    text.ends_with("\\windows\\system32")
        || text.ends_with("\\windows\\sysnative")
        || text == "\\windows\\system32"
}

/// Every place the search looked, in the order it looked, so a refusal can name them all.
pub fn resolve(
    env_value: Option<String>,
    program_files: Vec<PathBuf>,
    path_dirs: Vec<PathBuf>,
    exists: &dyn Fn(&Path) -> bool,
) -> Result<PathBuf, String> {
    let mut tried: Vec<String> = Vec::new();
    if let Some(value) = env_value {
        if value.trim().is_empty() {
            tried.push(format!("{ENV_VAR} is set but empty"));
        } else {
            let named = PathBuf::from(&value);
            if is_wsl_launcher(&named) {
                tried.push(format!(
                    "{ENV_VAR}={value}, which is the WSL launcher and is never the shell this build runs"
                ));
            } else if exists(&named) {
                return Ok(named);
            } else {
                tried.push(format!("{ENV_VAR}={value}, which does not exist"));
            }
        }
    } else {
        tried.push(format!("{ENV_VAR} is not set"));
    }
    for root in &program_files {
        for tail in ["Git\\bin\\bash.exe", "Git\\usr\\bin\\bash.exe"] {
            let candidate = root.join(tail);
            if is_wsl_launcher(&candidate) {
                continue;
            }
            if exists(&candidate) {
                return Ok(candidate);
            }
            tried.push(candidate.to_string_lossy().into_owned());
        }
    }
    for dir in &path_dirs {
        if is_system32(dir) {
            tried.push(format!(
                "{} (skipped: the WSL launcher's own directory)",
                dir.to_string_lossy()
            ));
            continue;
        }
        let candidate = dir.join("bash.exe");
        if is_wsl_launcher(&candidate) {
            tried.push(format!(
                "{} (skipped: the WSL launcher)",
                candidate.to_string_lossy()
            ));
            continue;
        }
        if exists(&candidate) {
            return Ok(candidate);
        }
        tried.push(candidate.to_string_lossy().into_owned());
    }
    Err(format!(
        "no MSYS bash was found for scripts/windows-cc.sh, and every path this build looked at is listed here: {}",
        tried.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(p: &str) -> PathBuf {
        PathBuf::from(p)
    }

    #[test]
    fn a_system32_bash_on_path_is_refused_by_name() {
        let path = vec![win("C:\\Windows\\System32")];
        let err = resolve(None, vec![], path, &|p: &Path| p.exists() || true).unwrap_err();
        assert!(
            err.contains("WSL launcher"),
            "the refusal does not say what it refused: {err}"
        );
        assert!(
            err.contains("System32"),
            "the refusal does not name the path it refused: {err}"
        );
        // Printed so the row can read what a builder actually sees rather than trusting that a passing test means the
        // message says anything (docs/DECISIONS.md entry 867).
        println!("msys bash: the refusal reads: {err}");
    }

    #[test]
    fn a_system32_bash_is_refused_even_when_it_is_the_only_one_that_exists() {
        let system32 = win("C:\\Windows\\System32");
        let git_dir = win("C:\\Program Files\\Git\\bin");
        let wsl = system32.join("bash.exe");
        let git = git_dir.join("bash.exe");
        let got = resolve(None, vec![], vec![system32, git_dir], &|p: &Path| {
            p == wsl || p == git
        })
        .expect("the Git installation is a bash");
        assert_eq!(got, git);
    }

    #[test]
    fn the_environment_variable_wins_and_is_refused_when_it_names_the_launcher() {
        let got = resolve(
            Some("C:\\msys64\\usr\\bin\\bash.exe".to_string()),
            vec![win("C:\\Program Files")],
            vec![win("C:\\Windows\\System32")],
            &|p: &Path| p == Path::new("C:\\msys64\\usr\\bin\\bash.exe"),
        )
        .expect("the named shell exists");
        assert_eq!(got, win("C:\\msys64\\usr\\bin\\bash.exe"));
        let err = resolve(
            Some("C:\\Windows\\System32\\bash.exe".to_string()),
            vec![],
            vec![],
            &|_p: &Path| true,
        )
        .unwrap_err();
        assert!(err.contains("WSL launcher"), "{err}");
    }

    #[test]
    fn a_git_installation_is_found_without_path_and_a_refusal_names_every_path() {
        let git = win("C:\\Program Files").join("Git\\bin\\bash.exe");
        let got = resolve(None, vec![win("C:\\Program Files")], vec![], &|p: &Path| {
            p == git
        })
        .expect("the Git installation is a bash");
        assert_eq!(got, git);
        let err = resolve(
            None,
            vec![win("C:\\Program Files")],
            vec![win("C:\\Tools")],
            &|_p: &Path| false,
        )
        .unwrap_err();
        assert!(err.contains("Git\\bin\\bash.exe"), "{err}");
        assert!(err.contains("C:\\Tools"), "{err}");
        assert!(err.contains(ENV_VAR), "{err}");
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn the_script_argument_carries_no_drive_letter_and_no_backslash() {
        assert!(
            !SCRIPT_ARG.contains(':'),
            "the argument names a drive: {SCRIPT_ARG}"
        );
        assert!(
            !SCRIPT_ARG.contains('\\'),
            "the argument carries a backslash: {SCRIPT_ARG}"
        );
        assert!(
            !SCRIPT_ARG.starts_with('/'),
            "the argument is absolute: {SCRIPT_ARG}"
        );
        // The shell runs with the repository root as its working directory, so that is where the path must resolve.
        let on_disk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join(SCRIPT_ARG);
        assert!(
            on_disk.exists(),
            "the argument does not name a file beside the crate: {on_disk:?}"
        );
    }
}

#[cfg(test)]
mod tool_tests {
    use super::*;

    #[test]
    fn a_tool_is_found_on_path_or_the_refusal_names_every_place_it_looked() {
        let dirs = vec![win_path("C:\\Tools\\bin"), win_path("C:\\Other")];
        let found = find_tool("archiver", &["lib.exe"], &dirs, &|p: &Path| {
            p == win_path("C:\\Other").join("lib.exe")
        })
        .expect("the archiver is on PATH");
        assert_eq!(found, win_path("C:\\Other").join("lib.exe"));
        let err = find_tool(
            "archiver",
            &["lib.exe", "llvm-lib.exe"],
            &dirs,
            &|_p: &Path| false,
        )
        .unwrap_err();
        assert!(err.contains("lib.exe"), "{err}");
        assert!(err.contains("llvm-lib.exe"), "{err}");
        assert!(err.contains("C:\\Tools\\bin"), "{err}");
    }

    fn win_path(text: &str) -> PathBuf {
        PathBuf::from(text)
    }
}
