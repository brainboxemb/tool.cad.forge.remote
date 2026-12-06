//! Local Explorer inventory, independent of GUI and remote workspace grants.
use std::{fs, path::{Path, PathBuf}};

const MAX_ENTRIES: usize = 4096;
const MAX_DEPTH: usize = 24;

#[derive(Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub children: Option<Vec<Entry>>,
}

#[derive(Debug)]
pub struct Inventory {
    pub root: PathBuf,
    pub entries: Vec<Entry>,
    pub incomplete: bool,
}

impl Inventory {
    pub fn scan(root: &Path) -> Result<Self, String> {
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        if !root.is_dir() { return Err("Select an existing folder".into()); }
        let mut budget = MAX_ENTRIES;
        let mut incomplete = false;
        let entries = scan_dir(&root, &root, 0, &mut budget, &mut incomplete)
            .map_err(|e| format!("Cannot read folder: {e}"))?;
        Ok(Self { root, entries, incomplete })
    }

    /// Recheck a selected Python path before handing it to the existing local file worker.
    pub fn source_path(&self, path: &Path) -> Result<PathBuf, String> {
        if path.extension().and_then(|s| s.to_str()) != Some("py") {
            return Err("Only Python source can be opened in the model editor".into());
        }
        self.checked_file(path)
    }

    pub fn project_path(&self, path: &Path) -> Result<PathBuf, String> {
        if path.file_name().and_then(|s| s.to_str()) != Some(crate::project::FILE_NAME) {
            return Err("Select proj.yml".into());
        }
        self.checked_file(path)
    }

    fn checked_file(&self, path: &Path) -> Result<PathBuf, String> {
        let resolved = path.canonicalize().map_err(|e| e.to_string())?;
        if resolved != path || !resolved.starts_with(&self.root) || !resolved.is_file() {
            return Err("File moved or is outside the Explorer folder".into());
        }
        Ok(resolved)
    }
}

fn scan_dir(root: &Path, dir: &Path, depth: usize, budget: &mut usize, incomplete: &mut bool)
    -> std::io::Result<Vec<Entry>>
{
    if depth >= MAX_DEPTH { *incomplete = true; return Ok(vec![]); }
    let mut entries = Vec::new();
    for item in fs::read_dir(dir)? {
        if *budget == 0 { *incomplete = true; break; }
        *budget -= 1;
        let Ok(item) = item else { *incomplete = true; continue; };
        let name = item.file_name();
        if matches!(name.to_str(), Some(".git" | "__pycache__" | ".venv")) { continue; }
        let path = item.path();
        let Ok(kind) = item.file_type() else { *incomplete = true; continue; };
        if !kind.is_dir() && !kind.is_file() { continue; }
        // Also refuse directory junctions / redirected entries whose canonical path differs.
        if path.canonicalize().ok().as_deref() != Some(path.as_path()) || !path.starts_with(root) {
            *incomplete = true; continue;
        }
        let children = if kind.is_dir() {
            match scan_dir(root, &path, depth + 1, budget, incomplete) {
                Ok(children) => Some(children),
                Err(_) => { *incomplete = true; Some(vec![]) }
            }
        } else { None };
        entries.push(Entry { path, children });
    }
    entries.sort_by(|a, b| b.children.is_some().cmp(&a.children.is_some())
        .then_with(|| a.path.cmp(&b.path)));
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_nested_project_and_preserves_directory_order() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir(root.join("cbpf")).unwrap();
        fs::write(root.join("cbpf/model.py"), "Box(1,2,3)").unwrap();
        fs::write(root.join("cbpf/proj.yml"), "schema: 1").unwrap();
        fs::write(root.join("model.yml"), "title: Box").unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        let tree = Inventory::scan(&root).unwrap();
        assert!(!tree.incomplete);
        assert_eq!(tree.entries.len(), 2);
        let children = tree.entries[0].children.as_ref().unwrap();
        assert_eq!(children.len(), 2);
        assert_eq!(tree.source_path(&root.join("cbpf/model.py")).unwrap(), root.join("cbpf/model.py"));
        assert!(tree.source_path(&root.join("cbpf/proj.yml")).is_err());
        assert!(Inventory::scan(&root.join("model.yml")).is_err());
    }

    #[test]
    fn refuses_outside_paths_and_refreshes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir(root.join("model")).unwrap();
        let outside = root.join("outside.py");
        fs::write(&outside, "").unwrap();
        let tree = Inventory::scan(&root.join("model")).unwrap();
        assert!(tree.source_path(&outside).is_err());
        fs::write(root.join("model/new.py"), "").unwrap();
        assert!(tree.entries.is_empty());
        assert_eq!(Inventory::scan(&tree.root).unwrap().entries.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn skips_symlink_cycles_and_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::os::unix::fs::symlink(&root, root.join("cycle")).unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join("linked.py")).unwrap();
        let tree = Inventory::scan(&root).unwrap();
        assert!(tree.entries.is_empty());
        assert!(tree.source_path(&root.join("linked.py")).is_err());
    }
}
