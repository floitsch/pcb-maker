// Copyright (C) 2026 Toit contributors.

//! Files and directories: hashes, JSON, tree copies.

use super::*;

pub fn file_sha256(path: &Path) -> Result<String, String> {
    let contents =
        fs::read(path).map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(contents)))
}

/// `fs::canonicalize`, on Windows without the verbatim prefix (`\\?\`) it
/// puts before a drive's path: such a path takes no `/` as a separator
/// (a table's `${KIPRJMOD}/lib.pretty` joined to it names nothing),
/// kicad-cli and Python do not take it everywhere, and messages show it.
/// A path that needs the prefix keeps it.
pub fn canonical_path(path: impl AsRef<Path>) -> std::io::Result<PathBuf> {
    let path = fs::canonicalize(path)?;
    if cfg!(windows)
        && let Some(plain) = path.to_str().and_then(without_verbatim_prefix)
    {
        return Ok(PathBuf::from(plain));
    }
    Ok(path)
}

/// `\\?\C:\a\b` as `C:\a\b`; None for any other path and for one that
/// is only valid with the prefix (longer than Windows's 260, or with a
/// part that ends in a dot or a space, which Windows otherwise trims).
fn without_verbatim_prefix(path: &str) -> Option<&str> {
    let plain = path.strip_prefix(r"\\?\")?;
    let bytes = plain.as_bytes();
    let drive =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    (drive
        && plain.len() < 248
        && !plain
            .split('\\')
            .any(|part| part.ends_with('.') || part.ends_with(' ')))
    .then_some(plain)
}

/// Snapshot authored rules, schematic and libraries for independent native checks.
pub fn project_companion_hashes(project: &Path) -> Result<BTreeMap<PathBuf, String>, String> {
    let mut inputs = BTreeMap::new();
    let mut directories = vec![project.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for child in fs::read_dir(directory).map_err(|error| error.to_string())? {
            let child = child.map_err(|error| error.to_string())?;
            let kind = child.file_type().map_err(|error| error.to_string())?;
            let path = child.path();
            if kind.is_dir() {
                directories.push(path);
                continue;
            }
            if kind.is_symlink() {
                return Err(format!(
                    "cannot verify a symlinked project input {}",
                    path.display()
                ));
            }
            if matches!(
                path.extension().and_then(|kind| kind.to_str()),
                Some("kicad_pro" | "kicad_dru" | "kicad_sch" | "sch" | "kicad_sym" | "kicad_mod")
            ) || matches!(
                path.file_name().and_then(|name| name.to_str()),
                Some("fp-lib-table" | "sym-lib-table")
            ) {
                let relative = path
                    .strip_prefix(project)
                    .map_err(|error| error.to_string())?;
                inputs.insert(relative.to_owned(), file_sha256(&path)?);
            }
        }
    }
    Ok(inputs)
}

pub fn write_typed_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let serialized = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    fs::write(path, format!("{serialized}\n"))
        .map_err(|error| format!("failed to write {}: {error}", path.display()))
}

pub fn read_typed_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    let source = fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    serde_json::from_str(&source)
        .map_err(|error| format!("failed to parse {}: {error}", path.display()))
}

/// Why `part` cannot be one file name inside a directory, if it cannot:
/// empty, `.` or `..`, a path separator or NUL in it, or a leading `~` or
/// `$` (a home directory or a variable to a shell or to KiCad's paths).
/// Names from files and arguments (a board id, a footprint library's
/// nickname, a footprint's name) pass this before they are joined to a
/// directory, so that a hostile board cannot make a path outside it.
pub fn file_name_error(part: &str) -> Option<&'static str> {
    if part.is_empty() {
        Some("is empty")
    } else if part == "." || part == ".." {
        Some("names a directory")
    } else if part.contains(['/', '\\', '\0']) {
        Some("holds a path separator")
    } else if part.starts_with(['~', '$']) {
        Some("starts with ~ or $")
    } else {
        None
    }
}

