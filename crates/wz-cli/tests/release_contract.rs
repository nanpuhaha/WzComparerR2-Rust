use std::fs;
use std::path::Path;

#[test]
fn test_workspace_version_is_1_0_0_ssot() {
    let cargo_toml = fs::read_to_string("../../Cargo.toml")
        .or_else(|_| fs::read_to_string("Cargo.toml"))
        .expect("Failed to read Cargo.toml");

    assert!(
        cargo_toml.contains("version = \"1.0.0\""),
        "Workspace Cargo.toml must declare version = \"1.0.0\""
    );
}

#[test]
fn test_packaging_manifests_match_v1_0_0() {
    let root = if Path::new("packaging").exists() {
        Path::new(".")
    } else {
        Path::new("../..")
    };

    let plist = fs::read_to_string(root.join("packaging/macos/Info.plist"))
        .expect("Failed to read Info.plist");
    assert!(plist.contains("<string>1.0.0</string>"));

    let wxs = fs::read_to_string(root.join("packaging/windows/wz-gui.wxs"))
        .expect("Failed to read wz-gui.wxs");
    assert!(wxs.contains("Version=\"1.0.0.0\""));

    let wasm_pkg = fs::read_to_string(root.join("crates/wz-wasm/package.json"))
        .expect("Failed to read package.json");
    assert!(wasm_pkg.contains("\"version\": \"1.0.0\""));
}

#[test]
fn test_packaging_scripts_exist() {
    let root = if Path::new("packaging").exists() {
        Path::new(".")
    } else {
        Path::new("../..")
    };

    assert!(root.join("packaging/macos/build-dmg.sh").exists());
    assert!(root.join("packaging/linux/build-appimage.sh").exists());
    assert!(root.join("packaging/linux/build-deb.sh").exists());
    assert!(root.join("packaging/windows/build-msi.ps1").exists());
}

#[test]
fn test_release_changelog_and_dossier_exist() {
    let root = if Path::new("CHANGELOG.md").exists() {
        Path::new(".")
    } else {
        Path::new("../..")
    };

    assert!(root.join("CHANGELOG.md").exists());
    assert!(root.join("docs/release/v1.0.0-release-dossier.md").exists());
}
