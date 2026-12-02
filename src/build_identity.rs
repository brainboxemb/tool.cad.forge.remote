//! Build-time identity: no runtime network lookup or mutable branch name.
use serde_json::{Value, json};

pub fn metadata() -> Value {
    option_env!("FORGE_REMOTE_BUILD_IDENTITY")
        .map(|raw| serde_json::from_str(raw).expect("valid build controller identity"))
        .unwrap_or_else(|| json!({
            "version": env!("CARGO_PKG_VERSION"),
            "development_version": concat!(env!("CARGO_PKG_VERSION"), "-dev"),
            "remote_commit": null,
            "built_at_utc": null,
            "platform": std::env::consts::OS,
            "architecture": std::env::consts::ARCH,
            "forge": null,
            "runtime": null,
            "solidcraft_target": null,
            "archive_id": "untracked-local-build",
            "github_run_id": null,
            "github_run_attempt": null
        }))
}

pub fn summary() -> String {
    let v = metadata();
    format!("Forge CAD Remote {} · {} · Forge DEV {} · SolidCraft target {}",
        field(&v, "development_version"), crate::REVISION,
        field(&v["forge"], "step"), field(&v, "solidcraft_target"))
}

pub fn about(ui: &mut eframe::egui::Ui) -> eframe::egui::Response {
    let v = metadata();
    ui.strong("Forge CAD Remote — development preview");
    for (name, value) in [
        ("Version", field(&v, "development_version")),
        ("Remote commit", field(&v, "remote_commit")),
        ("Build UTC", field(&v, "built_at_utc")),
        ("Forge DEV snapshot", field(&v["forge"], "step")),
        ("Forge package version", field(&v["forge"], "package_version")),
        ("Forge revision", field(&v["forge"], "revision")),
        ("Runtime version", field(&v["runtime"], "version")),
        ("Runtime revision", field(&v["runtime"], "revision")),
        ("SolidCraft target", field(&v, "solidcraft_target")),
        ("Platform", field(&v, "platform")),
        ("Architecture", field(&v, "architecture")),
        ("Archive ID", field(&v, "archive_id")),
    ] {
        ui.label(name);
        ui.add(eframe::egui::Label::new(value).selectable(true).wrap());
    }
    ui.label("Connected SolidCraft version: not reported by the current connection protocol.");
    let copy = ui.button("Copy build information");
    if copy.clicked() {
        ui.ctx().copy_text(serde_json::to_string_pretty(&v).expect("serializable identity"));
    }
    copy
}

fn field<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or("not recorded")
}
