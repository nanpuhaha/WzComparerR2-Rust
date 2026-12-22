// wz-gui — 아바타 창의 넥슨 OpenAPI 불러오기(원본 AvatarForm `btnAPI_Click`, #112).
//
// 네트워크는 워커 스레드에서 하고, UI 는 `poll_openapi` 로 결과만 받는다(§5: UI 스레드는
// 블로킹 I/O 를 하지 않는다). 키는 옵션 창(`Setting.config` 의 `nexonOpenAPIKey`)에서 온다.
// 받은 `LoadCode` 코드는 [`equipment_from_codes`] 로 장비 입력(`Slot:ID`)과 몸·믹스 값으로 바꿔
// 기존 장비 로드 경로에 넣는다.

use crate::state::AppState;
use std::collections::BTreeMap;
use std::path::Path;
use wz_openapi::code::{equip_avatar_codes, parse_load_code, parse_prisms, CodeToken, PrismCode};
use wz_openapi::curl::AnyTransport;
use wz_openapi::http::{OpenApiClient, OpenApiConfig, Region};

/// 원본 대화상자의 두 갈래.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpenApiMode {
    /// `Type1` — 캐릭터 이미지의 외형 코드.
    #[default]
    Look,
    /// `Type2` — 장비창(장비·캐시·뷰티) + String WZ 로 이름→ID.
    Equipment,
}

/// 워커가 돌려주는 값.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenApiFetched {
    /// `LoadCode` 에 차례로 넘길 코드(첫 코드가 몸·얼굴·헤어).
    pub codes: Vec<String>,
    /// `Type1` 외형 코드 버전을 모르면 그 버전(원본은 불러온 뒤 알린다).
    pub unknown_version: Option<i32>,
    /// `Type1` 의 무기 동작(0·1 한손, 2 두손, 3 건). 원본은 몸 동작 `stand`/`walk` 의 손을 바꾼다.
    pub weapon_motion_type: Option<u8>,
    /// `Type1` 의 귀 모양·표정 얼굴장식. 이 창에는 아직 그 설정이 없어 상태 줄에만 알린다.
    pub ear_type: Option<u8>,
    pub emotion_face_acc: Option<String>,
}

/// 코드에서 뽑은 GUI 장비 입력.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodeImport {
    /// `20xx` 몸 ID. 없으면 `None`(지금 값 유지).
    pub body_skin: Option<i32>,
    /// `Slot:ID` 순서대로.
    pub equipment: Vec<(String, i32)>,
    pub hair_mix: Option<(i32, i32)>,
    pub face_mix: Option<(i32, i32)>,
    /// 아이템(머리는 `120xx`) ID → 기본 프리즘(`LoadCode_ApplyPrism` 첫째).
    pub prisms: Vec<(i32, PrismCode)>,
    /// `co<n>x<x>y<y>` → (n, x, y).
    pub custom_origins: Vec<(i32, i32, i32)>,
    /// 이 창이 아직 그리지 못하는 조각(무기 이펙트 프리즘·탈것 스킬·모르는 ID).
    pub skipped: Vec<String>,
}

