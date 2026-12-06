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

pub fn about(ui: &mut eframe::egui::Ui, host: Option<&forge_cad_remote::mcp::HostBuild>) {
    let v = metadata();
    ui.strong("Forge CAD Remote — development preview");
    ui.hyperlink_to("Source code and build instructions", "https://github.com/brainboxemb/tool.cad.forge.remote");
    ui.label("Open-source components");
    ui.hyperlink_to("Forge Runtime — MIT", "https://github.com/brainboxemb/lib.rs.cad.forge.runtime");
    ui.hyperlink_to("RustPython — MIT", "https://github.com/RustPython/RustPython");
    ui.hyperlink_to("Malachite — LGPL-3.0-only", "https://github.com/mhogrefe/malachite");
    ui.label("Third-party licenses and notices: LICENSES/ and NOTICE.md in the portable package.");
    ui.separator();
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
    ui.label("Connected SolidCraft (observed app)");
    match host {
        Some(host) => {
            ui.label(&host.version);
            ui.label(host.commit.as_deref().unwrap_or("Commit not reported"));
        }
        None => { ui.label("Not connected or version unavailable"); }
    }

}

pub fn copy_information(ctx: &eframe::egui::Context) {
    ctx.copy_text(serde_json::to_string_pretty(&metadata()).expect("serializable identity"));
}

fn field<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or("not recorded")
}
