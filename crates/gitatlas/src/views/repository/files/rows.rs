//! What each row of the list shows. No interface.

use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
};

use super::{Section, SectionKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Row {
    /// Of a section, by its place.
    Title(usize),
    Folder {
        section: usize,
        path: PathBuf,
        name: String,
        depth: usize,
        is_open: bool,
    },
    /// `index` is the place of the file in its section.
    File {
        section: usize,
        index: usize,
        depth: usize,
    },
}

#[derive(Debug, Default)]
struct Folder {
    folders: BTreeMap<OsString, Folder>,
    files: Vec<usize>,
}

pub(super) fn rows(
    sections: &[Section],
    as_tree: bool,
    closed: &HashSet<(SectionKind, PathBuf)>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    for (section, content) in sections.iter().enumerate() {
        rows.push(Row::Title(section));
        if !as_tree {
            let files = 0..content.files.len();
            rows.extend(files.map(|index| Row::File { section, index, depth: 0 }));
            continue;
        }
        let mut root = Folder::default();
        for (index, change) in content.files.iter().enumerate() {
            let mut folder = &mut root;
            for part in change.path.parent().into_iter().flat_map(Path::iter) {
                folder = folder.folders.entry(part.to_owned()).or_default();
            }
            folder.files.push(index);
        }
        let is_open = |path: &Path| !closed.contains(&(content.kind, path.to_path_buf()));
        add(&root, Path::new(""), 0, section, &is_open, &mut rows);
    }
    rows
}

fn add(
    folder: &Folder,
    path: &Path,
    depth: usize,
    section: usize,
    is_open: &dyn Fn(&Path) -> bool,
    rows: &mut Vec<Row>,
) {
    for (name, mut inside) in &folder.folders {
        let mut name = PathBuf::from(name);
        // A folder with only another folder in it goes on the same row.
        while let (Some((next, only)), 1, true) =
            (inside.folders.first_key_value(), inside.folders.len(), inside.files.is_empty())
        {
            name.push(next);
            inside = only;
        }
        let path = path.join(&name);
        let (is_open_now, name) = (is_open(&path), name.display().to_string());
        rows.push(Row::Folder { section, path: path.clone(), name, depth, is_open: is_open_now });
        if is_open_now {
            add(inside, &path, depth + 1, section, is_open, rows);
        }
    }
    rows.extend(folder.files.iter().map(|index| Row::File { section, index: *index, depth }));
}

#[cfg(test)]
mod tests {
    use gitatlas_core::vcs::git::{Change, ChangeKind};

    use super::*;

    fn drawn(paths: &[&str], as_tree: bool, closed: &[&str]) -> Vec<String> {
        let files = paths.iter().map(|path| Change {
            path: path.into(),
            original: None,
            kind: ChangeKind::Modified,
        });
        let section = Section { kind: SectionKind::Commit, files: files.collect() };
        let closed = closed.iter().map(|path| (SectionKind::Commit, path.into())).collect();
        rows(&[section], as_tree, &closed)
            .into_iter()
            .map(|row| match row {
                Row::Title(_) => "título".into(),
                Row::Folder { name, depth, is_open, .. } => {
                    format!("{}{name}/{}", " ".repeat(depth), if is_open { "" } else { "..." })
                }
                Row::File { index, depth, .. } => format!("{}{index}", " ".repeat(depth)),
            })
            .collect()
    }

    #[test]
    fn a_list_keeps_the_order_of_the_files() {
        assert_eq!(drawn(&["b/x", "a"], false, &[]), ["título", "0", "1"]);
    }

    #[test]
    fn a_tree_puts_folders_first_and_joins_the_lonely_ones() {
        let paths = ["LEIAME", "src/graph/a.rs", "src/graph/b.rs", "docs/guia/pt/x.md", "src/z.rs"];
        let expected =
            ["título", "docs/guia/pt/", " 3", "src/", " graph/", "  1", "  2", " 4", "0"];
        assert_eq!(drawn(&paths, true, &[]), expected);
        let expected = ["título", "docs/guia/pt/", " 3", "src/...", "0"];
        assert_eq!(drawn(&paths, true, &["src"]), expected);
    }
}
