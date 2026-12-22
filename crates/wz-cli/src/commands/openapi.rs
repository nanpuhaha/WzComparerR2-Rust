//! `wz open-api-fetch` — Nexon OpenAPI 성공 경로(#112).
//!
//! 전송(시스템 `curl`·로컬 TCP)과 아바타 코드 만들기는 GUI 와 함께 쓰려고 `wz-openapi` 에 있다.

use std::collections::BTreeMap;
use std::path::Path;
use wz_db::linker::StringResult;
use wz_openapi::code::equip_avatar_codes;
use wz_openapi::curl::AnyTransport;
use wz_openapi::http::{OpenApiClient, OpenApiConfig, Region};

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
            .map(|eqp| {
                equip_avatar_codes(&loaded, |name, gender| {
                    wz_db::linker::find_eqp_id_by_name(eqp, name, gender)
                })
            })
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
    #[test]
    fn hair_colours_match_the_string_table() {
        assert_eq!(
            wz_openapi::code::HAIR_COLORS,
            wz_db::cosmetic_eulo::HAIR_COLORS
        );
    }

    #[test]
    fn finds_smallest_id_of_matching_gender() {
        use std::collections::BTreeMap;
        use wz_db::linker::{find_eqp_id_by_name, StringResult};
        let eqp: BTreeMap<i32, StringResult> = [(21041, "얼굴"), (20041, "얼굴"), (2000, "피부")]
            .into_iter()
            .map(|(id, name)| {
                (
                    id,
                    StringResult {
                        name: name.to_string(),
                        ..Default::default()
                    },
                )
            })
            .collect();
        // 20041 은 남자(성별 0), 21041 은 여자(1) 얼굴.
        assert_eq!(find_eqp_id_by_name(&eqp, "얼굴", 1), "21041");
        assert_eq!(find_eqp_id_by_name(&eqp, "얼굴", 0), "20041");
        assert_eq!(find_eqp_id_by_name(&eqp, "얼굴", 2), "20041");
        assert_eq!(find_eqp_id_by_name(&eqp, "", 2), "");
    }
}
