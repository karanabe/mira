//! Directory navigation over the discovered Markdown paths. No independent
//! filesystem reads: ignore rules and containment stay with the repository.
use crate::files::RootRelativePath;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub path: String,
    pub directory: bool,
    pub depth: usize,
}
#[derive(Default)]
pub(super) struct Directory {
    expanded: BTreeSet<String>,
    pub selected: usize,
}
impl Directory {
    pub fn entries(&self, files: &[RootRelativePath]) -> Vec<Entry> {
        let mut nodes = BTreeMap::new();
        for file in files {
            let parts: Vec<_> = file.as_str().split('/').collect();
            for i in 0..parts.len() {
                let path = parts[..=i].join("/");
                let directory = i + 1 < parts.len();
                nodes.entry(path.clone()).or_insert(Entry {
                    path,
                    directory,
                    depth: i,
                });
            }
        }
        // Sort each directory's children with directories before files.
        let mut children: BTreeMap<&str, Vec<&Entry>> = BTreeMap::new();
        for entry in nodes.values() {
            children
                .entry(entry.path.rsplit_once('/').map_or("", |(parent, _)| parent))
                .or_default()
                .push(entry);
        }
        for siblings in children.values_mut() {
            siblings.sort_by_key(|e| (!e.directory, &e.path));
        }
        let mut visible = Vec::new();
        let mut pending: Vec<_> = children
            .get("")
            .into_iter()
            .flatten()
            .rev()
            .copied()
            .collect();
        while let Some(entry) = pending.pop() {
            visible.push(entry.clone());
            if entry.directory && self.expanded.contains(&entry.path) {
                pending.extend(
                    children
                        .get(entry.path.as_str())
                        .into_iter()
                        .flatten()
                        .rev()
                        .copied(),
                );
            }
        }
        visible
    }
    pub fn reveal(&mut self, path: Option<&RootRelativePath>, files: &[RootRelativePath]) {
        if let Some(path) = path {
            for (i, _) in path.as_str().match_indices('/') {
                self.expanded.insert(path.as_str()[..i].into());
            }
            self.selected = self
                .entries(files)
                .iter()
                .position(|entry| entry.path == path.as_str())
                .unwrap_or(0);
        } else {
            self.selected = 0;
        }
    }
    pub fn label(&self, entry: &Entry) -> String {
        format!(
            "{}{} {}{}",
            "  ".repeat(entry.depth),
            if !entry.directory {
                " "
            } else if self.expanded.contains(&entry.path) {
                "v"
            } else {
                ">"
            },
            entry.path.rsplit('/').next().unwrap_or(&entry.path),
            if entry.directory { "/" } else { "" }
        )
    }
    pub fn expand(&mut self, entry: &Entry, toggle: bool) {
        if !toggle || !self.expanded.remove(&entry.path) {
            self.expanded.insert(entry.path.clone());
        }
    }
    pub fn parent(&mut self, files: &[RootRelativePath]) {
        let entries = self.entries(files);
        let Some(entry) = entries.get(self.selected) else {
            return;
        };
        if entry.directory && self.expanded.remove(&entry.path) {
            return;
        }
        if let Some((parent, _)) = entry.path.rsplit_once('/') {
            self.selected = entries.iter().position(|e| e.path == parent).unwrap_or(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_directories_expand_collapse_and_reveal_current_file() {
        let files = [
            "README.md",
            "docs/start.md",
            "docs/deep/guide.md",
            "other/a.md",
        ]
        .map(|s| RootRelativePath::new(s).unwrap());
        let mut tree = Directory::default();
        assert_eq!(
            tree.entries(&files)
                .iter()
                .map(|e| e.path.as_str())
                .collect::<Vec<_>>(),
            ["docs", "other", "README.md"]
        );
        tree.reveal(Some(&files[2]), &files);
        assert_eq!(
            tree.entries(&files)[tree.selected].path,
            "docs/deep/guide.md"
        );
        tree.parent(&files);
        assert_eq!(tree.entries(&files)[tree.selected].path, "docs/deep");
        tree.parent(&files);
        assert!(
            !tree
                .entries(&files)
                .iter()
                .any(|e| e.path == "docs/deep/guide.md")
        );
        tree.reveal(None, &[]);
        tree.parent(&[]);
        assert!(tree.entries(&[]).is_empty());
    }
}
