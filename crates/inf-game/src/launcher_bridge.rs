//! JSON bridges for the Android pre-game launcher: file validation, disc
//! image installation (game files and music), option load/save and settings
//! repair. The desktop launchers call the same libraries directly.

use std::path::Path;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::disc_image::DiscImage;
use crate::fix_rows::{
    fix_values, fixes_from, BUG_FIX_ROWS, FIXES, FIX_PELAGIA_REWORK, FIX_PROTOTYPE_WORLD,
};
use crate::frontend_assets::FrontendAssets;
use crate::frontend_settings::{diagnose, repair, reset, FrontendSettings, SettingsHealth};
use crate::frontend_video::FILTERING_VULKAN_MOST;
use crate::launcher_setup::{validate_installation, InstallationReport, MUSIC_TRACKS};
use crate::platform_pad::{ControllerHints, ControllerLayout};
use crate::presentation::{ClassicScaling, RendererChoice};

fn error_json(message: impl Into<String>) -> String {
    json!({ "ok": false, "error": message.into() }).to_string()
}

fn settings_json(health: &SettingsHealth) -> Value {
    match health {
        SettingsHealth::Fine => json!({ "kind": "fine" }),
        SettingsHealth::Repairable { problems } => {
            json!({ "kind": "repairable", "problems": problems })
        }
        SettingsHealth::Unreadable { error } => {
            json!({ "kind": "unreadable", "error": error })
        }
    }
}

/// The launcher's check result as the fields both bridges report.
fn report_json(report: &InstallationReport) -> Value {
    let issues: Vec<Value> = report
        .issues
        .iter()
        .map(|issue| {
            json!({
                "severity": match issue.severity {
                    crate::launcher_setup::IssueSeverity::Error => "error",
                    crate::launcher_setup::IssueSeverity::Warning => "warning",
                },
                "path": issue.path.display().to_string(),
                "message": issue.message,
            })
        })
        .collect();
    json!({
        "ready": report.is_ready(),
        "only_settings_broken": report.only_settings_broken(),
        "description": report.description(),
        "checked_overlays": report.checked_overlays,
        "retail_executable": report.retail_executable,
        "checksums_verified": report.checksums_verified,
        "title_video": report.title_video,
        "music_tracks": report.music_tracks,
        "music_total": MUSIC_TRACKS.count(),
        "settings": settings_json(&report.settings),
        "issues": issues,
    })
}

/// Checks `data_root` with the launcher's own file check, reporting JSON.
pub fn check_files(data_root: &Path, settings_path: &Path) -> String {
    let report = validate_installation(data_root, settings_path);
    json!({ "ok": true, "report": report_json(&report) }).to_string()
}

/// Installs `image`'s game files and music to `destination`, reporting JSON.
/// The copy loop calls `progress` with phase changes and occasional file
/// progress, so a phone UI need not receive thousands of overlay updates.
pub fn install_image(
    image: &Path,
    destination: &Path,
    settings_path: &Path,
    progress: &mut dyn FnMut(&str),
) -> String {
    let disc = match DiscImage::open(image) {
        Ok(disc) => disc,
        Err(error) => return error_json(error),
    };
    let mut copied = 0u32;
    let mut forwarded = |line: &str| {
        if line.starts_with("Copying ") {
            copied += 1;
            if copied != 1 && copied % 100 != 0 {
                return;
            }
        }
        progress(line);
    };
    let installed = match disc.install(destination, settings_path, |line| forwarded(line)) {
        Ok(installed) => installed,
        Err(error) => return error_json(error),
    };
    let music = match &installed.music {
        Ok(music) => json!({ "ok": true, "summary": music.summary() }),
        Err(error) => json!({ "ok": false, "error": error }),
    };
    json!({
        "ok": true,
        "summary": installed.summary(),
        "report": report_json(&installed.report),
        "music": music,
        "files_written": installed.files_written,
        "files_total": installed.files_total,
        "backup": installed.backup.as_ref().map(|path| path.display().to_string()),
    })
    .to_string()
}