/// `LoadCode` 코드들을 GUI 장비 입력으로 바꾼다.
///
/// 원본 `AvatarCanvas.AddPart` 처럼 같은 칸은 뒤 코드가 덮는다. 캐시 무기(`170x`)는 무기 칸을
/// 덮고, 반지는 빈 Ring1~4 에 차례로, 넷이 다 차면 Ring1 을 덮는다. 한벌옷이 있으면 원본
/// `LoadCode` 끝처럼 상의·하의는 뺀다.
#[must_use]
pub fn equipment_from_codes(codes: &[String]) -> CodeImport {
    let mut out = CodeImport::default();
    // 원본 아바타 칸 → (나온 순서, 로더 칸 이름, ID).
    let mut slots: BTreeMap<&'static str, (usize, &'static str, i32)> = BTreeMap::new();
    let mut rings: [Option<i32>; 4] = [None; 4];
    let mut order = 0usize;
    for code in codes {
        for token in parse_load_code(code) {
            let (id, skill, mix, prism) = match token {
                CodeToken::Gear {
                    id,
                    skill,
                    mix,
                    prism,
                } => (id, skill, mix, prism),
                CodeToken::CustomOrigin { index, x, y } => {
                    out.custom_origins.retain(|(i, _, _)| *i != index);
                    out.custom_origins.push((index, x, y));
                    continue;
                }
            };
            let Some(id) = id else { continue };
            if skill {
                out.skipped.push(format!("s{id}"));
                continue;
            }
            // `-1` 같은 빈 자리에서 잡힌 작은 숫자는 어떤 칸도 아니다.
            if id < 1000 {
                continue;
            }
            let prisms = parse_prisms(&prism);
            if let Some(first) = prisms.first() {
                out.prisms.retain(|(i, _)| *i != id);
                out.prisms.push((id, *first));
            }
            if prisms.len() >= 2 && is_weapon_id(id) {
                // 무기 이펙트 프리즘(`PrismDataType.WeaponEffect`): 이 창은 무기 이펙트를 따로 그리지 않는다.
                out.skipped.push(format!("{id}{prism}"));
            }
            let (part, slot): (&'static str, &'static str) = match id / 10_000 {
                0 if id / 1000 == 2 => {
                    out.body_skin = Some(id);
                    continue;
                }
                // 머리(120xx)는 로더가 몸 `20xx` 에 맞춰 붙인다(`head_image_names`).
                1 if id / 1000 == 12 => continue,
                t if wz_avatar::gear::is_face(t) => {
                    out.face_mix = mix;
                    ("Face", "Face")
                }
                t if wz_avatar::gear::is_hair(t) => {
                    out.hair_mix = mix;
                    ("Hair", "Hair")
                }
                // 카타라(134x)는 보조무기 칸(`Gear.IsSubWeapon`)이지만 그림은 Weapon 폴더에 있다.
                134 => ("SubWeapon", "Weapon"),
                // 의자(`gearID / 10000 == 301 || gearID / 1000 == 5204`).
                301 => ("Chair", "Chair"),
                _ if id / 1000 == 5204 => ("Chair", "Chair"),
                _ => match wz_avatar::item_id_to_slot(id) {
                    Some("Ring1") => {
                        match rings.iter_mut().find(|r| r.is_none()) {
                            Some(free) => *free = Some(id),
                            None => rings[0] = Some(id),
                        }
                        continue;
                    }
                    // `GearType.cashWeapon: this.Weapon = part`.
                    Some("CashWeapon") => ("Weapon", "Weapon"),
                    // 방패도 보조무기 칸: 카타라와 서로 덮는다.
                    Some("Shield") => ("SubWeapon", "Shield"),
                    Some(slot) => (slot, slot),
                    None => {
                        out.skipped.push(id.to_string());
                        continue;
                    }
                },
            };
            slots.insert(part, (order, slot, id));
            order += 1;
        }
    }
    // `LoadCode` 끝: 한벌옷이 있으면 상의·하의를 숨기고 한벌옷을 보인다(어느 쪽이 캐시든).
    if slots.contains_key("Longcoat") {
        slots.remove("Coat");
        slots.remove("Pants");
    }
    let mut ordered: Vec<(usize, &str, i32)> = slots.into_values().collect();
    ordered.sort_by_key(|(o, _, _)| *o);
    out.equipment = ordered
        .into_iter()
        .map(|(_, s, id)| (s.to_string(), id))
        .collect();
    for (i, id) in rings.into_iter().enumerate() {
        if let Some(id) = id {
            out.equipment.push((format!("Ring{}", i + 1), id));
        }
    }
    out
}

/// `Gear.IsWeapon || IsCashWeapon` 에 해당하는 ID 분류(`item_id_to_slot` 의 무기 칸).
fn is_weapon_id(id: i32) -> bool {
    matches!(
        wz_avatar::item_id_to_slot(id),
        Some("Weapon" | "CashWeapon")
    ) || id / 10_000 == 134
}

/// `Type1` 무기 동작에 맞춰 `stand`·`walk` 몸 동작의 손(1·2)을 고른다. 다른 동작은 그대로.
#[must_use]
pub fn body_action_for_motion(current: &str, motion: u8) -> String {
    let hand = if motion == 2 { 2 } else { 1 };
    if current.starts_with("walk") {
        format!("walk{hand}")
    } else if current.starts_with("stand") {
        format!("stand{hand}")
    } else {
        current.to_string()
    }
}

