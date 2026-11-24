use wz_map::{is_same_bgm, MapBgmTrack};

#[test]
fn test_is_same_bgm_normalization() {
    // Normalization across .img suffix and casing
    assert!(is_same_bgm("Bgm00/SleepyWood", "Bgm00.img/SleepyWood"));
    assert!(is_same_bgm("bgm00.img/sleepywood", "Bgm00/SleepyWood"));
    assert!(is_same_bgm("Bgm02/FloralLife", "Bgm02.img/FloralLife"));

    // Distinct tracks must not match
    assert!(!is_same_bgm("Bgm00/SleepyWood", "Bgm02/FloralLife"));
    assert!(!is_same_bgm("Bgm00/SleepyWood", "Bgm00/RestNPeace"));
}

#[test]
fn test_map_bgm_track_metadata() {
    let track = MapBgmTrack {
        path: "Bgm00.img/SleepyWood".to_string(),
        img_name: "Bgm00".to_string(),
        track_name: "SleepyWood".to_string(),
        bytes: vec![0u8; 1024],
        extension: "mp3",
    };

    assert_eq!(track.img_name, "Bgm00");
    assert_eq!(track.track_name, "SleepyWood");
    assert_eq!(track.extension, "mp3");
    assert_eq!(track.bytes.len(), 1024);
}
