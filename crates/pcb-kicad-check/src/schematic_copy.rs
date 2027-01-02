// Copyright (C) 2026 Florian Loitsch.

//! A schematic as KiCad may open it: a private copy of its sheets.
//!
//! Every kicad-cli command writes the project's local state
//! (`<name>.kicad_prl`) beside the file it opens when there is none. The
//! directory of a schematic somebody hands in is theirs, so KiCad opens a
//! copy: the sheets, the project's settings and its library tables, at the
//! same places relative to each other under a scratch directory.

use crate::native_report::ReportDirectory;
use pcb_kicad_file::fs_util::canonical_path;
use pcb_kicad_file::kicad_sexpr::{Expr, parse};
use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf, Prefix},
};

/// The copy, removed when it is dropped.
pub struct SchematicCopy {
    schematic: PathBuf,
    /// Where the original's file system root lies in the copy, and how a
    /// path of the original starts there: nothing, or a drive (`C:`).
    root: (PathBuf, String),
    _scratch: ReportDirectory,
}

/// `path` without `.` and `..`, resolved by name as KiCad does.
fn by_name(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                plain.pop();
            }
            part => plain.push(part),
        }
    }
    plain
}

/// The files the sheets of `text` name.
fn sheet_files(text: &str) -> Vec<String> {
    let Ok(schematic) = parse(text) else {
        return Vec::new();
    };
    schematic
        .children()
        .iter()
        .filter(|item| item.head() == Some("sheet"))
        .flat_map(Expr::children)
        .filter(|item| {
            item.head() == Some("property")
                && matches!(
                    item.children().get(1).and_then(Expr::atom),
                    Some("Sheetfile" | "Sheet file")
                )
        })
        .filter_map(|item| item.children().get(2)?.atom())
        .map(|name| name.replace('\\', "/"))
        .collect()
}

impl SchematicCopy {
    pub fn new(input: &Path) -> Result<Self, String> {
        let input = std::path::absolute(input)
            .map(|path| by_name(&path))
            .map_err(|error| format!("failed to read {}: {error}", input.display()))?;
        let project = input.parent().ok_or("a schematic needs a directory")?;
        let scratch = ReportDirectory::new(&std::env::temp_dir())?;
        let base = canonical_path(&scratch.0).map_err(|error| error.to_string())?;
        // The whole path is kept, so a library table's `${KIPRJMOD}/..`
        // stays inside the copy.
        let drive = match input.components().next() {
            Some(Component::Prefix(prefix)) => match prefix.kind() {
                Prefix::Disk(letter) => char::from(letter).to_string(),
                _ => return Err(format!("no copy of a network path: {}", input.display())),
            },
            _ => String::new(),
        };
        let root = base.join(format!("root{drive}"));
        let place = |path: &Path| -> PathBuf {
            path.components()
                .filter(|part| matches!(part, Component::Normal(_)))
                .fold(root.clone(), |place, part| place.join(part))
        };
        let copy = |path: &Path| -> Result<(), String> {
            let target = place(path);
            fs::create_dir_all(target.parent().expect("a file below the root"))
                .and_then(|()| fs::copy(path, &target))
                .map(|_| ())
                .map_err(|error| format!("failed to copy {}: {error}", path.display()))
        };
        for companion in [
            input.with_extension("kicad_pro"),
            input.with_extension("kicad_prl"),
            project.join("sym-lib-table"),
            project.join("fp-lib-table"),
        ] {
            if companion.is_file() {
                copy(&companion)?;
            }
        }
        copy(&input)?;
        let mut seen = BTreeSet::from([input.clone()]);
        let mut pending = vec![input.clone()];
        while let Some(sheet) = pending.pop() {
            let text = fs::read_to_string(&sheet).unwrap_or_default();
            for name in sheet_files(&text) {
                let name = ["${KIPRJMOD}/", "$(KIPRJMOD)/"]
                    .iter()
                    .find_map(|variable| name.strip_prefix(variable))
                    .unwrap_or(&name);
                // KiCad reads a sheet with a whole path where it is.
                if Path::new(name).is_absolute() {
                    continue;
                }
                for folder in [sheet.parent().unwrap_or(project), project] {
                    let file = by_name(&folder.join(name));
                    if file.is_file() && seen.insert(file.clone()) {
                        copy(&file)?;
                        pending.push(file);
                    }
                }
            }
        }
        Ok(Self {
            schematic: place(&input),
            root: (root, if drive.is_empty() { drive } else { drive + ":" }),
            _scratch: scratch,
        })
    }

    /// The copied root sheet.
    pub fn schematic(&self) -> &Path {
        &self.schematic
    }

    /// `text` as KiCad would have written it about the original: its paths
    /// into the copy name the original's files.
    pub fn original_paths(&self, text: &str) -> String {
        let (root, original) = &self.root;
        let root = root.display().to_string();
        text.replace(&root.replace('\\', "\\\\"), original)
            .replace(&root, original)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_holds_the_sheets_at_their_places_and_names_the_originals() {
        let scratch = ReportDirectory::new(&std::env::temp_dir()).unwrap();
        let base = std::path::absolute(&scratch.0).unwrap();
        // Joined by component: the copy names the original with the
        // platform's separators throughout.
        let project = base.join("work").join("board");
        fs::create_dir_all(project.join("sub")).unwrap();
        fs::create_dir(base.join("work").join("common")).unwrap();
        let sheet = |key: &str, file: &str| format!(r#"(sheet (property "{key}" "{file}"))"#);
        let schematic = |sheets: &str| format!("(kicad_sch {sheets})");
        let write = |file: &str, text: &str| fs::write(project.join(file), text).unwrap();
        write(
            "main.kicad_sch",
            &schematic(
                &[
                    sheet("Sheetfile", "sub/a.kicad_sch"),
                    sheet("Sheet file", "../common/b.kicad_sch"),
                    sheet("Sheetfile", "${KIPRJMOD}/c.kicad_sch"),
                    sheet("Sheetfile", "missing.kicad_sch"),
                ]
                .concat(),
            ),
        );
        // A sheet's own sheets are named from its folder; a cycle ends.
        write(
            "sub/a.kicad_sch",
            &schematic(&sheet("Sheetfile", "d.kicad_sch")),
        );
        write(
            "sub/d.kicad_sch",
            &schematic(&sheet("Sheetfile", "a.kicad_sch")),
        );
        write("../common/b.kicad_sch", &schematic(""));
        write("c.kicad_sch", &schematic(""));
        write("main.kicad_pro", "{}");
        write("sym-lib-table", "(sym_lib_table)");
        write("other.kicad_sch", &schematic(""));

        let copy = SchematicCopy::new(&project.join("sub/../main.kicad_sch")).unwrap();
        let folder = copy.schematic().parent().unwrap();
        for file in [
            "main.kicad_sch",
            "sub/a.kicad_sch",
            "sub/d.kicad_sch",
            "../common/b.kicad_sch",
            "c.kicad_sch",
            "main.kicad_pro",
            "sym-lib-table",
        ] {
            assert_eq!(
                fs::read(folder.join(file)).unwrap(),
                fs::read(project.join(file)).unwrap(),
                "{file}"
            );
        }
        assert!(!folder.join("other.kicad_sch").exists());
        let named = |path: &Path| format!("(source \"{}\")", path.display());
        assert_eq!(
            copy.original_paths(&named(copy.schematic())),
            named(&project.join("main.kicad_sch"))
        );
        let place = copy.root.0.clone();
        drop(copy);
        assert!(!place.exists());
        assert!(SchematicCopy::new(&project.join("missing.kicad_sch")).is_err());
    }
}
