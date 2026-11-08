//! C# `ConfigurationManager` 실측 fixture 와의 round-trip 파리티 테스트.
//!
//! fixture 는 `tools/csharp-worldmap` 의 `config defaults|write` 로 만들고,
//! `<configSections>` 타입 이름만 실제 원본 어셈블리 이름으로 정규화했다.
//! `*.expected.json` 은 같은 도구의 `config read` 출력이다.

use std::path::{Path, PathBuf};

use wz_config::{ConfigDocument, LoadOptions, Value};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn read_fixture_xml(name: &str) -> String {
    std::fs::read_to_string(fixture(name)).expect("fixture 읽기")
}

fn expected_json(name: &str) -> serde_json::Value {
    let text = std::fs::read_to_string(fixture(name)).expect("expected json 읽기");
    serde_json::from_str(&text).expect("expected json 파싱")
}

#[test]
fn csharp_default_fixture_matches_expected_json() {
    let doc = ConfigDocument::parse_str(
        &read_fixture_xml("setting.default.config"),
        LoadOptions::default(),
    )
    .expect("기본값 fixture 파싱");
    assert_eq!(
        doc.to_json(),
        expected_json("setting.default.expected.json")
    );
}

#[test]
fn csharp_sample_fixture_matches_expected_json() {
    let doc = ConfigDocument::parse_str(
        &read_fixture_xml("setting.sample.config"),
        LoadOptions::default(),
    )
    .expect("샘플 fixture 파싱");
    assert_eq!(doc.to_json(), expected_json("setting.sample.expected.json"));
}

#[test]
fn defaults_roundtrip_through_xml() {
    let doc = ConfigDocument::defaults();
    let xml = doc.to_xml();
    let reparsed =
        ConfigDocument::parse_str(&xml, LoadOptions::default()).expect("기본값 XML 재파싱");
    assert_eq!(doc.to_json(), reparsed.to_json());
    // 두 번째 저장도 결정적이어야 한다.
    assert_eq!(xml, reparsed.to_xml());
}

#[test]
fn sample_roundtrip_preserves_values_and_hashes() {
    let doc = ConfigDocument::parse_str(
        &read_fixture_xml("setting.sample.config"),
        LoadOptions::default(),
    )
    .expect("샘플 파싱");
    let xml = doc.to_xml();
    let reparsed = ConfigDocument::parse_str(&xml, LoadOptions::default()).expect("재파싱");
    assert_eq!(doc.to_json(), reparsed.to_json());

    // hash 는 저장/재파싱에서 보존된다.
    let docs = match reparsed
        .get("WcR2.recentDocuments")
        .expect("recentDocuments 조회")
    {
        wz_config::Lookup::RecentDocuments(docs) => docs,
        other => panic!("예상과 다른 조회 결과: {other:?}"),
    };
    assert_eq!(docs[0].hash, "11111111-2222-3333-4444-555555555555");
    assert_eq!(docs[0].value, "a<b&c>.wz");
    assert_eq!(docs[1].value, "둘째 파일.wz");
}

#[test]
fn special_characters_survive_roundtrip() {
    let mut doc = ConfigDocument::defaults();
    let tricky = "a<b>&\"'한글\ttab\nnew line\\back";
    doc.set("WcR2.comparerOutputFolder", tricky).unwrap();
    let xml = doc.to_xml();
    assert!(xml.contains("&#xA;"), "줄바꿈은 엔티티로 나가야 한다");
    let reparsed = ConfigDocument::parse_str(&xml, LoadOptions::default()).unwrap();
    assert_eq!(
        reparsed.get("WcR2.comparerOutputFolder").unwrap().display(),
        tricky
    );
}

#[test]
fn missing_sections_fall_back_to_defaults() {
    // 기본값 fixture 에는 WcR2.CharaSim/UIState/LuaConsole 요소가 없다
    // (C# 은 변경되지 않은 섹션을 저장하지 않는다). 그래도 값은 기본값이다.
    let doc = ConfigDocument::parse_str(
        &read_fixture_xml("setting.default.config"),
        LoadOptions::default(),
    )
    .unwrap();
    assert_eq!(
        doc.get("WcR2.CharaSim.skill.showID").unwrap().display(),
        "true"
    );
    assert_eq!(doc.get("WcR2.UIState.windowWidth").unwrap().display(), "0");
    assert_eq!(
        doc.get("WcR2.LuaConsole.recentDocuments")
            .unwrap()
            .display(),
        "[]"
    );
}

#[test]
fn empty_collections_are_empty() {
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<configuration>
  <WcR2>
    <recentDocuments><clear /></recentDocuments>
    <patcherSettings><clear /></patcherSettings>
  </WcR2>
</configuration>"#;
    let doc = ConfigDocument::parse_str(xml, LoadOptions::default()).unwrap();
    assert_eq!(doc.get("WcR2.recentDocuments").unwrap().display(), "[]");
    assert_eq!(doc.get("WcR2.patcherSettings").unwrap().display(), "[]");
}

