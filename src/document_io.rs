//! Shared document file operations. Remote access is restricted to an explicitly granted private directory.
use crate::mcp::MAX_SOURCE;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub fn read(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("Open failed: {e}"))?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Not a regular file".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_SOURCE { return Err("File exceeds 64 KiB".into()); }
    String::from_utf8(bytes).map_err(|_| "Source is not UTF-8".into())
}

pub fn save(path: &Path, source: &str, overwrite: bool) -> Result<(), String> {
    if source.len() > MAX_SOURCE { return Err("Source exceeds 64 KiB".into()); }
    if overwrite {
        // A local, explicitly selected destination may be replaced. Publish only after writing.
        let parent = path.parent().ok_or("Missing destination directory")?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        temporary.write_all(source.as_bytes()).map_err(|e| e.to_string())?;
        temporary.as_file().sync_all().map_err(|e| e.to_string())?;
        temporary.persist(path).map_err(|e| format!("Save failed: {e}"))?;
    } else {
        // Never overwrite in the remote workspace. Atomic no-clobber publication.
        let parent = path.parent().ok_or("Missing destination directory")?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        temporary.write_all(source.as_bytes()).map_err(|e| e.to_string())?;
        temporary.as_file().sync_all().map_err(|e| e.to_string())?;
        temporary.persist_noclobber(path).map_err(|e| format!("Save failed: {e}"))?;
    }
    Ok(())
}

pub fn workspace(path: &Path) -> Result<PathBuf, String> {
    let root = path.canonicalize().map_err(|e| e.to_string())?;
    if !root.is_dir() { return Err("Remote workspace must be an existing private directory".into()); }
    Ok(root)
}

pub fn remote_path(root: &Path, name: &str, writing: bool) -> Result<PathBuf, String> {
    // Simple portable filenames only. No path separators, device names, ADS, or traversal.
    let stem = name.strip_suffix(".py").ok_or("Expected a .py filename")?;
    if stem.is_empty() || stem.len() > 100 || !stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return Err("Only simple Python filenames are permitted in the remote workspace".into());
    }
    let upper = stem.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4 && (upper.starts_with("COM") || upper.starts_with("LPT")) && upper.as_bytes()[3].is_ascii_digit()) {
        return Err("Reserved device name".into());
    }
    if root.canonicalize().map_err(|e| e.to_string())? != root {
        return Err("Remote workspace moved".into());
    }
    let path = root.join(name);
    match fs::symlink_metadata(&path) {
        Ok(meta) if !meta.file_type().is_file() => return Err("Not a regular workspace file".into()),
        Ok(_) if writing => return Err("Destination exists; remote overwrite is not supported".into()),
        Ok(_) => {
            if path.canonicalize().map_err(|e| e.to_string())?.parent() != Some(root) {
                return Err("File is outside the workspace".into());
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && writing => (),
        Err(e) => return Err(e.to_string()),
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_bytes_and_no_clobber() {
        let temp = tempfile::tempdir().unwrap();
        let root = workspace(temp.path()).unwrap();
        let path = remote_path(&root, "model.py", true).unwrap();
        save(&path, "# café\r\n", false).unwrap();
        assert_eq!(read(&path).unwrap(), "# café\r\n");
        assert!(save(&path, "other", false).is_err());
        assert!(remote_path(&root, "model.py", true).is_err());
        assert_eq!(read(&path).unwrap(), "# café\r\n");
        for bad in ["../model.py", "/model.py", "CON.py", "a:b.py", "a\\b.py", "a.txt"] {
            assert!(remote_path(&root, bad, true).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks() {
        let temp = tempfile::tempdir().unwrap();
        let root = workspace(temp.path()).unwrap();
        let external = tempfile::NamedTempFile::new().unwrap();
        std::os::unix::fs::symlink(external.path(), root.join("link.py")).unwrap();
        assert!(remote_path(&root, "link.py", false).is_err());
    }
}
