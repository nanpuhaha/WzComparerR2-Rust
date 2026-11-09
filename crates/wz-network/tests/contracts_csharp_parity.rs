//! C# `WcClient.DefaultSerializerSetting`(Newtonsoft `TypeNameHandling.Objects`
//! + `TypeNameBinder` + `ByteArrayConverter`) 결과와 17개 계약을 비교한다.
//!
//! fixture `contracts.json`은 `tools/csharp-worldmap`의 `netcontracts` 모드가
//! 원본 `WzComparerR2.Network.dll`을 로드해 실제 `JsonConvert`로 만든 것이다.

use serde::Deserialize;
use wz_network::contracts::{contract_by_id, Json, UserInfo, CONTRACT_TYPES};
use wz_network::pack::Packet;

#[derive(Deserialize)]
struct Fixture {
    binder: Vec<BinderRow>,
    cases: Vec<Case>,
    byte_decode: Vec<ByteDecode>,
}

#[derive(Deserialize)]
struct BinderRow {
    id: String,
    name: String,
    full_name: String,
}

#[derive(Deserialize)]
struct Case {
    label: String,
    #[serde(rename = "type")]
    csharp_type: String,
    json: String,
    hex: String,
    len: usize,
    decoded_type: String,
    decoded_json: String,
    byte_arrays: Vec<ByteArrayRow>,
}

#[derive(Deserialize)]
struct ByteArrayRow {
    prop: String,
    hex: String,
}

#[derive(Deserialize)]
struct ByteDecode {
    label: String,
    prop: String,
    is_null: bool,
    hex: Option<String>,
}

fn fixture() -> Fixture {
    serde_json::from_str(include_str!("contracts.json")).unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn case<'a>(fixture: &'a Fixture, label: &str) -> &'a Case {
    fixture
        .cases
        .iter()
        .find(|case| case.label == label)
        .unwrap_or_else(|| panic!("missing case {label}"))
}

fn user1() -> UserInfo {
    UserInfo {
        client_type: 1,
        sid: Some("sid-01".into()),
        uid: Some("uid-01".into()),
        nick_name: Some("테스터".into()),
        login_time_utc: "2024-01-02T03:04:05Z".into(),
    }
}

fn user2() -> UserInfo {
    UserInfo {
        client_type: 2,
        sid: Some("sid-02".into()),
        uid: None,
        nick_name: None,
        login_time_utc: "2024-02-03T04:05:06.789Z".into(),
    }
}

