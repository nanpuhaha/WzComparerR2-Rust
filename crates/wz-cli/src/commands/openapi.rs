//! `wz open-api-fetch` — Nexon OpenAPI 성공 경로(#112).
//!
//! `https://` 는 OS에 들어 있는 `curl`로 보낸다(Windows 10 1803 이상, macOS,
//! 대부분의 Linux). 원본은 .NET `HttpClient`(OS TLS)를 썼고, 여기서도 TLS 스택을
//! 크레이트로 끌어오지 않는다. API 키는 명령줄 인자가 아니라 표준 입력의
//! curl 설정(`-K -`)으로 넘겨 프로세스 목록에 보이지 않게 한다.
//! `http://`(로컬 목 서버)는 `wz_openapi::http::TcpTransport`를 쓴다.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use wz_db::linker::StringResult;
use wz_openapi::equipment::LoadedAvatarData;
use wz_openapi::http::{
    HttpResponse, OpenApiClient, OpenApiConfig, Region, TcpTransport, Transport, TransportError,
};

const STATUS_MARKER: &str = "\n__WZ_HTTP_STATUS__";

/// 시스템 `curl`로 GET 한다.
pub struct CurlTransport {
    program: String,
    timeout_secs: u32,
}

impl Default for CurlTransport {
    fn default() -> Self {
        Self {
            program: std::env::var("WZ_CURL").unwrap_or_else(|_| "curl".to_string()),
            timeout_secs: 30,
        }
    }
}