/// Loads the options the Android pre-game screen edits, reporting JSON.
pub fn load_options(data_root: &Path, settings_path: &Path) -> String {
    let assets = match FrontendAssets::open(data_root) {
        Ok(assets) => assets,
        Err(error) => return error_json(error.to_string()),
    };
    let settings = match FrontendSettings::load_or_defaults(settings_path, &assets) {
        Ok(settings) => settings,
        Err(error) => return error_json(error.to_string()),
    };
    let fixes = fix_values(settings.fixes());
    json!({
        "ok": true,
        "renderer": settings.renderer(),
        "scaling": settings.scaling(),
        "camera_style": settings.words()[crate::camera_clearance::CAMERA_STYLE_CELL],
        "filtering": settings.words()[crate::frontend_video::FILTERING_CELL],
        "effects_volume": settings.words()[0],
        "music_volume": settings.words()[1],
        "controller_layout": settings.controller_layout(),
        "controller_hints": settings.controller_hints(),
        "controls_hint": settings.controls_hint(),
        "fixes": fixes,
        "fix_labels": crate::fix_rows::FIX_LABELS.to_vec(),
        "bug_fix_rows": BUG_FIX_ROWS,
        "fix_prototype_world": FIX_PROTOTYPE_WORLD,
        "fix_pelagia_rework": FIX_PELAGIA_REWORK,
    })
    .to_string()
}

#[derive(Deserialize)]
struct AndroidOptions {
    #[serde(default)]
    renderer: Option<RendererChoice>,
    scaling: ClassicScaling,
    camera_style: u32,
    filtering: u32,
    effects_volume: u32,
    music_volume: u32,
    controller_layout: ControllerLayout,
    controller_hints: ControllerHints,
    controls_hint: bool,
    fixes: Vec<bool>,
}

/// Applies the Android pre-game screen's options to the settings sidecar.
pub fn save_options(data_root: &Path, settings_path: &Path, options_json: &str) -> String {
    let options: AndroidOptions = match serde_json::from_str(options_json) {
        Ok(options) => options,
        Err(error) => return error_json(format!("Invalid options: {error}")),
    };
    if options.fixes.len() != FIXES {
        return error_json(format!(
            "Expected {FIXES} fix choices, got {}",
            options.fixes.len()
        ));
    }
    if options.camera_style >= 3 {
        return error_json(format!("Unknown camera style {}", options.camera_style));
    }
    // Android offers retail's two Filtering values; a Vulkan-level value a
    // settings file already carries stays saved unchanged (and draws as
    // Bilinear), so accept the schema's whole range.
    if options.filtering > FILTERING_VULKAN_MOST {
        return error_json(format!("Unknown filtering level {}", options.filtering));
    }
    if options.effects_volume > 15 || options.music_volume > 15 {
        return error_json("Volumes must be between 0 and 15");
    }
    let assets = match FrontendAssets::open(data_root) {
        Ok(assets) => assets,
        Err(error) => return error_json(error.to_string()),
    };
    let mut settings = match FrontendSettings::load_or_defaults(settings_path, &assets) {
        Ok(settings) => settings,
        Err(error) => return error_json(error.to_string()),
    };
    if let Some(renderer) = options.renderer {
        settings.set_renderer(renderer);
    }
    settings.set_scaling(options.scaling);
    settings.words_mut()[crate::camera_clearance::CAMERA_STYLE_CELL] = options.camera_style;
    settings.words_mut()[crate::frontend_video::FILTERING_CELL] = options.filtering;
    settings.words_mut()[0] = options.effects_volume;
    settings.words_mut()[1] = options.music_volume;
    settings.set_controller_layout(options.controller_layout);
    settings.set_controller_hints(options.controller_hints);
    settings.set_controls_hint(options.controls_hint);
    let values: [bool; FIXES] = match options.fixes.try_into() {
        Ok(values) => values,
        Err(_) => return error_json("Bad fix list"),
    };
    settings.set_fixes(fixes_from(values));
    match settings.persist() {
        Ok(()) => json!({ "ok": true }).to_string(),
        Err(error) => error_json(error.to_string()),
    }
}

/// Repairs or resets a settings file the game cannot read, reporting JSON.
pub fn fix_settings(data_root: &Path, settings_path: &Path) -> String {
    let assets = match FrontendAssets::open(data_root) {
        Ok(assets) => assets,
        Err(error) => return error_json(error.to_string()),
    };
    match diagnose(settings_path, &assets) {
        SettingsHealth::Fine => json!({ "ok": true, "action": "none" }).to_string(),
        SettingsHealth::Repairable { .. } => match repair(settings_path, &assets) {
            Ok(problems) => {
                json!({ "ok": true, "action": "repair", "problems": problems }).to_string()
            }
            Err(error) => error_json(error),
        },
        SettingsHealth::Unreadable { .. } => match reset(settings_path) {
            Ok(()) => json!({ "ok": true, "action": "reset" }).to_string(),
            Err(error) => error_json(error),
        },
    }
}

#[cfg(test)]
#[path = "launcher_bridge_tests.rs"]
mod tests;
