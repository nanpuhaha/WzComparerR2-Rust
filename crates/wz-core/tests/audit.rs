use std::path::PathBuf;
use wz_core::audit::{AuditEngine, AuditOptions};

#[test]
fn test_audit_engine_on_sample_fixture() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let sample_path = manifest_dir.join("../../samples/Sample.wz");
    assert!(sample_path.exists(), "Sample.wz should exist");

    let engine = AuditEngine::new();
    let options = AuditOptions {
        verify_canvas: true,
        verify_sound: true,
        verify_links: true,
        stop_on_first_error: false,
    };

    let report = engine
        .run(&sample_path, &options)
        .expect("audit run succeeds");

    assert_eq!(report.archives_scanned, 1);
    assert_eq!(report.archives_failed, 0);
    assert!(report.images_scanned > 0);
    assert!(report.total_nodes > 0);
    assert!(
        report.is_clean(),
        "Sample.wz audit should be completely clean"
    );

    let md = report.to_markdown();
    assert!(md.contains("# WZ Real Data Compatibility Audit Report"));
    assert!(md.contains("PASS (Clean)"));

    let json = report.to_json().expect("json export");
    assert!(json.contains("\"archives_scanned\": 1"));
    assert!(json.contains("\"archives_failed\": 0"));
}