fn region_of(name: &str) -> Region {
    match name {
        "MSEA" => Region::Msea,
        "TMS" => Region::Tms,
        _ => Region::Kms,
    }
}

/// 원본 `sl.Load` 처럼 String WZ 를 열어 `StringEqp` 를 읽는다.
fn load_string_eqp(data_root: &Path) -> Result<BTreeMap<i32, wz_db::linker::StringResult>, String> {
    let path = super::string_linker::find_wz(data_root, "String", &["String_000.wz", "String.wz"])
        .ok_or_else(|| format!("String WZ 없음: {}", data_root.join("String").display()))?;
    let archive = wz_core::WzArchive::open(&path).map_err(|e| e.to_string())?;
    let (arena, root) = wz_db::Arena::from_archive(&archive);
    let mut linker = wz_db::StringLinker::new();
    if !linker.load_string_wz(&arena, root) {
        return Err(format!("StringLinker 로드 실패: {}", path.display()));
    }
    Ok(linker.string_eqp)
}

/// 워커 스레드 몸통. 오류 문장은 원본 토스트와 같은 뜻으로.
fn fetch(
    key: &str,
    region: &str,
    name: &str,
    mode: OpenApiMode,
    eqp: Option<&BTreeMap<i32, wz_db::linker::StringResult>>,
    base_url: Option<&str>,
) -> Result<OpenApiFetched, String> {
    let mut config = OpenApiConfig::new(key.trim(), region_of(region));
    if let Some(base) = base_url {
        config.base_url = base.to_string();
    }
    let transport = AnyTransport::for_base_url(&config.base_url);
    let mut client = OpenApiClient::new(config, transport);
    let ocid = client.character_ocid(name).map_err(|e| e.to_string())?;
    if ocid.is_empty() {
        return Err("받은 ocid가 없습니다.".into());
    }
    match mode {
        OpenApiMode::Look => {
            let look = client
                .look_avatar(&ocid)
                .map_err(|e| e.to_string())?
                .ok_or("캐릭터 이미지 URL 에서 외형 코드를 풀 수 없습니다")?;
            let code = look
                .avatar_code()
                .ok_or("외형 코드의 믹스 비율이 숫자가 아닙니다")?;
            Ok(OpenApiFetched {
                codes: vec![code],
                unknown_version: look.unknown_ver.then_some(look.version),
                weapon_motion_type: Some(look.weapon_motion_type),
                ear_type: Some(look.ear_type),
                emotion_face_acc: Some(look.emotion_face_acc.clone()).filter(|s| !s.is_empty()),
            })
        }
        OpenApiMode::Equipment => {
            let eqp = eqp.ok_or("String WZ 를 읽지 못했습니다")?;
            let loaded = client.loaded_avatar(&ocid).map_err(|e| e.to_string())?;
            let codes = equip_avatar_codes(&loaded, |n, g| {
                wz_db::linker::find_eqp_id_by_name(eqp, n, g)
            })?;
            Ok(OpenApiFetched {
                codes,
                unknown_version: None,
                weapon_motion_type: None,
                ear_type: None,
                emotion_face_acc: None,
            })
        }
    }
}

/// 버튼: 워커를 띄운다.
pub fn start_openapi_import(state: &mut AppState) {
    if state.openapi_rx.is_some() {
        return;
    }
    let key = state.open_api_key.trim().to_string();
    if key.is_empty() {
        state.openapi_status = "설정에서 API Key를 입력해주세요.".into();
        return;
    }
    let name = state.openapi_name.trim().to_string();
    if name.is_empty() {
        state.openapi_status = "캐릭터 이름을 입력하세요".into();
        return;
    }
    // 맵을 열지 않아도 되게, 열린 WZ 위치나 `WZ_DATA_ROOT` 로 찾아 둔다.
    if state.data_root.is_none() {
        state.data_root = super::canvas::find_data_root(state.archive_path.as_deref());
    }
    let Some(data_root) = state.data_root.clone() else {
        state.openapi_status = "data_root 가 설정되지 않았습니다".into();
        return;
    };
    let mode = state.openapi_mode;
    let region = state.openapi_region.clone();
    // 이미 읽은 StringLinker 가 있으면 그 표를 쓴다.
    let eqp = state.string_linker.as_ref().map(|l| l.string_eqp.clone());
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let result = (|| {
            let eqp = match (mode, eqp) {
                (OpenApiMode::Equipment, Some(eqp)) => Some(eqp),
                (OpenApiMode::Equipment, None) => Some(load_string_eqp(&data_root)?),
                (OpenApiMode::Look, _) => None,
            };
            fetch(&key, &region, &name, mode, eqp.as_ref(), None)
        })();
        let _ = tx.send(result);
    });
    state.openapi_rx = Some(rx);
    state.openapi_status = "불러오는 중…".into();
}

