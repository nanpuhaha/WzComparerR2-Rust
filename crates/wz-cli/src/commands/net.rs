//! `wz net-pack` — 계약 JSON ↔ `WcClient.EncodePack` 프레임.
//!
//! - 인코드: `wz net-pack PackOnChat '{"FromID":"uid-01","Message":"hi","Group":0}'`
//! - 디코드: `wz net-pack --decode 3d007b222474797065223a223130222c...`
//!
//! `$type`은 계약 이름에서 자동으로 넣는다. 입력에 이미 있으면 그대로 쓴다.

use std::error::Error;
use wz_network::contracts::{contract_by_id, contract_by_name, Json};
use wz_network::pack::Packet;

pub fn cmd_net_pack(
    input: &str,
    body: Option<&str>,
    decode: bool,
    json: bool,
) -> Result<(), Box<dyn Error>> {
    if decode {
        return decode_pack(input, json);
    }
    let body = body.ok_or("net-pack: 계약 JSON이 필요합니다")?;
    let contract = contract_by_name(input)
        .or_else(|| contract_by_id(input))
        .ok_or_else(|| format!("net-pack: 알 수 없는 계약 {input}"))?;
    if contract.id == "8A" {
        return Err("net-pack: UserInfo(8A)는 단독 프레임 계약이 아닙니다".into());
    }

    let value = Json::parse(body)?;
    let Json::Object(mut entries) = value else {
        return Err("net-pack: 계약 JSON은 객체여야 합니다".into());
    };
    if let Some(index) = entries.iter().position(|(key, _)| key == "$type") {
        if entries[index].1.as_str() != Some(contract.id) {
            return Err(format!(
                "net-pack: $type이 {}가 아니라 {}입니다",
                contract.id,
                entries[index].1.to_json_string()
            )
            .into());
        }
    } else {
        entries.insert(0, ("$type".into(), Json::string(contract.id)));
    }
    let text = Json::Object(entries).to_json_string();
    let packet = Packet::from_json(&text)?;
    let frame = packet
        .encode()
        .ok_or("net-pack: 패킷이 65535바이트를 넘습니다")?;

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "contract": packet.type_name(),
                "type": packet.type_id(),
                "json": packet.json(),
                "hex": hex(&frame),
                "len": frame.len(),
            }))?
        );
    } else {
        println!(
            "contract {} ($type {})",
            packet.type_name(),
            packet.type_id()
        );
        println!("json {}", packet.json());
        println!("hex {}", hex(&frame));
        println!("len {}", frame.len());
    }
    Ok(())
}

fn decode_pack(input: &str, json: bool) -> Result<(), Box<dyn Error>> {
    let trimmed = input.trim();
    let (body, frame_hex) = if trimmed.starts_with('{') {
        (trimmed.as_bytes().to_vec(), None)
    } else {
        let text = trimmed.strip_prefix("0x").unwrap_or(trimmed);
        let frame = hex_decode(text).ok_or("net-pack: hex 프레임이 아닙니다")?;
        if frame.len() < 2 {
            return Err("net-pack: 프레임이 너무 짧습니다".into());
        }
        let len = u16::from_le_bytes([frame[0], frame[1]]) as usize;
        if len + 2 != frame.len() {
            return Err(format!(
                "net-pack: 프레임 길이 불일치 (헤더 {len}, 실제 {})",
                frame.len() - 2
            )
            .into());
        }
        (frame[2..].to_vec(), Some(hex(&frame)))
    };
    let text = std::str::from_utf8(&body).map_err(|_| "net-pack: 본문이 UTF-8이 아닙니다")?;
    let packet = Packet::from_json(text)?;

    if json {
        let mut value = serde_json::json!({
            "contract": packet.type_name(),
            "type": packet.type_id(),
            "decoded_type": packet.type_full_name(),
            "json": packet.json(),
        });
        if let Some(frame_hex) = &frame_hex {
            value["hex"] = serde_json::Value::String(frame_hex.clone());
        }
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "type {} ($type {})",
            packet.type_full_name(),
            packet.type_id()
        );
        println!("json {}", packet.json());
        if let Some(frame_hex) = &frame_hex {
            println!("hex {frame_hex}");
        }
    }
    Ok(())
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).ok())
        .collect()
}
