// Copyright (C) 2026 Florian Loitsch.

//! Where KiCad's programs are on Windows. Its installer does not put
//! `kicad-cli.exe` on the PATH: it goes to
//! `C:\Program Files\KiCad\<series>\bin` (an install for every user) or
//! `%LOCALAPPDATA%\Programs\KiCad\<series>\bin` (an install for one user),
//! beside the `python.exe` whose `pcbnew` module the Python checks need.
//! Elsewhere `kicad-cli` on the PATH and `python3` are what they were.
//!
//! The lookup reads the machine through a [`Probe`], so that its order is
//! tested on every platform with made-up directories.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// kicad-cli's file name on Windows.
const KICAD_CLI_EXE: &str = "kicad-cli.exe";

/// The Python interpreter KiCad installs beside kicad-cli on Windows.
const PYTHON_EXE: &str = "python.exe";

/// What the lookup asks of the machine.
pub(crate) struct Probe<'a> {
    /// An environment variable, when it is set and not empty.
    pub variable: &'a dyn Fn(&str) -> Option<OsString>,
    /// The directories of the PATH, in its order.
    pub path: &'a dyn Fn() -> Vec<PathBuf>,
    /// Whether the path names a file.
    pub is_file: &'a dyn Fn(&Path) -> bool,
    /// The names of a directory's subdirectories (empty when it cannot be
    /// read).
    pub directories: &'a dyn Fn(&Path) -> Vec<String>,
}

/// The directories KiCad's Windows installer offers, each holding one
/// directory per installed series (`10.0`): the ones for every user
/// before the one for the user alone.
fn install_roots(probe: &Probe) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut add = |root: PathBuf| {
        if !roots.contains(&root) {
            roots.push(root);
        }
    };
    // ProgramW6432 is the 64-bit directory even for a 32-bit parent, whose
    // ProgramFiles is the 32-bit one.
    for name in ["ProgramW6432", "ProgramFiles"] {
        if let Some(base) = (probe.variable)(name) {
            add(PathBuf::from(base).join("KiCad"));
        }
    }
    if let Some(base) = (probe.variable)("LOCALAPPDATA") {
        add(PathBuf::from(base).join("Programs").join("KiCad"));
    }
    roots
}