#[test]
fn utf8_bom_and_declaration_are_accepted() {
    // .NET 은 UTF-8 BOM 을 쓸 수 있다. quick-xml 이 BOM 을 건너뛰는지 고정한다.
    let xml = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration><WcR2><sortWzOnOpened value=\"false\" /></WcR2></configuration>";
    let doc = ConfigDocument::parse_str(xml, LoadOptions::default()).unwrap();
    assert_eq!(doc.get("WcR2.sortWzOnOpened").unwrap().display(), "false");
}

#[test]
fn unknown_element_is_error_but_lenient_ignores_it() {
    let xml = r#"<configuration><WcR2><bogus value="1" /></WcR2></configuration>"#;
    assert!(ConfigDocument::parse_str(xml, LoadOptions::default()).is_err());
    assert!(ConfigDocument::parse_str(xml, LoadOptions { lenient: true }).is_ok());
}

#[test]
fn obsolete_wz_version_verify_mode_is_skipped() {
    // 원본 WcR2Config.OnDeserializeUnrecognizedElement 는 대소문자 무시로 skip 한다.
    let xml = r#"<configuration><WcR2><wzVersionVerifyMode value="1" /><sortWzOnOpened value="false" /></WcR2></configuration>"#;
    let doc = ConfigDocument::parse_str(xml, LoadOptions::default()).unwrap();
    assert_eq!(doc.get("WcR2.sortWzOnOpened").unwrap().display(), "false");
}

#[test]
fn duplicate_item_element_is_rejected() {
    let xml = r#"<configuration><WcR2><sortWzOnOpened value="true" /><sortWzOnOpened value="false" /></WcR2></configuration>"#;
    assert!(ConfigDocument::parse_str(xml, LoadOptions::default()).is_err());
}

#[test]
fn missing_value_attribute_is_rejected() {
    let xml = r#"<configuration><WcR2><sortWzOnOpened /></WcR2></configuration>"#;
    assert!(ConfigDocument::parse_str(xml, LoadOptions::default()).is_err());
}

#[test]
fn invalid_scalars_are_rejected() {
    for xml in [
        r#"<configuration><WcR2><mainStyle value="office2013" /></WcR2></configuration>"#,
        r#"<configuration><WcR2><mainStyle value="2" /></WcR2></configuration>"#,
        r#"<configuration><WcR2><sortWzOnOpened value="1" /></WcR2></configuration>"#,
        r#"<configuration><WcR2><wzEncoding value="" /></WcR2></configuration>"#,
        r#"<configuration><WcR2><mainStyleColor value="nope" /></WcR2></configuration>"#,
    ] {
        assert!(
            ConfigDocument::parse_str(xml, LoadOptions::default()).is_err(),
            "허용되면 안 되는 XML: {xml}"
        );
    }
}