/// curl 설정 파일의 큰따옴표 값. `\` 와 `"` 만 이스케이프한다.
fn quote(value: &str) -> Result<String, TransportError> {
    if value.contains(['\r', '\n']) {
        return Err(TransportError::Malformed("줄바꿈이 든 값".into()));
    }
    Ok(format!(
        "\"{}\"",
        value.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

/// 표준 입력으로 넘길 curl 설정.
pub fn curl_config(
    url: &str,
    headers: &[(String, String)],
    timeout_secs: u32,
) -> Result<String, TransportError> {
    let mut config = String::new();
    config.push_str(&format!("url = {}\n", quote(url)?));
    for (name, value) in headers {
        config.push_str(&format!(
            "header = {}\n",
            quote(&format!("{name}: {value}"))?
        ));
    }
    config.push_str("silent\nshow-error\n");
    config.push_str(&format!("max-time = {timeout_secs}\n"));
    // 따옴표 안의 `\n` 은 curl 이 줄바꿈으로 읽는다(STATUS_MARKER 와 같은 값).
    config.push_str("write-out = \"\\n__WZ_HTTP_STATUS__%{http_code}\"\n");
    Ok(config)
}

/// curl 표준 출력(본문 + 표지 + 상태 코드)을 나눈다.
pub fn split_curl_output(stdout: &[u8]) -> Result<HttpResponse, TransportError> {
    let text = String::from_utf8_lossy(stdout);
    let (body, status) = text
        .rsplit_once(STATUS_MARKER)
        .ok_or_else(|| TransportError::Malformed("curl 상태 코드가 없습니다".into()))?;
    let status = status
        .trim()
        .parse::<u16>()
        .map_err(|_| TransportError::Malformed(format!("curl 상태 코드: {status}")))?;
    if status == 0 {
        return Err(TransportError::Io("응답을 받지 못했습니다".into()));
    }
    Ok(HttpResponse {
        status,
        body: body.to_string(),
    })
}

impl Transport for CurlTransport {
    fn get(
        &mut self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<HttpResponse, TransportError> {
        let config = curl_config(url, headers, self.timeout_secs)?;
        let mut child = Command::new(&self.program)
            // `-q` 는 첫 인자여야 한다: 사용자 `.curlrc`(include 등)가 응답 형식을 바꾸지 못하게.
            .args(["-q", "-K", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                TransportError::Io(format!(
                    "curl 을 실행할 수 없습니다({e}). curl 을 설치하거나 WZ_CURL 로 경로를 지정하세요"
                ))
            })?;
        {
            let mut stdin = child
                .stdin
                .take()
                .ok_or_else(|| TransportError::Io("curl 표준 입력".into()))?;
            stdin
                .write_all(config.as_bytes())
                .map_err(|e| TransportError::Io(e.to_string()))?;
        }
        let output = child
            .wait_with_output()
            .map_err(|e| TransportError::Io(e.to_string()))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(TransportError::Io(format!(
                "curl 실패({}): {}",
                output.status,
                stderr.trim()
            )));
        }
        split_curl_output(&output.stdout)
    }
}

/// `http://` 는 TCP, 그 밖은 curl.
pub enum AnyTransport {
    Tcp(TcpTransport),
    Curl(CurlTransport),
}

impl AnyTransport {
    /// `WZ_OPENAPI_TRANSPORT=curl` 이면 `http://` 도 curl 로 보낸다(시험용).
    pub fn for_base_url(base_url: &str) -> Self {
        let force_curl = std::env::var("WZ_OPENAPI_TRANSPORT").is_ok_and(|v| v == "curl");
        if base_url.starts_with("http://") && !force_curl {
            AnyTransport::Tcp(TcpTransport)
        } else {
            AnyTransport::Curl(CurlTransport::default())
        }
    }
}

impl Transport for AnyTransport {
    fn get(
        &mut self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<HttpResponse, TransportError> {
        match self {
            AnyTransport::Tcp(t) => t.get(url, headers),
            AnyTransport::Curl(t) => t.get(url, headers),
        }
    }
}

/// `AvatarCanvas.HairColor`.
pub const HAIR_COLORS: [&str; 8] = wz_db::cosmetic_eulo::HAIR_COLORS;
/// `AvatarCanvas.FaceColor`.
pub const FACE_COLORS: [&str; 8] = [
    "검은색",
    "파란색",
    "빨간색",
    "초록색",
    "갈색",
    "에메랄드",
    "보라색",
    "자수정",
];

/// C# `Array.IndexOf` — 없으면 -1.
fn index_of(table: &[&str; 8], name: &str) -> i32 {
    table
        .iter()
        .position(|c| *c == name)
        .map_or(-1, |i| i as i32)
}

/// AvatarForm `FindIDFromString` — `StringEqp` 에서 이름이 같은 첫 장비.
///
/// `gender` 2 는 성별을 보지 않고, 0·1 은 `(gender + 1) & GetCosmeticGender(id)` 로 거른다.
/// 원본 `Dictionary` 는 읽은 순서로 돌지만 여기 표는 ID 순이라, 이름과 성별이 모두
/// 같은 장비가 여럿이면 가장 작은 ID 를 고른다.
pub fn find_id_from_string(eqp: &BTreeMap<i32, StringResult>, name: &str, gender: i32) -> String {
    if name.is_empty() {
        return String::new();
    }
    eqp.iter()
        .find(|(id, r)| {
            r.name == name && (gender == 2 || ((gender + 1) & wz_db::get_cosmetic_gender(**id)) > 0)
        })
        .map(|(id, _)| id.to_string())
        .unwrap_or_default()
}

/// C# `s.Remove(at, 1).Insert(at, value)` (ASCII 숫자 ID 에만 쓴다).
fn replace_digit(id: &str, at: usize, value: i32) -> String {
    format!("{}{}{}", &id[..at], value, &id[at + 1..])
}

/// AvatarForm `Type2`(장비창 기준)가 `LoadCode` 에 넘기는 코드들.
///
/// 첫 코드는 피부·얼굴·헤어(모드 0), 뒤는 비어 있지 않은 장비·캐시·프리셋 목록(모드 1)이다.
pub fn equip_avatar_codes(
    loaded: &LoadedAvatarData,
    eqp: &BTreeMap<i32, StringResult>,
) -> Result<Vec<String>, String> {
    let info =
        |map: &BTreeMap<String, String>, key: &str| map.get(key).cloned().unwrap_or_default();
    let skin = find_id_from_string(eqp, &info(&loaded.skin_info, "SkinName"), 2);
    let mut face = find_id_from_string(eqp, &info(&loaded.face_info, "FaceName"), loaded.gender);
    let mut hair = find_id_from_string(eqp, &info(&loaded.hair_info, "HairName"), loaded.gender);
    if skin.is_empty() {
        return Err("캐릭터를 접속해서 갱신해주세요.".into());
    }
    if face.len() == 5 {
        face = replace_digit(
            &face,
            2,
            index_of(&FACE_COLORS, &info(&loaded.face_info, "BaseColor")),
        );
    }
    if hair.len() == 5 {
        hair = replace_digit(
            &hair,
            4,
            index_of(&HAIR_COLORS, &info(&loaded.hair_info, "BaseColor")),
        );
    }
    let mix = |table: &[&str; 8], map: &BTreeMap<String, String>| {
        let color = info(map, "MixColor");
        if color.is_empty() {
            String::new()
        } else {
            format!("+{}*{}", index_of(table, &color), info(map, "MixRate"))
        }
    };
    let mut codes = vec![format!(
        "{skin},{face}{},{hair}{}",
        mix(&FACE_COLORS, &loaded.face_info),
        mix(&HAIR_COLORS, &loaded.hair_info)
    )];
    for list in [
        &loaded.item_list,
        &loaded.cash_base_item_list,
        &loaded.cash_preset_item_list,
    ] {
        if !list.is_empty() {
            codes.push(list.join(","));
        }
    }
    Ok(codes)
}

fn load_string_eqp(path: &Path) -> Result<BTreeMap<i32, StringResult>, Box<dyn std::error::Error>> {
    let archive = wz_core::WzArchive::open(path)?;
    let (arena, root) = wz_db::Arena::from_archive(&archive);
    let mut linker = wz_db::StringLinker::new();
    if !linker.load_string_wz(&arena, root) {
        return Err(format!("StringLinker 로드 실패: {}", path.display()).into());
    }
    Ok(linker.string_eqp)
}

pub struct OpenApiFetchArgs<'a> {
    pub key: Option<&'a str>,
    pub name: Option<&'a str>,
    pub ocid: Option<&'a str>,
    pub region: &'a str,
    pub base_url: &'a str,
    pub equip: bool,
    pub look: bool,
    /// `--equip` 와 함께: String WZ 로 이름을 ID 로 바꿔 Type2 코드를 만든다.
    pub string: Option<&'a Path>,
    pub json: bool,
}

pub fn cmd_openapi_fetch(args: OpenApiFetchArgs<'_>) -> Result<(), Box<dyn std::error::Error>> {
    let key = args
        .key
        .map(str::to_string)
        .or_else(|| std::env::var("OPENAPI_KEY").ok())
        .filter(|k| !k.trim().is_empty())
        .ok_or("API 키가 필요합니다 (--key 또는 OPENAPI_KEY)")?;
    let region = match args.region.to_ascii_uppercase().as_str() {
        "KMS" => Region::Kms,
        "MSEA" => Region::Msea,
        "TMS" => Region::Tms,
        other => return Err(format!("알 수 없는 리전: {other}").into()),
    };
    let mut config = OpenApiConfig::new(key.trim(), region);
    config.base_url = args.base_url.to_string();
    let mut client = OpenApiClient::new(config, AnyTransport::for_base_url(args.base_url));

    let ocid = match args.ocid {
        Some(ocid) => ocid.to_string(),
        None => {
            let name = args.name.ok_or("--name 또는 --ocid 가 필요합니다")?;
            client.character_ocid(name)?
        }
    };

    if args.look {
        let look = client
            .look_avatar(&ocid)?
            .ok_or("캐릭터 이미지 URL 에서 외형 코드를 풀 수 없습니다")?;
        let code = look
            .avatar_code()
            .ok_or("외형 코드의 믹스 비율이 숫자가 아닙니다")?;
        if args.json {
            let mut value = serde_json::to_value(&look)?;
            value["avatar_code"] = serde_json::Value::String(code);
            println!("{}", serde_json::to_string_pretty(&value)?);
        } else {
            println!("ocid={ocid}");
            println!("version={} unknown={}", look.version, look.unknown_ver);
            println!("{code}");
        }
        if look.unknown_ver {
            // 원본도 코드를 불러온 뒤 같은 내용으로 알린다.
            eprintln!("알려지지 않은 코드 버전입니다. (버전: {})", look.version);
        }
        return Ok(());
    }

    if args.equip {
        // WZ 를 먼저 열어, 파일 문제로 API 호출을 낭비하지 않는다.
        let eqp = args.string.map(load_string_eqp).transpose()?;
        let loaded = client.loaded_avatar(&ocid)?;
        let codes = eqp
            .as_ref()
            .map(|eqp| equip_avatar_codes(&loaded, eqp))
            .transpose()?;
        if args.json {
            let mut value = serde_json::to_value(&loaded)?;
            if let Some(codes) = &codes {
                value["avatar_codes"] = serde_json::to_value(codes)?;
            }
            println!("{}", serde_json::to_string_pretty(&value)?);
        } else {
            if let Some(codes) = &codes {
                for code in codes {
                    println!("code={code}");
                }
            }
            println!("ocid={ocid}");
            println!(
                "gender={} preset={} cash_preset={}",
                loaded.gender, loaded.preset, loaded.cash_preset
            );
            println!("items={}", loaded.item_list.join(","));
            println!("cash_base={}", loaded.cash_base_item_list.join(","));
            println!(
                "cash_preset_items={}",
                loaded.cash_preset_item_list.join(",")
            );
            for (label, info) in [
                ("hair", &loaded.hair_info),
                ("face", &loaded.face_info),
                ("skin", &loaded.skin_info),
            ] {
                let parts: Vec<String> = info.iter().map(|(k, v)| format!("{k}={v}")).collect();
                println!("{label}: {}", parts.join(" "));
            }
        }
        return Ok(());
    }

    let basic = client.character_basic(&ocid)?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&basic)?);
    } else {
        println!("ocid={ocid}");
        println!(
            "{} Lv.{} {} ({})",
            basic.character_name.clone().unwrap_or_default(),
            basic.character_level.unwrap_or(0),
            basic.character_class.clone().unwrap_or_default(),
            basic.world_name.clone().unwrap_or_default()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_quotes_values_and_keeps_key_off_argv() {
        let config = curl_config(
            "https://open.api.nexon.com/maplestory/v1/id?character_name=a%22b",
            &[("x-nxopen-api-key".into(), "k\"e\\y".into())],
            30,
        )
        .unwrap();
        assert!(config.contains(
            "url = \"https://open.api.nexon.com/maplestory/v1/id?character_name=a%22b\"\n"
        ));
        assert!(config.contains("header = \"x-nxopen-api-key: k\\\"e\\\\y\"\n"));
        assert!(config.contains("write-out = \"\\n__WZ_HTTP_STATUS__%{http_code}\"\n"));
    }

    #[test]
    fn config_rejects_line_breaks() {
        assert!(curl_config("https://x/\nheader = evil", &[], 30).is_err());
        assert!(curl_config("https://x/", &[("a".into(), "b\r\nc".into())], 30).is_err());
    }

    fn eqp(rows: &[(i32, &str)]) -> BTreeMap<i32, StringResult> {
        rows.iter()
            .map(|(id, name)| {
                (
                    *id,
                    StringResult {
                        name: (*name).to_string(),
                        ..Default::default()
                    },
                )
            })
            .collect()
    }

    #[test]
    fn type2_needs_a_known_skin() {
        let loaded = LoadedAvatarData::default();
        assert_eq!(
            equip_avatar_codes(&loaded, &eqp(&[])).unwrap_err(),
            "캐릭터를 접속해서 갱신해주세요."
        );
    }

    #[test]
    fn unknown_colour_inserts_minus_one_like_array_index_of() {
        let mut loaded = LoadedAvatarData {
            gender: 1,
            ..Default::default()
        };
        loaded.skin_info.insert("SkinName".into(), "피부".into());
        loaded.face_info.insert("FaceName".into(), "얼굴".into());
        loaded.face_info.insert("BaseColor".into(), "없는색".into());
        loaded.face_info.insert("MixColor".into(), "자수정".into());
        loaded.face_info.insert("MixRate".into(), "50".into());
        let codes = equip_avatar_codes(&loaded, &eqp(&[(2000, "피부"), (21041, "얼굴")])).unwrap();
        // 얼굴 셋째 자리가 "-1" 로 바뀌고, 믹스 자수정은 FaceColor 7. 헤어는 찾지 못해 빈칸.
        assert_eq!(codes, vec!["2000,21-141+7*50,".to_string()]);
    }

    #[test]
    fn splits_body_and_status() {
        let out = b"{\"ocid\":\"a\"}\n__WZ_HTTP_STATUS__200";
        let response = split_curl_output(out).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, "{\"ocid\":\"a\"}");
        assert!(split_curl_output(b"no marker").is_err());
        assert!(split_curl_output(b"\n__WZ_HTTP_STATUS__000").is_err());
    }
}
