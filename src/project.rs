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

/// Immutable owner input for the shared Runtime preprocessor. No dependency
/// discovery, file grants, or CAD execution takes place here.
#[derive(Debug)]
pub struct ProjectInputs {
    pub root: PathBuf,
    pub descriptor: Project,
    pub entry: PathBuf,
    pub entry_source: String,
    pub buffers: std::collections::BTreeMap<PathBuf,String>,
    restricted: std::collections::BTreeSet<PathBuf>,
    pub workspace_revision: u64,
    entry_runnable: bool,
}

impl ProjectInputs {
    pub fn capture(workspace:&crate::workspace::Workspace,explorer_root:Option<&Path>)->Result<Option<Self>,String>{
        let Some(active)=workspace.path() else{return Ok(None);};
        let Some(path)=associated(active,explorer_root)? else{return Ok(None);};
        let descriptor=Project::load(&path)?;
        let entry=descriptor.entry()?;
        if active!=entry{return Err("Select the project entry script before Run or project validation".into());}
        let base=descriptor.path.parent().ok_or("Project has no directory")?;
        let root=explorer_root.filter(|root|base.starts_with(root)).unwrap_or(base);
        let canonical=root.canonicalize().map_err(|error|error.to_string())?;
        if canonical!=root||!canonical.is_dir()||!entry.starts_with(&canonical){
            return Err("Invalid local project workspace boundary".into());
        }
        let (buffers,restricted)=workspace.project_buffers(&canonical);
        Ok(Some(Self{root:canonical,descriptor,entry,entry_source:workspace.source().to_owned(),
            buffers,restricted,workspace_revision:workspace.revision(),entry_runnable:workspace.can_build()}))
    }

    /// On the local worker only. Both Run and validation share exactly this preparation.
    #[cfg(any(all(target_os="linux",feature="wasm-execution"),all(any(target_os="linux",windows),feature="incoming-mcp")))]
    pub(crate) fn prepare(&self)->Result<forge_wasm_host::project_preprocessor::PreparedProject,String>{
        use forge_wasm_host::project_preprocessor::{prepare,ProjectInput};
        let base=self.descriptor.path.parent().ok_or("Project has no directory")?;
        prepare(ProjectInput{workspace_root:&self.root,project_dir:base,
            entry:Path::new(&self.descriptor.settings.entry),entry_source:&self.entry_source,
            import_paths:&self.descriptor.settings.import_paths,buffers:&self.buffers})
    }

    #[cfg(all(target_os="linux",feature="wasm-execution"))]
    pub(crate) fn prepare_for_run(&self)->Result<forge_wasm_host::project_preprocessor::PreparedProject,String>{
        let prepared=self.prepare()?;
        self.check_run_permissions(prepared.files.values())?;
        Ok(prepared)
    }

    /// The preprocessor returns the exact resolved local file map. Deny
    /// Assistant-origin dependencies as well as a non-runnable entry. Merely
    /// opening a project or validating source never changes existing admission.
    pub fn check_run_permissions<'a>(&self,files:impl IntoIterator<Item=&'a PathBuf>)->Result<(),String>{
        if !self.entry_runnable{return Err("Project entry is not authorized for local Run".into());}
        for path in files{
            if !path.starts_with(&self.root)||self.restricted.contains(path){
                return Err("Project contains a dependency not authorized for local Run".into());
            }
        }
        Ok(())
    }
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
    #[test]
    fn project_input_uses_current_entry_and_helper_buffers(){
        use crate::workspace::Workspace;
        let temp=tempfile::tempdir().unwrap();
        let root=temp.path().canonicalize().unwrap();
        let project=root.join("models/project/cbpf");
        let helpers=root.join("models/helper/cbpf");
        fs::create_dir_all(&project).unwrap();fs::create_dir_all(&helpers).unwrap();
        let entry=project.join("model.py");let helper=helpers.join("Helper.py");
        fs::write(&entry,"from Helper import make\nmodel = make()\n").unwrap();
        fs::write(&helper,"def make(): return 1\n").unwrap();
        fs::write(project.join(FILE_NAME),"schema: 1\nentry: model.py\nimport_paths: [../../**/cbpf]\n").unwrap();
        let other=tempfile::tempdir().unwrap();let outside=other.path().join("outside.py");
        fs::write(&outside,"pass").unwrap();
        let mut w=Workspace::default();
        w.open(entry.clone()).unwrap();let id=w.active_id();
        w.open(helper.clone()).unwrap();
        w.set_source("def make(): return 2\n",w.revision(),true).unwrap();
        assert!(ProjectInputs::capture(&w,Some(&root)).unwrap().is_none());
        w.open(outside).unwrap();w.select(id).unwrap();
        let input=ProjectInputs::capture(&w,Some(&root)).unwrap().unwrap();
        assert_eq!(input.root,root);
        assert_eq!(input.entry,entry);
        assert_eq!(input.entry_source,w.source());
        assert_eq!(input.buffers.len(),2);
        assert_eq!(input.buffers[&helper],"def make(): return 2\n");
        assert_eq!(input.workspace_revision,w.revision());
        input.check_run_permissions([&entry,&helper]).unwrap();
        w.open(helper.clone()).unwrap();
        w.set_source("def make(): return 3\n",w.revision(),true).unwrap();
        assert_eq!(input.buffers[&helper],"def make(): return 2\n");
        w.select(id).unwrap();
        let narrow=ProjectInputs::capture(&w,None).unwrap().unwrap();
        assert_eq!(narrow.root,project);
        assert!(!narrow.buffers.contains_key(&helper));
        assert!(narrow.check_run_permissions([&helper]).is_err());
    }

    #[test]
    fn project_input_keeps_saved_assistant_paths_restricted(){
        use crate::{workspace::Workspace,forge_model::Origin};
        let temp=tempfile::tempdir().unwrap();let root=temp.path().canonicalize().unwrap();
        let entry=root.join("model.py");let helper=root.join("Generated.py");
        fs::write(&entry,"import Generated\n").unwrap();
        fs::write(root.join(FILE_NAME),"schema: 1\nentry: model.py\nimport_paths: [.]\n").unwrap();
        let mut w=Workspace::default();w.open(entry.clone()).unwrap();let id=w.active_id();
        let generated=w.create_model("Helper","pass",Origin::Assistant).unwrap();
        w.select(generated.0).unwrap();w.save_as(helper.clone(),false).unwrap();
        assert!(ProjectInputs::capture(&w,Some(&root)).is_err());
        w.close(generated.0).unwrap();w.select(id).unwrap();
        let input=ProjectInputs::capture(&w,Some(&root)).unwrap().unwrap();
        assert!(!input.buffers.contains_key(&helper));
        assert!(input.check_run_permissions([&entry,&helper]).is_err());
        input.check_run_permissions([&entry]).unwrap();
    }

}
