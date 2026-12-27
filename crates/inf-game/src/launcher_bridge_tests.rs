//! Tests for the Android launcher's JSON bridges.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{json, Value};

use crate::{fix_rows::FIXES, launcher_bridge};

static NEXT: AtomicU32 = AtomicU32::new(0);

fn retail_root() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail")
}

fn temp_path(name: &str) -> PathBuf {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "openinfestation-launcher-bridge-{}-{id}-{name}",
        std::process::id()
    ))
}

fn parse(text: String) -> Value {
    serde_json::from_str(&text).expect("bridge returned valid JSON")
}

#[test]
fn check_files_reports_missing_files_as_not_ready() {
    let root = temp_path("empty-root");
    let settings = temp_path("settings.json");
    fs::create_dir_all(&root).unwrap();
    let result = parse(launcher_bridge::check_files(&root, &settings));
    assert_eq!(result["ok"], true);
    let report = &result["report"];
    assert_eq!(report["ready"], false);
    assert_eq!(report["only_settings_broken"], false);
    assert!(report["description"]
        .as_str()
        .unwrap()
        .contains("missing or damaged"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn options_round_trip_through_settings_sidecar() {
    let root = retail_root();
    if !root.join("Infest.exe").is_file() {
        eprintln!("skipped: no retail installation at {}", root.display());
        return;
    }
    let settings = temp_path("options.json");
    let _ = fs::remove_file(&settings);

    let defaults = parse(launcher_bridge::load_options(&root, &settings));
    assert_eq!(defaults["ok"], true);
    let labels = defaults["fix_labels"].as_array().unwrap();
    assert_eq!(labels.len(), FIXES);
    assert_eq!(defaults["bug_fix_rows"], 15);
    // A fresh install filters at Anisotropic 8x (Vulkan's fresh default),
    // which Android keeps saved even though it only offers Point/Bilinear.
    assert_eq!(defaults["filtering"], 5);

    let mut fixes = vec![true; FIXES];
    fixes[0] = false;
    fixes[15] = true;
    fixes[20] = false;
    let wanted = json!({
        "renderer": "software",
        "scaling": "four-three",
        "camera_style": 2,
        "filtering": defaults["filtering"],
        "effects_volume": 3,
        "music_volume": 7,
        "controller_layout": "remastered",
        "controller_hints": "follow-last-input",
        "controls_hint": false,
        "fixes": fixes,
    });
    let saved = parse(launcher_bridge::save_options(
        &root,
        &settings,
        &wanted.to_string(),
    ));
    assert_eq!(saved["ok"], true);

    let loaded = parse(launcher_bridge::load_options(&root, &settings));
    assert_eq!(loaded["renderer"], "software");
    assert_eq!(loaded["scaling"], "four-three");
    assert_eq!(loaded["camera_style"], 2);
    assert_eq!(loaded["filtering"], 5);
    assert_eq!(loaded["effects_volume"], 3);
    assert_eq!(loaded["music_volume"], 7);
    assert_eq!(loaded["controller_layout"], "remastered");
    assert_eq!(loaded["controller_hints"], "follow-last-input");
    assert_eq!(loaded["controls_hint"], false);
    assert_eq!(loaded["fixes"], wanted["fixes"]);

    let mut bad = wanted.clone();
    bad["fixes"] = json!([true, false]);
    let error = parse(launcher_bridge::save_options(
        &root,
        &settings,
        &bad.to_string(),
    ));
    assert_eq!(error["ok"], false);
    assert!(error["error"].as_str().unwrap().contains("fix choices"));
    let still = parse(launcher_bridge::load_options(&root, &settings));
    assert_eq!(still["fixes"], wanted["fixes"]);

    let mut bad_filter = wanted;
    bad_filter["filtering"] = json!(7);
    let error = parse(launcher_bridge::save_options(
        &root,
        &settings,
        &bad_filter.to_string(),
    ));
    assert_eq!(error["ok"], false);

    let _ = fs::remove_file(&settings);
}

#[test]
fn corrupt_settings_reset_keeps_a_broken_copy() {
    let root = retail_root();
    if !root.join("Infest.exe").is_file() {
        eprintln!("skipped: no retail installation at {}", root.display());
        return;
    }
    let settings = temp_path("broken.json");
    let broken = settings.with_extension("json.broken");
    let _ = fs::remove_file(&broken);
    fs::write(&settings, b"not json").unwrap();
    let result = parse(launcher_bridge::fix_settings(&root, &settings));
    assert_eq!(result["ok"], true);
    assert_eq!(result["action"], "reset");
    assert!(!settings.exists());
    assert!(broken.exists());
    let _ = fs::remove_file(&broken);
}