/// A series directory's numbers (`10.0` -> (10, 0)); None for any other
/// name.
fn series_of(name: &str) -> Option<(u32, u32)> {
    let (major, minor) = name.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// kicad-cli.exe on Windows: the first on the PATH, else of the standard
/// install directories the one of the supported major version `major`
/// (its newest series), else the newest series there is (an older one is
/// then named by the version check, not reported as no KiCad at all).
/// Among installs of one series, the one for every user.
pub(crate) fn kicad_cli_on_windows(probe: &Probe, major: u32) -> Option<PathBuf> {
    if let Some(found) = (probe.path)()
        .into_iter()
        .map(|directory| directory.join(KICAD_CLI_EXE))
        .find(|program| (probe.is_file)(program))
    {
        return Some(found);
    }
    let mut installs: Vec<((u32, u32), usize, PathBuf)> = Vec::new();
    for (order, root) in install_roots(probe).into_iter().enumerate() {
        for name in (probe.directories)(&root) {
            let Some(series) = series_of(&name) else {
                continue;
            };
            let program = root.join(&name).join("bin").join(KICAD_CLI_EXE);
            if (probe.is_file)(&program) {
                installs.push((series, order, program));
            }
        }
    }
    installs
        .into_iter()
        .max_by_key(|(series, order, _)| (series.0 == major, *series, std::cmp::Reverse(*order)))
        .map(|(_, _, program)| program)
}

/// The Python that has KiCad's `pcbnew` on Windows: `python.exe` beside
/// `kicad_cli` when that names a file with one beside it, else `python`
/// on the PATH (Windows has no `python3`).
pub(crate) fn python_on_windows(kicad_cli: &Path, is_file: &dyn Fn(&Path) -> bool) -> OsString {
    kicad_cli
        .parent()
        .filter(|directory| !directory.as_os_str().is_empty())
        .map(|directory| directory.join(PYTHON_EXE))
        .filter(|python| is_file(python))
        .map(PathBuf::into_os_string)
        .unwrap_or_else(|| "python".into())
}

/// The probe of this machine.
fn with_machine<T>(ask: impl FnOnce(&Probe) -> T) -> T {
    ask(&Probe {
        variable: &|name| std::env::var_os(name).filter(|value| !value.is_empty()),
        path: &|| {
            std::env::var_os("PATH")
                .map(|path| std::env::split_paths(&path).collect())
                .unwrap_or_default()
        },
        is_file: &|path| path.is_file(),
        directories: &|directory| {
            std::fs::read_dir(directory)
                .map(|entries| {
                    entries
                        .flatten()
                        .filter(|entry| entry.path().is_dir())
                        .filter_map(|entry| entry.file_name().into_string().ok())
                        .collect()
                })
                .unwrap_or_default()
        },
    })
}

/// This machine's kicad-cli.exe (`kicad_cli_on_windows`), looked up once
/// per process. Only asked on Windows.
pub(crate) fn kicad_cli_of_this_windows(major: u32) -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| with_machine(|probe| kicad_cli_on_windows(probe, major)))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up machine: its environment, its PATH and the kicad-cli.exe
    /// and python.exe files it has.
    struct Machine {
        variables: Vec<(&'static str, PathBuf)>,
        path: Vec<PathBuf>,
        files: Vec<PathBuf>,
    }

    impl Machine {
        fn new() -> Self {
            Self {
                variables: vec![
                    ("ProgramFiles", PathBuf::from("programs")),
                    ("LOCALAPPDATA", PathBuf::from("local")),
                ],
                path: vec![PathBuf::from("system"), PathBuf::from("tools")],
                files: Vec::new(),
            }
        }

        /// An install of `series` under `root`.
        fn install(mut self, root: &Path, series: &str) -> Self {
            self.files
                .push(root.join(series).join("bin").join(KICAD_CLI_EXE));
            self
        }

        fn locate(&self) -> Option<PathBuf> {
            kicad_cli_on_windows(
                &Probe {
                    variable: &|name| {
                        self.variables
                            .iter()
                            .find(|(known, _)| *known == name)
                            .map(|(_, value)| value.clone().into_os_string())
                    },
                    path: &|| self.path.clone(),
                    is_file: &|path| self.files.iter().any(|file| file == path),
                    // The series directories of the installs under the
                    // directory, and one that is no series.
                    directories: &|directory| {
                        let mut names: Vec<String> = self
                            .files
                            .iter()
                            .filter_map(|file| file.strip_prefix(directory).ok())
                            .filter_map(|rest| rest.components().next())
                            .map(|name| name.as_os_str().to_string_lossy().into_owned())
                            .collect();
                        names.push("share".into());
                        names
                    },
                },
                10,
            )
        }
    }

    fn all_users() -> PathBuf {
        PathBuf::from("programs").join("KiCad")
    }

    fn one_user() -> PathBuf {
        PathBuf::from("local").join("Programs").join("KiCad")
    }

    fn program(root: &Path, series: &str) -> PathBuf {
        root.join(series).join("bin").join(KICAD_CLI_EXE)
    }

    #[test]
    fn no_kicad_is_none() {
        assert_eq!(Machine::new().locate(), None);
    }

    #[test]
    fn the_path_goes_before_the_install_directories() {
        let mut machine = Machine::new().install(&all_users(), "10.0");
        assert_eq!(machine.locate(), Some(program(&all_users(), "10.0")));
        // The PATH's order decides between two on it.
        machine
            .files
            .push(PathBuf::from("tools").join(KICAD_CLI_EXE));
        assert_eq!(
            machine.locate(),
            Some(PathBuf::from("tools").join(KICAD_CLI_EXE))
        );
        machine
            .files
            .push(PathBuf::from("system").join(KICAD_CLI_EXE));
        assert_eq!(
            machine.locate(),
            Some(PathBuf::from("system").join(KICAD_CLI_EXE))
        );
    }

    #[test]
    fn the_supported_version_goes_before_a_newer_and_an_older_one() {
        let machine = Machine::new()
            .install(&all_users(), "9.0")
            .install(&all_users(), "10.0")
            .install(&all_users(), "11.0");
        assert_eq!(machine.locate(), Some(program(&all_users(), "10.0")));
        // Its newest series, by number: 10.10 is after 10.9.
        let machine = Machine::new()
            .install(&all_users(), "10.9")
            .install(&all_users(), "10.10")
            .install(&all_users(), "10.0");
        assert_eq!(machine.locate(), Some(program(&all_users(), "10.10")));
    }

    #[test]
    fn without_the_supported_version_the_newest_is_found() {
        let machine = Machine::new()
            .install(&all_users(), "8.0")
            .install(&all_users(), "9.0");
        assert_eq!(machine.locate(), Some(program(&all_users(), "9.0")));
        let machine = Machine::new()
            .install(&all_users(), "9.0")
            .install(&one_user(), "11.0");
        assert_eq!(machine.locate(), Some(program(&one_user(), "11.0")));
    }

    #[test]
    fn an_install_for_one_user_is_found_after_the_one_for_every_user() {
        let machine = Machine::new().install(&one_user(), "10.0");
        assert_eq!(machine.locate(), Some(program(&one_user(), "10.0")));
        let machine = machine.install(&all_users(), "10.0");
        assert_eq!(machine.locate(), Some(program(&all_users(), "10.0")));
        // The supported version for one user before an older one for all.
        let machine = Machine::new()
            .install(&all_users(), "9.0")
            .install(&one_user(), "10.0");
        assert_eq!(machine.locate(), Some(program(&one_user(), "10.0")));
    }

    #[test]
    fn the_64_bit_program_directory_is_read_too() {
        let mut machine =
            Machine::new().install(&PathBuf::from("programs64").join("KiCad"), "10.0");
        assert_eq!(machine.locate(), None);
        machine
            .variables
            .push(("ProgramW6432", PathBuf::from("programs64")));
        assert_eq!(
            machine.locate(),
            Some(program(&PathBuf::from("programs64").join("KiCad"), "10.0"))
        );
    }

    #[test]
    fn a_directory_that_is_no_series_or_has_no_program_is_skipped() {
        let mut machine = Machine::new();
        // A series directory without bin\kicad-cli.exe, and a nightly's.
        machine
            .files
            .push(all_users().join("10.0").join("bin").join("kicad.exe"));
        machine.files.push(program(&all_users(), "nightly"));
        assert_eq!(machine.locate(), None);
        assert_eq!(series_of("10.0"), Some((10, 0)));
        assert_eq!(series_of("10"), None);
        assert_eq!(series_of("10.0.1"), None);
        assert_eq!(series_of("share"), None);
    }

    #[test]
    fn python_is_the_one_beside_kicad_cli() {
        let bin = all_users().join("10.0").join("bin");
        let cli = bin.join(KICAD_CLI_EXE);
        let python = bin.join(PYTHON_EXE);
        assert_eq!(
            python_on_windows(&cli, &|path| path == python),
            python.clone().into_os_string()
        );
        // None beside it (a wrapper named by PCB_KICAD_CLI), or kicad-cli
        // not found (the bare name): the PATH's python.
        assert_eq!(
            python_on_windows(&cli, &|_| false),
            OsString::from("python")
        );
        assert_eq!(
            python_on_windows(Path::new("kicad-cli"), &|_| true),
            OsString::from("python")
        );
    }
}