#[test]
fn color_named_vs_argb_serialization() {
    let doc = ConfigDocument::parse_str(
        &read_fixture_xml("setting.sample.config"),
        LoadOptions::default(),
    )
    .unwrap();
    let xml = doc.to_xml();

    // Color.FromArgb 는 CSV, Color.White/Cyan 은 이름.
    assert!(xml.contains(r#"<backgroundColor value="255, 255, 255" />"#));
    assert!(xml.contains(r#"<overlayRectColor value="Cyan" />"#));
    assert!(xml.contains(r#"<mainStyleColor value="1, 2, 3" />"#));
    assert!(xml.contains(r#"normalTextColor="LightGoldenrodYellow""#));
    assert!(xml.contains(r#"hyperlinkColor="128, 255, 0, 0""#));
    // CustomCSS 기본값은 이름 없는 ARGB 다.
    let defaults = ConfigDocument::defaults().to_xml();
    assert!(defaults.contains(r#"backgroundColor="255, 255, 255""#));
    assert!(defaults.contains(r#"hyperlinkColor="0, 0, 255""#));
}

#[test]
fn nullable_int_is_omitted_when_null() {
    let xml = r#"<configuration>
  <WcR2>
    <patcherSettings>
      <clear />
      <add serverName="srv1" urlFormat="http://x/{0}" maxVersion="2" versions="1,2" />
      <add serverName="srv2" version0="7" maxVersion="1" />
    </patcherSettings>
  </WcR2>
</configuration>"#;
    let doc = ConfigDocument::parse_str(xml, LoadOptions::default()).unwrap();
    let out = doc.to_xml();
    // 첫 항목은 version0/version1 이 null 이므로 속성이 없다.
    assert!(!out.contains("version0=\"null\""));
    assert!(out.contains(r#"serverName="srv2" version0="7""#));
    // 재파싱해도 null 이 유지된다.
    let reparsed = ConfigDocument::parse_str(&out, LoadOptions::default()).unwrap();
    let json = reparsed.to_json();
    assert!(json["WcR2"]["patcherSettings"][0]["version0"].is_null());
    assert_eq!(json["WcR2"]["patcherSettings"][1]["version0"], 7);
    assert!(json["WcR2"]["patcherSettings"][1]["versions"].is_null());
}

#[test]
fn get_set_and_clamp() {
    let mut doc = ConfigDocument::defaults();
    assert_eq!(doc.get("WcR2.sortWzOnOpened").unwrap().display(), "true");
    doc.set("WcR2.sortWzOnOpened", "false").unwrap();
    assert_eq!(doc.get("WcR2.sortWzOnOpened").unwrap().display(), "false");

    doc.set("WcR2.CharaSim.skill.showID", "false").unwrap();
    assert_eq!(
        doc.get("WcR2.CharaSim.skill.showID").unwrap().display(),
        "false"
    );

    // 원본 getter/setter 의 0..=2 clamp.
    doc.set("WcR2.CharaSim.quest.defaultState", "9").unwrap();
    assert_eq!(
        doc.get("WcR2.CharaSim.quest.defaultState")
            .unwrap()
            .display(),
        "2"
    );

    // 맵렌더 속성 이름에 '.' 이 있어도 가장 긴 일치를 고른다.
    doc.set("WcR2.MapRender.topBar.Visible", "true").unwrap();
    assert_eq!(
        doc.get("WcR2.MapRender.topBar.Visible").unwrap().display(),
        "true"
    );
    assert_eq!(doc.get("WcR2.MapRender.volume").unwrap().display(), "1");

    doc.set("WcR2.ImageHandler.overlayRectColor", "DimGray")
        .unwrap();
    assert_eq!(
        doc.get("WcR2.ImageHandler.overlayRectColor")
            .unwrap()
            .display(),
        "DimGray"
    );

    assert!(doc.set("WcR2.nope", "1").is_err());
    assert!(doc.get("Nope.x").is_err());
    assert!(doc.set("WcR2.recentDocuments", "x").is_err());
}

#[test]
fn unknown_sections_and_declarations_are_preserved() {
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<configuration>
  <configSections>
    <section name="WcR2" type="WzComparerR2.Config.WcR2Config, WzComparerR2, Version=2.2.0.0, Culture=neutral, PublicKeyToken=null" />
    <section name="Future" type="Future.Section, Future" />
  </configSections>
  <WcR2><sortWzOnOpened value="false" /></WcR2>
  <Future answer="42"><child x="1" /></Future>
</configuration>"#;
    let doc = ConfigDocument::parse_str(xml, LoadOptions::default()).unwrap();
    let out = doc.to_xml();
    assert!(out.contains(r#"<section name="WcR2" type="WzComparerR2.Config.WcR2Config, WzComparerR2, Version=2.2.0.0, Culture=neutral, PublicKeyToken=null" />"#));
    assert!(out.contains("<Future answer=\"42\">"));
    assert!(out.contains(r#"<child x="1" />"#));
    // 누락된 스키마 섹션 선언은 보강된다.
    assert!(out.contains(r#"name="WcR2.CharaSim""#));
    // 값도 살아 있다.
    let reparsed = ConfigDocument::parse_str(&out, LoadOptions::default()).unwrap();
    assert_eq!(
        reparsed.get("WcR2.sortWzOnOpened").unwrap().display(),
        "false"
    );
}

#[test]
fn push_recent_document_generates_hash_and_value() {
    let mut doc = ConfigDocument::defaults();
    doc.push_recent_document("WcR2", "new.wz");
    doc.push_recent_document("WcR2.LuaConsole", "a.lua");
    let xml = doc.to_xml();
    let reparsed = ConfigDocument::parse_str(&xml, LoadOptions::default()).unwrap();
    let json = reparsed.to_json();
    assert_eq!(json["WcR2"]["recentDocuments"][0]["value"], "new.wz");
    assert_eq!(
        json["WcR2.LuaConsole"]["recentDocuments"][0]["value"],
        "a.lua"
    );
    let hash = json["WcR2"]["recentDocuments"][0]["hash"].as_str().unwrap();
    assert_eq!(hash.len(), 36);
    assert_eq!(&hash[14..15], "4");
}

#[test]
fn value_type_display_roundtrips() {
    let mut doc = ConfigDocument::defaults();
    for (path, raw) in [
        ("WcR2.MapRender.volume", "0.25"),
        ("WcR2.CharaSim.damageSkin.damageSkinNumber", "1234567890000"),
        ("WcR2.nexonOpenAPIKey", "key-한글-<>&"),
        ("WcR2.ImageHandler.mosaicInfo.color0", ""),
        ("WcR2.ImageHandler.mosaicInfo.blockSize", "16"),
        ("WcR2.CharaSim.quest.defaultState", "0"),
    ] {
        doc.set(path, raw).unwrap();
        assert_eq!(doc.get(path).unwrap().display(), raw, "{path}");
    }
    assert_eq!(Value::Color(None).display(), "",);
}