/// The input's error when `board_id` is not a file stem: every command
/// joins `<board-id>.kicad_pcb` (and `.kicad_sch`, `.kicad_pro`) to a
/// directory it was given, and a board id of `../../x` would read and
/// write beside it.
pub fn check_board_id(board_id: &str) -> Result<(), String> {
    match file_name_error(board_id) {
        None => Ok(()),
        Some(why) => Err(crate::exit::input_error(format!(
            "the board id {board_id:?} {why}: give the board file's stem (<board-id>.kicad_pcb in the project directory)"
        ))),
    }
}

/// How deep `copy_library_tree` goes: a library is a folder of files
/// (`.pretty`, `.3dshapes`) or one file.
const LIBRARY_DEPTH: usize = 8;

/// Copies a project's library (`from`, a folder or a file) to `to`, for
/// an import's output project (`output`). As `copy_directory_tree` does,
/// a directory that holds the output is not copied (the project into its
/// own `out`), and links are not followed: a link in a library (`lib ->
/// .`) is left out, with a note. `from` itself (a library the project's
/// fp-lib-table names) must lie in `project`, links resolved, and must not
/// hold `output` (`${KIPRJMOD}/.`): otherwise it is not copied, with a
/// note (the board does not need it: its footprints are in it). Until
/// 2026-10-21 such a table copied the project into its own output, again
/// and again, until the path grew too long.
pub fn copy_library_tree(
    from: &Path,
    to: &Path,
    project: &Path,
    output: &Path,
) -> Result<(), String> {
    let (Ok(source), Ok(project), Ok(output)) = (
        crate::fs_util::canonical_path(from),
        crate::fs_util::canonical_path(project),
        crate::fs_util::canonical_path(output),
    ) else {
        // Not there (a table's entry for a library never made): nothing
        // to copy, as before.
        return Ok(());
    };
    if !source.starts_with(&project) {
        eprintln!(
            "import: the library {} lies outside the project {} (a link?): not copied",
            from.display(),
            project.display()
        );
        return Ok(());
    }
    if output.starts_with(&source) {
        eprintln!(
            "import: the library {} holds the output directory {}: not copied into itself",
            from.display(),
            output.display()
        );
        return Ok(());
    }
    copy_library_entries(&source, to, &output, 0)
}

fn copy_library_entries(from: &Path, to: &Path, output: &Path, depth: usize) -> Result<(), String> {
    let kind = fs::symlink_metadata(from)
        .map_err(|error| format!("failed to read {}: {error}", from.display()))?
        .file_type();
    if kind.is_file() {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
        }
        fs::copy(from, to)
            .map_err(|error| format!("failed to copy {}: {error}", from.display()))?;
        return Ok(());
    }
    if !kind.is_dir() {
        eprintln!(
            "import: {} is not a file or a folder (a link?): not copied",
            from.display()
        );
        return Ok(());
    }
    if depth >= LIBRARY_DEPTH {
        eprintln!(
            "import: {} is more than {LIBRARY_DEPTH} folders deep in its library: not copied",
            from.display()
        );
        return Ok(());
    }
    if crate::fs_util::canonical_path(from).is_ok_and(|path| output.starts_with(path)) {
        return Ok(());
    }
    fs::create_dir_all(to)
        .map_err(|error| format!("failed to create {}: {error}", to.display()))?;
    for entry in fs::read_dir(from)
        .map_err(|error| format!("failed to read {}: {error}", from.display()))?
        .flatten()
    {
        copy_library_entries(
            &entry.path(),
            &to.join(entry.file_name()),
            output,
            depth + 1,
        )?;
    }
    Ok(())
}

pub fn copy_directory_tree(source: &Path, destination: &Path) -> Result<(), String> {
    if destination.exists() {
        return Err(format!(
            "refusing to overwrite KiCad action artifact {}",
            destination.display()
        ));
    }
    fs::create_dir(destination).map_err(|error| {
        format!(
            "failed to create KiCad action artifact {}: {error}",
            destination.display()
        )
    })?;
    // An output directory inside the project is not copied into itself.
    let root =
        crate::fs_util::canonical_path(destination).unwrap_or_else(|_| destination.to_path_buf());
    copy_directory_entries(source, destination, &root)
}