fn package() -> Option<Json> {
    Some(Json::parse(r#"{"kind":"ping","value":[1,2]}"#).unwrap())
}

/// 각 계약을 Rust 생성자로 만들어 C# JSON과 비교한다.
#[test]
fn constructors_match_csharp_json() {
    let fixture = fixture();
    let build: Vec<(&str, Packet)> = vec![
        ("heartbeat", Packet::Heartbeat),
        (
            "cryptreq",
            Packet::CryptReq {
                exponent: Some(vec![1, 2, 3]),
                modulus: Some(vec![9, 8, 7, 6]),
            },
        ),
        (
            "cryptresp",
            Packet::CryptResp {
                key_encrypted_s2c: Some(vec![1, 2]),
                key_encrypted_c2s: Some(vec![3, 4]),
            },
        ),
        (
            "loginreq",
            Packet::LoginReq {
                wc_id: Some("wc-01".into()),
                nick_name: Some("테스터".into()),
            },
        ),
        (
            "loginresp",
            Packet::LoginResp {
                session_id: Some("sess-42".into()),
            },
        ),
        ("getserverinforeq", Packet::GetServerInfoReq),
        (
            "getserverinforesp",
            Packet::GetServerInfoResp {
                version: Some("1.2.3".into()),
                start_time_utc: "2024-01-02T03:04:05Z".into(),
                current_time_utc: "2024-02-03T04:05:06.789Z".into(),
                user_count: 17,
            },
        ),
        ("getallusersreq", Packet::GetAllUsersReq),
        (
            "getallusersresp",
            Packet::GetAllUsersResp {
                users: Some(vec![user1(), user2()]),
            },
        ),
        (
            "sendchat",
            Packet::SendChat {
                message: Some(Json::string("안녕")),
                group: 0,
            },
        ),
        (
            "onchat",
            Packet::OnChat {
                from_id: Some("uid-01".into()),
                message: Some(Json::string("안녕")),
                group: 0,
            },
        ),
        (
            "onservermessage",
            Packet::OnServerMessage {
                message_type: 1,
                message: Some(Json::string("점검 중")),
            },
        ),
        (
            "custompackage",
            Packet::CustomPackage {
                target: 4,
                id: Some(vec![Some("uid-01".into()), Some("uid-02".into())]),
                package: package(),
            },
        ),
        (
            "oncustompackage",
            Packet::OnCustomPackage {
                from_id: Some("uid-02".into()),
                package: package(),
            },
        ),
        (
            "userprofileupdatereq",
            Packet::UserProfileUpdateReq {
                nick_name: Some("새이름".into()),
            },
        ),
        (
            "onuserupdate",
            Packet::OnUserUpdate {
                update_reason: 1,
                user_info: Some(user1()),
            },
        ),
    ];

    for (label, packet) in build {
        let row = case(&fixture, label);
        assert_eq!(packet.json(), row.json, "{label} json");
        assert_eq!(packet.encode().unwrap().len(), row.len, "{label} len");
        assert_eq!(hex(&packet.encode().unwrap()), row.hex, "{label} frame");
        assert_eq!(packet.type_full_name(), row.decoded_type, "{label} type");
    }
}

/// C#이 만든 모든 케이스(중첩 `$type`, null, 빈 배열, object 값 포함)를
/// Rust가 읽고 같은 JSON/프레임으로 다시 쓸 수 있어야 한다.
#[test]
fn decode_and_reencode_all_cases_match_csharp() {
    let fixture = fixture();
    assert_eq!(fixture.cases.len(), 25);
    for row in &fixture.cases {
        let packet = Packet::from_json(&row.json)
            .unwrap_or_else(|e| panic!("{} decode failed: {e}", row.label));
        assert_eq!(
            packet.type_full_name(),
            row.decoded_type,
            "{} type",
            row.label
        );
        assert_eq!(
            packet.type_name(),
            row.decoded_type.rsplit('.').next().unwrap(),
            "{} short type",
            row.label
        );
        assert_eq!(packet.json(), row.json, "{} re-encoded json", row.label);
        assert_eq!(
            packet.json(),
            row.decoded_json,
            "{} decoded_json",
            row.label
        );
        let frame = packet.encode().unwrap();
        assert_eq!(frame.len(), row.len, "{} len", row.label);
        assert_eq!(hex(&frame), row.hex, "{} frame", row.label);
        assert!(!row.csharp_type.is_empty());
        for bytes in &row.byte_arrays {
            assert!(!bytes.prop.is_empty());
            assert_eq!(bytes.hex.len() % 2, 0, "{} {}", row.label, bytes.prop);
        }
    }
}

/// `ByteArrayConverter`의 Base64 → byte[] 역직렬화.
#[test]
fn byte_array_converter_decodes_base64() {
    let fixture = fixture();
    let packet =
        Packet::from_json(r#"{"$type":"1","Exponent":"AQID","Modulus":"CQgHBg=="}"#).unwrap();
    assert_eq!(
        packet,
        Packet::CryptReq {
            exponent: Some(vec![1, 2, 3]),
            modulus: Some(vec![9, 8, 7, 6]),
        }
    );
    let expected: Vec<_> = fixture
        .byte_decode
        .iter()
        .filter(|row| row.label == "cryptreq")
        .collect();
    assert_eq!(expected.len(), 2);

    let empty = Packet::from_json(r#"{"$type":"1","Exponent":"","Modulus":null}"#).unwrap();
    assert_eq!(
        empty,
        Packet::CryptReq {
            exponent: Some(Vec::new()),
            modulus: None,
        }
    );
    let empty_rows: Vec<_> = fixture
        .byte_decode
        .iter()
        .filter(|row| row.label == "cryptreq-empty")
        .collect();
    assert!(empty_rows
        .iter()
        .any(|row| row.prop == "Modulus" && row.is_null));
    assert!(empty_rows
        .iter()
        .any(|row| row.prop == "Exponent" && row.hex.as_deref() == Some("")));

    let resp =
        Packet::from_json(r#"{"$type":"2","KeyEncryptedS2C":"AQI=","KeyEncryptedC2S":"AwQ="}"#)
            .unwrap();
    assert_eq!(
        resp,
        Packet::CryptResp {
            key_encrypted_s2c: Some(vec![1, 2]),
            key_encrypted_c2s: Some(vec![3, 4]),
        }
    );
}

/// `TypeNameBinder`의 `[JsonObject]` 표 17개가 C#과 같다.
#[test]
fn type_name_binder_matches_csharp() {
    let fixture = fixture();
    assert_eq!(fixture.binder.len(), 17);
    assert_eq!(CONTRACT_TYPES.len(), 17);
    for row in &fixture.binder {
        let ours =
            contract_by_id(&row.id).unwrap_or_else(|| panic!("missing contract id {}", row.id));
        assert_eq!(ours.name, row.name, "id {}", row.id);
        assert_eq!(ours.full_name, row.full_name, "id {}", row.id);
    }
}

/// C#이 실제로 `$type`을 쓰는 위치 — 중첩 `UserInfo`에는 쓰고
/// `object`에 담긴 `JObject`에는 쓰지 않는다.
#[test]
fn nested_type_name_rules_match_csharp() {
    let fixture = fixture();
    let all_users = case(&fixture, "getallusersresp");
    assert!(all_users
        .json
        .contains(r#""Users":[{"$type":"8A","ClientType":1"#));
    let object_message = case(&fixture, "sendchat-object");
    assert!(object_message
        .json
        .contains(r#""Message":{"text":"안녕","n":2}"#));
    assert!(!object_message.json.contains(r#""Message":{"$type""#));
}
