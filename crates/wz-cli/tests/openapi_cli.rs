//! `wz open-api-fetch` 성공 경로(#112)를 로컬 목 서버로 확인한다.
//!
//! 실제 `https://open.api.nexon.com` 은 API 키가 필요해 CI 에서 부르지 않는다.
//! 같은 경로·헤더·JSON 스키마를 흉내 내는 서버로 CLI 끝까지 돌리고,
//! `https` 에 쓰는 curl 전송은 같은 목 서버에 `http://` 로 붙여 확인한다.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::thread;

const ITEMS: &str = include_str!("fixtures/synthetic_item_equipment_200.json");
const CASH: &str = include_str!("fixtures/synthetic_cashitem_equipment_200.json");
const BEAUTY: &str = include_str!("fixtures/synthetic_beauty_equipment_200.json");

struct Recorded {
    request_line: String,
    headers: Vec<String>,
}

fn serve(listener: &TcpListener, status: u16, body: &str) -> Recorded {
    let (stream, _) = listener.accept().unwrap();
    let recorded = read_request(&stream);
    respond(stream, status, body);
    recorded
}

fn read_request(stream: &TcpStream) -> Recorded {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request_line = String::new();
    reader.read_line(&mut request_line).unwrap();
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() == 0 {
            break;
        }
        let trimmed = line.trim_end().to_string();
        if trimmed.is_empty() {
            break;
        }
        headers.push(trimmed);
    }
    Recorded {
        request_line: request_line.trim_end().to_string(),
        headers,
    }
}

fn respond(mut stream: TcpStream, status: u16, body: &str) {
    let response = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).unwrap();
    stream.flush().unwrap();
    // 바로 닫으면 Windows 는 연결을 끊어(RST, os error 10054) 클라이언트가 응답을 못 읽을 수
    // 있다. 쓰기 쪽만 닫아 FIN 을 보내고, 클라이언트가 닫을 때까지 읽어 버린다.
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = std::io::copy(&mut stream, &mut std::io::sink());
}

fn has_key(r: &Recorded, key: &str) -> bool {
    r.headers
        .iter()
        .any(|h| h.eq_ignore_ascii_case(&format!("x-nxopen-api-key: {key}")))
}

#[test]
fn equip_flag_prints_loaded_avatar_json() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        vec![
            serve(&listener, 200, r#"{"ocid":"ocid-1"}"#),
            serve(&listener, 200, ITEMS),
            serve(&listener, 200, CASH),
            serve(&listener, 200, BEAUTY),
        ]
    });

    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args([
            "open-api-fetch",
            "--base-url",
            &format!("http://{addr}"),
            "--name",
            "합성",
            "--equip",
            "--json",
        ])
        .env("OPENAPI_KEY", "mock-env-key")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["gender"], 0);
    assert_eq!(json["item_list"], serde_json::json!(["1002140", "1302000"]));
    assert_eq!(
        json["cash_preset_item_list"],
        serde_json::json!(["1022000"])
    );
    assert_eq!(json["hair_info"]["MixRate"], "30");

    let recorded = server.join().unwrap();
    assert!(recorded[0]
        .request_line
        .starts_with("GET /maplestory/v1/id?character_name="));
    assert!(recorded[3]
        .request_line
        .starts_with("GET /maplestory/v1/character/beauty-equipment?ocid=ocid-1 "));
    assert!(recorded.iter().all(|r| has_key(r, "mock-env-key")));
}

#[test]
fn missing_key_is_an_error_before_any_request() {
    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args([
            "open-api-fetch",
            "--base-url",
            "http://127.0.0.1:9",
            "--ocid",
            "x",
        ])
        .env_remove("OPENAPI_KEY")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("OPENAPI_KEY"));
}

fn curl_available() -> bool {
    Command::new("curl")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// `https` 에 쓰는 curl 전송: 키는 표준 입력 설정으로 가고, 오류 봉투도 그대로 받는다.
#[test]
fn curl_transport_sends_key_and_surfaces_error_envelope() {
    if !curl_available() {
        eprintln!("curl 이 없어 건너뜀");
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        vec![
            serve(&listener, 200, r#"{"ocid":"ocid-2"}"#),
            serve(
                &listener,
                400,
                r#"{"error":{"name":"OPENAPI00004","message":"Please input valid parameter"}}"#,
            ),
        ]
    });

    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args([
            "open-api-fetch",
            "--base-url",
            &format!("http://{addr}"),
            "--name",
            "합성",
            "--region",
            "TMS",
        ])
        .env("OPENAPI_KEY", "mock-curl-key")
        .env("WZ_OPENAPI_TRANSPORT", "curl")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("OPENAPI00004"), "stderr: {stderr}");

    let recorded = server.join().unwrap();
    assert!(recorded[0]
        .request_line
        .starts_with("GET /maplestorytw/v1/id?character_name=%ED%95%A9%EC%84%B1 "));
    assert_eq!(
        recorded[1].request_line,
        "GET /maplestorytw/v1/character/basic?ocid=ocid-2 HTTP/1.1"
    );
    assert!(recorded.iter().all(|r| has_key(r, "mock-curl-key")));
}