fn copy_directory_entries(source: &Path, destination: &Path, root: &Path) -> Result<(), String> {
    for entry in fs::read_dir(source)
        .map_err(|error| format!("failed to read {}: {error}", source.display()))?
    {
        let entry = entry.map_err(|error| format!("failed to read directory entry: {error}"))?;
        let file_type = entry.file_type().map_err(|error| {
            format!(
                "failed to inspect KiCad artifact {}: {error}",
                entry.path().display()
            )
        })?;
        let target = destination.join(entry.file_name());
        if file_type.is_dir() {
            if crate::fs_util::canonical_path(entry.path()).is_ok_and(|path| root.starts_with(path))
            {
                continue;
            }
            fs::create_dir(&target).map_err(|error| {
                format!(
                    "failed to create KiCad action artifact {}: {error}",
                    target.display()
                )
            })?;
            copy_directory_entries(&entry.path(), &target, root)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), &target).map_err(|error| {
                format!(
                    "failed to copy KiCad artifact {} to {}: {error}",
                    entry.path().display(),
                    target.display()
                )
            })?;
        } else {
            return Err(format!(
                "KiCad reference-action source contains unsupported non-file artifact {}",
                entry.path().display()
            ));
        }
    }
    Ok(())
}

pub fn read_json(path: &Path) -> Result<serde_json::Value, String> {
    let source = fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    serde_json::from_str(&source)
        .map_err(|error| format!("failed to parse {}: {error}", path.display()))
}

/// A unique name for a temporary file next to `path`.
pub fn temporary_next_to(path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_nanos())
        .unwrap_or(0);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(
        ".{name}.{}.{nonce}.{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Writes `bytes` to `path` so that readers see the old file or the whole
/// new one: a temporary file in the same directory, renamed into place.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temporary = temporary_next_to(path);
    let written = fs::write(&temporary, bytes)
        .map_err(|error| format!("failed to write {}: {error}", temporary.display()))
        .and_then(|()| {
            fs::rename(&temporary, path)
                .map_err(|error| format!("failed to rename to {}: {error}", path.display()))
        });
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drives_path_loses_the_verbatim_prefix() {
        assert_eq!(
            without_verbatim_prefix(r"\\?\C:\Users\a\board"),
            Some(r"C:\Users\a\board")
        );
        assert_eq!(without_verbatim_prefix(r"\\?\d:\"), Some(r"d:\"));
        // Not a drive's path, or no prefix at all.
        assert_eq!(without_verbatim_prefix(r"\\?\UNC\server\share\a"), None);
        assert_eq!(without_verbatim_prefix(r"C:\Users\a"), None);
        assert_eq!(without_verbatim_prefix("/home/a/board"), None);
        // Only valid with the prefix.
        assert_eq!(without_verbatim_prefix(r"\\?\C:\a\name. \b"), None);
        assert_eq!(without_verbatim_prefix(r"\\?\C:\a\name.\b"), None);
        let long = format!(r"\\?\C:\{}", "a".repeat(260));
        assert_eq!(without_verbatim_prefix(&long), None);
        // Elsewhere the path is fs::canonicalize's.
        let here = std::env::temp_dir();
        if !cfg!(windows) {
            assert_eq!(
                canonical_path(&here).unwrap(),
                fs::canonicalize(&here).unwrap()
            );
        }
        assert!(!canonical_path(&here).unwrap().starts_with(r"\\?\"));
    }

    #[test]
    fn a_name_joined_to_a_directory_stays_in_it() {
        for name in ["board", "my board.v2", "a..b", "R_0603"] {
            assert_eq!(file_name_error(name), None, "{name}");
            assert!(check_board_id(name).is_ok());
        }
        for name in ["", ".", "..", "../x", "a/b", "a\\b", "~x", "$HOME", "x\0y"] {
            assert!(file_name_error(name).is_some(), "{name:?}");
            let error = check_board_id(name).unwrap_err();
            assert!(crate::exit::is_input_error(&error), "{error}");
        }
    }
}