/// 매 프레임: 결과가 오면 장비 입력을 채우고 다시 로드한다. 기다리는 중이면 `true`.
pub fn poll_openapi(state: &mut AppState) -> bool {
    let Some(rx) = &state.openapi_rx else {
        return false;
    };
    let result = match rx.try_recv() {
        Ok(result) => result,
        Err(crossbeam_channel::TryRecvError::Empty) => return true,
        Err(crossbeam_channel::TryRecvError::Disconnected) => {
            Err("불러오기 작업이 끝나지 않고 멈췄습니다".into())
        }
    };
    state.openapi_rx = None;
    match result {
        Ok(fetched) => apply_fetched(state, &fetched),
        Err(e) => state.openapi_status = format!("오류: {e}"),
    }
    false
}

fn apply_fetched(state: &mut AppState, fetched: &OpenApiFetched) {
    let import = equipment_from_codes(&fetched.codes);
    if let Some(body) = import.body_skin {
        state.avatar_body_skin = body;
    }
    state.hair_mix_enabled = import.hair_mix.is_some();
    if let Some((color, opacity)) = import.hair_mix {
        state.hair_mix_color = color;
        state.hair_mix_opacity = opacity;
    }
    state.face_mix_enabled = import.face_mix.is_some();
    if let Some((color, opacity)) = import.face_mix {
        state.face_mix_color = color;
        state.face_mix_opacity = opacity;
    }
    state.avatar_equipment_input = import
        .equipment
        .iter()
        .map(|(slot, id)| format!("{slot}:{id}"))
        .collect::<Vec<_>>()
        .join(",");
    state.openapi_codes = fetched.codes.clone();
    state.avatar_part_prisms = import
        .prisms
        .iter()
        .map(|(id, p)| {
            (
                *id,
                wz_avatar::PrismData {
                    color_type: p.color_type,
                    hue: p.hue,
                    saturation: p.saturation,
                    brightness: p.brightness,
                    convert_pure_black: p.pure_black,
                },
            )
        })
        .collect();
    // 원본 `CustomOrigin[id]` — 로더의 사용자 원점 입력은 ID 로 찾는다.
    state.custom_origin_input = import
        .custom_origins
        .iter()
        .map(|(i, x, y)| format!("{i}:{x},{y}"))
        .collect::<Vec<_>>()
        .join(";");
    if let Some(motion) = fetched.weapon_motion_type {
        state.body_action = body_action_for_motion(&state.body_action, motion);
    }
    // 안드로이드 덮어쓰기가 남아 있으면 불러온 캐릭터 대신 안드로이드가 그려진다.
    state.android_item.clear();
    let mut status = format!("불러옴: 장비 {}개", import.equipment.len());
    if !import.skipped.is_empty() {
        status.push_str(&format!(
            " · 아직 못 그리는 코드 {}개({})",
            import.skipped.len(),
            import.skipped.join(", ")
        ));
    }
    if !import.prisms.is_empty() {
        status.push_str(&format!(" · 프리즘 {}개", import.prisms.len()));
    }
    let mut not_here = Vec::new();
    if let Some(ear) = fetched.ear_type.filter(|e| *e != 0) {
        not_here.push(format!("귀 모양 {ear}"));
    }
    if let Some(acc) = &fetched.emotion_face_acc {
        not_here.push(format!("표정 얼굴장식 {acc}"));
    }
    if !not_here.is_empty() {
        status.push_str(&format!(
            " · 이 창에 설정이 없어 적용 안 함: {}",
            not_here.join(", ")
        ));
    }
    if let Some(version) = fetched.unknown_version {
        status.push_str(&format!(
            " · 알려지지 않은 코드 버전입니다. (버전: {version})"
        ));
    }
    state.openapi_status = status;
    if !import.equipment.is_empty() {
        super::load_avatar_with_equipment_input(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_code_maps_to_slots_body_and_mix() {
        let code = "2003, 12003+0h0s100v100, 21041+1*50, 30020, 1002140,-1,-1,1022000,\
                    -1,1040002,1060002,1072001,-1,-1,1092030,1302000,1702000,1112000,1112001,-1,-1,"
            .to_string();
        let import = equipment_from_codes(&[code]);
        assert_eq!(import.body_skin, Some(2003));
        assert_eq!(import.face_mix, Some((1, 50)));
        assert_eq!(import.hair_mix, None);
        assert_eq!(
            import.equipment,
            vec![
                ("Face".to_string(), 21041),
                ("Hair".to_string(), 30020),
                ("Cap".to_string(), 1002140),
                ("EyeAccessory".to_string(), 1022000),
                ("Coat".to_string(), 1040002),
                ("Pants".to_string(), 1060002),
                ("Shoes".to_string(), 1072001),
                ("Shield".to_string(), 1092030),
                // 캐시 무기가 무기 칸을 덮는다(자리는 처음 나온 곳이 아니라 나중 순서).
                ("Weapon".to_string(), 1702000),
                ("Ring1".to_string(), 1112000),
                ("Ring2".to_string(), 1112001),
            ]
        );
        assert!(import.skipped.is_empty());
        assert_eq!(
            import.prisms,
            vec![(
                12003,
                PrismCode {
                    color_type: 0,
                    hue: 0,
                    saturation: 100,
                    brightness: 100,
                    pure_black: false
                }
            )]
        );
    }

    #[test]
    fn later_code_overrides_the_same_slot_like_add_part() {
        let codes = vec![
            "2000,20000,30000+2*30".to_string(),
            "1002140,1040002".to_string(),
            "1003000".to_string(),
        ];
        let import = equipment_from_codes(&codes);
        assert_eq!(import.hair_mix, Some((2, 30)));
        assert_eq!(
            import.equipment,
            vec![
                ("Face".to_string(), 20000),
                ("Hair".to_string(), 30000),
                ("Coat".to_string(), 1040002),
                ("Cap".to_string(), 1003000),
            ]
        );
    }

    #[test]
    fn skill_mount_is_reported_and_origin_is_kept() {
        let import = equipment_from_codes(&["s80001000,co0x1y-2,9999999".to_string()]);
        assert!(equipment_from_codes(&["1212000".to_string()])
            .equipment
            .contains(&("Weapon".to_string(), 1212000)));
        assert!(import.equipment.is_empty());
        assert_eq!(
            import.skipped,
            vec!["s80001000".to_string(), "9999999".to_string()]
        );
        assert_eq!(import.custom_origins, vec![(0, 1, -2)]);
    }

    /// 목 서버로 이름→ocid→장비 세 곳→String WZ→코드→장비 입력까지 한 번에.
    #[test]
    fn equipment_mode_end_to_end_against_a_mock_server() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        const ITEMS: &str =
            include_str!("../../../wz-openapi/tests/fixtures/synthetic_item_equipment_200.json");
        const CASH: &str = include_str!(
            "../../../wz-openapi/tests/fixtures/synthetic_cashitem_equipment_200.json"
        );
        const BEAUTY: &str = r#"{
          "character_gender": "남",
          "character_hair": {"hair_name": "검은색 합성 헤어", "base_color": "빨간색", "mix_color": "갈색", "mix_rate": "30"},
          "character_face": {"face_name": "검은색 합성 얼굴", "base_color": "파란색", "mix_color": null, "mix_rate": "0"},
          "character_skin": {"skin_name": "합성 피부", "color_style": null, "hue": null, "saturation": null, "brightness": null}
        }"#;

        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("String")).unwrap();
        std::fs::write(
            root.path().join("String/String.wz"),
            corpus_builder::beauty_strings_pkg1(),
        )
        .unwrap();
        let eqp = load_string_eqp(root.path()).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut keyed = 0;
            for body in [r#"{"ocid":"ocid-gui"}"#, ITEMS, CASH, BEAUTY] {
                let (stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                        break;
                    }
                    if line
                        .to_ascii_lowercase()
                        .starts_with("x-nxopen-api-key: mock-key")
                    {
                        keyed += 1;
                    }
                }
                let mut stream = stream;
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                // 바로 닫으면 Windows 는 RST(10054)를 보낼 수 있다: FIN 을 보내고 다 읽고 닫는다.
                let _ = stream.shutdown(std::net::Shutdown::Write);
                let _ = std::io::copy(&mut stream, &mut std::io::sink());
            }
            keyed
        });

        let fetched = fetch(
            "mock-key",
            "KMS",
            "캐릭터",
            OpenApiMode::Equipment,
            Some(&eqp),
            Some(&base),
        )
        .unwrap();
        assert_eq!(server.join().unwrap(), 4);
        assert_eq!(
            fetched.codes,
            vec![
                "2003,23141,30021+7*30".to_string(),
                "1002140,1302000".to_string(),
                "1003000".to_string(),
                "1022000".to_string(),
            ]
        );
        let import = equipment_from_codes(&fetched.codes);
        assert_eq!(import.body_skin, Some(2003));
        assert_eq!(import.hair_mix, Some((7, 30)));
        assert_eq!(
            import.equipment,
            vec![
                ("Face".to_string(), 23141),
                ("Hair".to_string(), 30021),
                ("Weapon".to_string(), 1302000),
                ("Cap".to_string(), 1003000),
                ("EyeAccessory".to_string(), 1022000),
            ]
        );
    }

    #[test]
    fn rings_fill_free_slots_then_replace_the_first_like_add_part() {
        let codes = vec![
            "1112000,1112001,1112002,1112003".to_string(),
            "1112100,1112101".to_string(),
        ];
        let import = equipment_from_codes(&codes);
        assert_eq!(
            import.equipment,
            vec![
                ("Ring1".to_string(), 1112101),
                ("Ring2".to_string(), 1112001),
                ("Ring3".to_string(), 1112002),
                ("Ring4".to_string(), 1112003),
            ]
        );
    }

    #[test]
    fn overall_hides_top_and_bottom_like_load_code() {
        // 장비 상·하의 위에 캐시 한벌옷.
        let import = equipment_from_codes(&["1040002,1060002".to_string(), "1050000".to_string()]);
        assert_eq!(import.equipment, vec![("Longcoat".to_string(), 1050000)]);
        // 반대(장비 한벌옷 위 캐시 상·하의)도 원본은 한벌옷을 보인다.
        let import = equipment_from_codes(&["1050000".to_string(), "1040002,1060002".to_string()]);
        assert_eq!(import.equipment, vec![("Longcoat".to_string(), 1050000)]);
    }

    #[test]
    fn katara_keeps_its_own_sub_weapon_slot() {
        // 외형 코드 순서: 보조무기(카타라) 다음 무기(단검).
        let import = equipment_from_codes(&["1342000,1332000".to_string()]);
        assert_eq!(
            import.equipment,
            vec![
                ("Weapon".to_string(), 1342000),
                ("Weapon".to_string(), 1332000),
            ]
        );
        // 방패와 카타라는 같은 보조무기 칸이라 뒤가 덮는다.
        let import = equipment_from_codes(&["1092030,1342000".to_string()]);
        assert_eq!(import.equipment, vec![("Weapon".to_string(), 1342000)]);
    }

    #[test]
    fn weapon_effect_prism_is_reported_and_chairs_map() {
        let import =
            equipment_from_codes(
                &["1302000+1h10s100v100+2h20s100v100,3010000,5204000".to_string()],
            );
        assert_eq!(import.prisms.len(), 1);
        assert_eq!(import.prisms[0].0, 1302000);
        assert_eq!(import.prisms[0].1.color_type, 1);
        assert_eq!(
            import.skipped,
            vec!["1302000+1h10s100v100+2h20s100v100".to_string()]
        );
        // 의자는 같은 칸: 뒤가 덮는다.
        assert_eq!(
            import.equipment,
            vec![
                ("Weapon".to_string(), 1302000),
                ("Chair".to_string(), 5204000)
            ]
        );
    }

    #[test]
    fn weapon_motion_picks_the_hand() {
        assert_eq!(body_action_for_motion("stand1", 2), "stand2");
        assert_eq!(body_action_for_motion("walk2", 1), "walk1");
        assert_eq!(body_action_for_motion("walk1", 3), "walk1");
        assert_eq!(body_action_for_motion("jump", 2), "jump");
    }
}
