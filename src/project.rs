//! Versioned project descriptor. This module owns configuration, not Python import resolution.
use crate::document_io;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "proj.yml";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub schema: u32,
    pub entry: String,
    #[serde(default)]
    pub import_paths: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Project {
    pub path: PathBuf,
    pub settings: Settings,
    pub source: String,
}

impl Settings {
    /// Serialize project settings using the standard YAML representation.
    pub fn to_yaml(&self) -> Result<String, String> {
        let source = serde_yaml_ng::to_string(self).map_err(|error| error.to_string())?;
        Self::parse(&source)?;
        Ok(source)
    }

    pub fn parse(source: &str) -> Result<Self, String> {
        if source.len() > crate::mcp::MAX_SOURCE { return Err("Project descriptor exceeds 64 KiB".into()); }
        let settings: Self = serde_yaml_ng::from_str(source).map_err(|error| error.to_string())?;
        if settings.schema != 1 { return Err("Unsupported project schema; expected 1".into()); }
        if !portable_relative(&settings.entry)
            || settings.entry.split('/').any(|p| matches!(p, "." | ".." | "") || p.contains(['*', '?', '[', ']']))
            || !settings.entry.ends_with(".py") {
            return Err("Project entry must be a relative Python file inside the project".into());
        }
        if settings.import_paths.len() > 128 || settings.import_paths.iter().any(|path| !portable_relative(path)) {
            return Err("Expected at most 128 portable relative import paths".into());
        }
        Ok(settings)
    }
}

impl Project {
    /// Explicit local creation for a saved Python script. Never overwrite an existing descriptor.
    pub fn create(script: &Path) -> Result<Self, String> {
        let script = script.canonicalize().map_err(|error| error.to_string())?;
        let root = script.parent().ok_or("Script has no parent folder")?;
        let entry = script.file_name().and_then(|name| name.to_str()).ok_or("Non-UTF-8 script name")?;
        let settings = Settings { schema: 1, entry: entry.to_owned(), import_paths: Vec::new() };
        let source = settings.to_yaml()?;
        let path = root.join(FILE_NAME);
        let project = Self { path, settings, source };
        project.entry()?;
        document_io::save(&project.path, &project.source, false)?;
        Ok(project)
    }

    /// Convert a user-selected folder to a portable path without resolving or expanding imports.
    pub fn relative_folder(&self, folder: &Path) -> Result<String, String> {
        let root = self.path.parent().ok_or("Project has no parent folder")?;
        let folder = folder.canonicalize().map_err(|error| error.to_string())?;
        if !folder.is_dir() { return Err("Select an existing directory".into()); }
        let base: Vec<_> = root.components().collect();
        let target: Vec<_> = folder.components().collect();
        let common = base.iter().zip(&target).take_while(|(a,b)| a == b).count();
        if common == 0 || !matches!(base.get(common - 1), Some(std::path::Component::RootDir | std::path::Component::Normal(_))) {
            return Err("Folder is on a different filesystem root; use a portable relative path".into());
        }
        let mut parts = vec![".."; base.len() - common];
        for part in &target[common..] {
            let std::path::Component::Normal(name) = part else { return Err("Invalid relative folder".into()); };
            let name = name.to_str().ok_or("Non-UTF-8 folder name")?;
            if name.contains(['*', '?', '[', ']']) { return Err("Folder name contains wildcard characters".into()); }
            parts.push(name);
        }
        let result = if parts.is_empty() { ".".to_owned() } else { parts.join("/") };
        if !portable_relative(&result) { return Err("Folder cannot be represented as a portable relative path".into()); }
        Ok(result)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        if path.file_name().and_then(|s| s.to_str()) != Some(FILE_NAME) {
            return Err("Select proj.yml".into());
        }
        let path = path.canonicalize().map_err(|error| error.to_string())?;
        if path.file_name().and_then(|s| s.to_str()) != Some(FILE_NAME) {
            return Err("Project descriptor points to another filename".into());
        }
        let source = document_io::read(&path)?;
        let settings = Settings::parse(&source)?;
        let project = Self { path, settings, source };
        project.entry()?;
        Ok(project)
    }

    pub fn entry(&self) -> Result<PathBuf, String> {
        let root = self.path.parent().ok_or("Project has no parent folder")?;
        let path = root.join(&self.settings.entry);
        let resolved = path.canonicalize().map_err(|error| format!("Project entry: {error}"))?;
        if !resolved.starts_with(root) || !resolved.is_file() || resolved != path {
            return Err("Project entry is not a regular file within the project".into());
        }
        Ok(resolved)
    }

    /// Persist changed settings only, refusing to overwrite an externally edited descriptor.
    pub fn save_settings(&mut self, settings: &Settings) -> Result<(), String> {
        if self.path.canonicalize().map_err(|error| error.to_string())? != self.path
            || document_io::read(&self.path)? != self.source {
            return Err("Project descriptor changed on disk; reopen it before saving".into());
        }
        if settings == &self.settings { return Ok(()); }
        let source = settings.to_yaml()?;
        let candidate = Self { path: self.path.clone(), settings: settings.clone(), source };
        candidate.entry()?;
        document_io::save(&self.path, &candidate.source, true)?;
        *self = candidate;
        Ok(())
    }
}