#[test]
fn look_flag_reports_a_missing_look_code() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        serve(
            &listener,
            200,
            r#"{"character_name":"합성","character_image":"https://example.invalid/no-code"}"#,
        )
    });
    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args([
            "open-api-fetch",
            "--base-url",
            &format!("http://{addr}"),
            "--ocid",
            "ocid-3",
            "--look",
        ])
        .env("OPENAPI_KEY", "mock-env-key")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("외형 코드"));
    let recorded = server.join().unwrap();
    assert_eq!(
        recorded.request_line,
        "GET /maplestory/v1/character/basic?ocid=ocid-3 HTTP/1.1"
    );
}

/// `--equip --string`: AvatarForm Type2 처럼 피부·얼굴·헤어 이름을 String WZ 에서 찾아
/// 색상 자리를 바꾸고, 장비 목록과 함께 `LoadCode` 코드로 낸다.
#[test]
fn equip_with_string_wz_builds_type2_codes() {
    let dir = tempfile::tempdir().unwrap();
    let string_wz = dir.path().join("String.wz");
    std::fs::write(&string_wz, corpus_builder::beauty_strings_pkg1()).unwrap();

    let beauty = r#"{
      "character_gender": "남",
      "character_hair": {"hair_name": "검은색 합성 헤어", "base_color": "빨간색", "mix_color": "갈색", "mix_rate": "30"},
      "character_face": {"face_name": "검은색 합성 얼굴", "base_color": "파란색", "mix_color": null, "mix_rate": "0"},
      "character_skin": {"skin_name": "합성 피부", "color_style": null, "hue": null, "saturation": null, "brightness": null}
    }"#;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        vec![
            serve(&listener, 200, ITEMS),
            serve(&listener, 200, CASH),
            serve(&listener, 200, beauty),
        ]
    });

    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args([
            "open-api-fetch",
            "--base-url",
            &format!("http://{addr}"),
            "--ocid",
            "ocid-4",
            "--equip",
            "--string",
        ])
        .arg(&string_wz)
        .arg("--json")
        .env("OPENAPI_KEY", "mock-env-key")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        json["avatar_codes"],
        serde_json::json!([
            // 얼굴: 여성용 21041 은 건너뛰고 23041, 셋째 자리를 파란색(1)으로.
            // 헤어: 30020 의 다섯째 자리를 빨간색(1)으로, 믹스 갈색(7)*30.
            "2003,23141,30021+7*30",
            "1002140,1302000",
            "1003000",
            "1022000"
        ])
    );
    assert_eq!(server.join().unwrap().len(), 3);
}

#[test]
fn string_flag_requires_equip() {
    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args(["open-api-fetch", "--ocid", "x", "--string", "String.wz"])
        .env("OPENAPI_KEY", "k")
        .output()
        .unwrap();
    assert!(!output.status.success());
}

/// #145 Windows 확인: 실제 API 의 캐시 아이콘에는 18자 코드가 섞여 있다.
/// 전에는 불러오기 전체가 실패했다.
#[test]
fn equip_accepts_eighteen_char_cash_icon_codes() {
    let code = "LFPBLHOAKLKLKLKLKL";
    let cash = CASH.replace("icon/LFPBLHO\"", &format!("icon/{code}\""));
    assert_ne!(cash, CASH);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        vec![
            serve(&listener, 200, r#"{"ocid":"ocid-1"}"#),
            serve(&listener, 200, ITEMS),
            serve(&listener, 200, &cash),
            serve(&listener, 200, BEAUTY),
        ]
    });
    let output = Command::new(env!("CARGO_BIN_EXE_wz"))
        .args([
            "open-api-fetch",
            "--base-url",
            &format!("http://{addr}"),
            "--name",
            "합성",
            "--equip",
            "--json",
        ])
        .env("OPENAPI_KEY", "mock-env-key")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    server.join().unwrap();
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let id = wz_openapi::get_item_id(&code[..8]).unwrap();
    let all: Vec<&str> = ["cash_base_item_list", "cash_preset_item_list"]
        .iter()
        .flat_map(|k| json[*k].as_array().unwrap().iter())
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(all.contains(&id.as_str()), "{all:?}");
}