/// Search nearest descriptor inside the selected local Explorer root. A standalone file
/// without an Explorer root only checks its own directory. No project grants file access.
pub fn associated(script: &Path, explorer_root: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let Some(parent) = script.parent() else { return Ok(None); };
    let boundary = explorer_root.filter(|root| parent.starts_with(root)).unwrap_or(parent);
    for folder in parent.ancestors() {
        let path = folder.join(FILE_NAME);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_file() => return Ok(Some(path)),
            Ok(_) => return Err(format!("Project descriptor is not a regular file: {}", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => return Err(format!("Project descriptor: {error}")),
        }
        if folder == boundary { break; }
    }
    Ok(None)
}

fn portable_relative(path: &str) -> bool {
    !path.is_empty() && path.len() <= 4096 && path.trim() == path
        && !path.starts_with(['/', '~']) && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn yaml_schema_and_order() {
        let value = Settings::parse("schema: 1\nentry: model.py\nimport_paths:\n  - ../../../components/**/cbpf\n  - helpers\n").unwrap();
        assert_eq!(value.import_paths, ["../../../components/**/cbpf", "helpers"]);
        assert!(Settings::parse("schema: 1\nentry: model.py").unwrap().import_paths.is_empty());
        for text in [
            "schema: 2\nentry: model.py", "schema: 1\nentry: ../model.py",
            "schema: 1\nentry: /model.py", "schema: 1\nentry: model.yml",
            "schema: 1\nentry: model.py\nentry: other.py",
            "schema: 1\nentry: model.py\nunknown: true",
            "schema: 1\nentry: model.py\nimport_paths: /tmp",
            "schema: 1\nentry: model.py\nimport_paths: [/tmp]",
        ] { assert!(Settings::parse(text).is_err(), "{text}"); }
    }

    #[test]
    fn project_save_settings_and_detects_external_edit() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let path = root.join(FILE_NAME);
        fs::write(root.join("model.py"), "").unwrap();
        let original = "# keep until changed\nschema: 1\nentry: model.py\n";
        fs::write(&path, original).unwrap();
        let mut project = Project::load(&path).unwrap();
        let mut settings = project.settings.clone();
        project.save_settings(&settings).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        settings.import_paths = vec!["../helpers".into(), "lib/**".into()];
        project.save_settings(&settings).unwrap();
        assert_eq!(Project::load(&path).unwrap().settings, settings);
        assert_eq!(fs::read_to_string(&path).unwrap(), settings.to_yaml().unwrap());
        let mut invalid = settings.clone();
        invalid.entry = "missing.py".into();
        assert!(project.save_settings(&invalid).is_err());
        assert_eq!(Project::load(&path).unwrap().settings, settings);
        fs::write(&path, "# externally changed\n").unwrap();
        assert!(project.save_settings(&settings).is_err());
        settings.import_paths.clear();
        assert!(project.save_settings(&settings).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "# externally changed\n");
    }

    #[test]
    fn create_and_relative_folder_are_portable_and_no_clobber() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let model = root.join("assembly/cbpf");
        let helpers = root.join("components/a/cbpf");
        fs::create_dir_all(&model).unwrap();
        fs::create_dir_all(&helpers).unwrap();
        let entry = model.join("model.py");
        fs::write(&entry, "").unwrap();
        let project = Project::create(&entry).unwrap();
        assert_eq!(project.path, model.join(FILE_NAME));
        assert_eq!(project.entry().unwrap(), entry);
        assert!(Project::create(&entry).is_err());
        assert_eq!(project.relative_folder(&helpers).unwrap(), "../../components/a/cbpf");
        assert_eq!(project.relative_folder(&model).unwrap(), ".");
        let mut settings = project.settings.clone();
        settings.import_paths = vec!["../../components/**/cbpf".into(), ".".into()];
        assert_eq!(Settings::parse(&settings.to_yaml().unwrap()).unwrap(), settings);
        assert_eq!(fs::read_to_string(&project.path).unwrap(), project.source);
    }

    #[test]
    fn nearest_descriptor_is_scoped_and_independent() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for name in ["a", "b"] {
            fs::create_dir_all(root.join(name).join("nested")).unwrap();
            fs::write(root.join(name).join(FILE_NAME), "").unwrap();
        }
        let a = root.join("a/nested/model.py");
        let b = root.join("b/model.py");
        assert_eq!(associated(&a, Some(&root)).unwrap(), Some(root.join("a").join(FILE_NAME)));
        assert_eq!(associated(&b, Some(&root)).unwrap(), Some(root.join("b").join(FILE_NAME)));
        assert_eq!(associated(&a, None).unwrap(), None);
    }
}
