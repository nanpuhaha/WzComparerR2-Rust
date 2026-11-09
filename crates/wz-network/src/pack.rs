//! `WzComparerR2.Network.Contracts` 패킷 직렬화.
//!
//! 원본 `WcClient.EncodePack`은 Newtonsoft.Json을
//! `TypeNameHandling.Objects` + `[JsonObject("id")]` 바인더 + `byte[]` →
//! Base64 컨버터로 직렬화한 뒤 UTF-8 바이트 앞에 uint16 LE 길이를 붙인다.
//! 여기서는 17개 계약(`UserInfo` 포함)을 같은 순서/필드명/타입 id로 만든다.
//! 필드가 null이면 원본과 같이 JSON `null`을 쓴다.

use crate::base64;
use crate::contracts::{
    contract_by_id, find, option_string, required_i32, required_string, ContractError, Json,
    UserInfo,
};
use crate::encode_frame;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    Heartbeat,
    CryptReq {
        exponent: Option<Vec<u8>>,
        modulus: Option<Vec<u8>>,
    },
    CryptResp {
        key_encrypted_s2c: Option<Vec<u8>>,
        key_encrypted_c2s: Option<Vec<u8>>,
    },
    LoginReq {
        wc_id: Option<String>,
        nick_name: Option<String>,
    },
    LoginResp {
        session_id: Option<String>,
    },
    GetServerInfoReq,
    GetServerInfoResp {
        version: Option<String>,
        start_time_utc: String,
        current_time_utc: String,
        user_count: i32,
    },
    GetAllUsersReq,
    GetAllUsersResp {
        users: Option<Vec<UserInfo>>,
    },
    SendChat {
        message: Option<Json>,
        group: i32,
    },
    OnChat {
        from_id: Option<String>,
        message: Option<Json>,
        group: i32,
    },
    OnServerMessage {
        message_type: i32,
        message: Option<Json>,
    },
    CustomPackage {
        target: i32,
        id: Option<Vec<Option<String>>>,
        package: Option<Json>,
    },
    OnCustomPackage {
        from_id: Option<String>,
        package: Option<Json>,
    },
    OnUserUpdate {
        update_reason: i32,
        user_info: Option<UserInfo>,
    },
    UserProfileUpdateReq {
        nick_name: Option<String>,
    },
}

impl Packet {
    /// `[JsonObject("id")]`의 id.
    pub fn type_id(&self) -> &'static str {
        match self {
            Self::Heartbeat => "0",
            Self::CryptReq { .. } => "1",
            Self::CryptResp { .. } => "2",
            Self::LoginReq { .. } => "3",
            Self::LoginResp { .. } => "4",
            Self::GetServerInfoReq => "5",
            Self::GetServerInfoResp { .. } => "6",
            Self::GetAllUsersReq => "7",
            Self::GetAllUsersResp { .. } => "8",
            Self::SendChat { .. } => "9",
            Self::OnChat { .. } => "10",
            Self::OnServerMessage { .. } => "11",
            Self::CustomPackage { .. } => "12",
            Self::OnCustomPackage { .. } => "13",
            Self::OnUserUpdate { .. } => "14",
            Self::UserProfileUpdateReq { .. } => "15",
        }
    }

    pub fn type_name(&self) -> &'static str {
        contract_by_id(self.type_id())
            .map(|item| item.name)
            .unwrap_or("")
    }

    pub fn type_full_name(&self) -> &'static str {
        contract_by_id(self.type_id())
            .map(|item| item.full_name)
            .unwrap_or("")
    }

    /// 본문 JSON. Newtonsoft의 프로퍼티 순서를 그대로 따른다.
    pub fn json(&self) -> String {
        self.to_json_value().to_json_string()
    }

    pub fn to_json_value(&self) -> Json {
        let mut entries: Vec<(String, Json)> =
            vec![("$type".to_string(), Json::string(self.type_id()))];
        match self {
            Self::Heartbeat | Self::GetServerInfoReq | Self::GetAllUsersReq => {}
            Self::CryptReq { exponent, modulus } => {
                entries.push(("Exponent".into(), option_bytes(exponent)));
                entries.push(("Modulus".into(), option_bytes(modulus)));
            }
            Self::CryptResp {
                key_encrypted_s2c,
                key_encrypted_c2s,
            } => {
                entries.push(("KeyEncryptedS2C".into(), option_bytes(key_encrypted_s2c)));
                entries.push(("KeyEncryptedC2S".into(), option_bytes(key_encrypted_c2s)));
            }
            Self::LoginReq { wc_id, nick_name } => {
                entries.push(("WcID".into(), option_string(wc_id)));
                entries.push(("NickName".into(), option_string(nick_name)));
            }
            Self::LoginResp { session_id } => {
                entries.push(("SessionID".into(), option_string(session_id)));
            }
            Self::GetServerInfoResp {
                version,
                start_time_utc,
                current_time_utc,
                user_count,
            } => {
                entries.push(("Version".into(), option_string(version)));
                entries.push(("StartTimeUTC".into(), Json::string(start_time_utc)));
                entries.push(("CurrentTimeUTC".into(), Json::string(current_time_utc)));
                entries.push(("UserCount".into(), Json::int(i64::from(*user_count))));
            }
            Self::GetAllUsersResp { users } => {
                let users = match users {
                    Some(users) => Json::Array(users.iter().map(UserInfo::to_json_value).collect()),
                    None => Json::Null,
                };
                entries.push(("Users".into(), users));
            }
            Self::SendChat { message, group } => {
                entries.push(("Message".into(), option_json(message)));
                entries.push(("Group".into(), Json::int(i64::from(*group))));
            }
            Self::OnChat {
                from_id,
                message,
                group,
            } => {
                entries.push(("FromID".into(), option_string(from_id)));
                entries.push(("Message".into(), option_json(message)));
                entries.push(("Group".into(), Json::int(i64::from(*group))));
            }
            Self::OnServerMessage {
                message_type,
                message,
            } => {
                entries.push(("Type".into(), Json::int(i64::from(*message_type))));
                entries.push(("Message".into(), option_json(message)));
            }
            Self::CustomPackage {
                target,
                id,
                package,
            } => {
                entries.push(("Target".into(), Json::int(i64::from(*target))));
                entries.push((
                    "ID".into(),
                    match id {
                        Some(id) => Json::Array(
                            id.iter()
                                .map(|item| match item {
                                    Some(text) => Json::string(text),
                                    None => Json::Null,
                                })
                                .collect(),
                        ),
                        None => Json::Null,
                    },
                ));
                entries.push(("Package".into(), option_json(package)));
            }
            Self::OnCustomPackage { from_id, package } => {
                entries.push(("FromID".into(), option_string(from_id)));
                entries.push(("Package".into(), option_json(package)));
            }
            Self::OnUserUpdate {
                update_reason,
                user_info,
            } => {
                entries.push(("UpdateReason".into(), Json::int(i64::from(*update_reason))));
                entries.push((
                    "UserInfo".into(),
                    match user_info {
                        Some(info) => info.to_json_value(),
                        None => Json::Null,
                    },
                ));
            }
            Self::UserProfileUpdateReq { nick_name } => {
                entries.push(("NickName".into(), option_string(nick_name)));
            }
        }
        Json::Object(entries)
    }

    /// `EncodePack` — uint16 LE 길이 + UTF-8 JSON.
    pub fn encode(&self) -> Option<Vec<u8>> {
        encode_frame(self.json().as_bytes())
    }

    /// 원본 `WcClient.DecodePack`의 타입 경로. `$type` id로 계약을 고르고
    /// Newtonsoft와 같은 필드 순서/타입으로 읽는다.
    pub fn from_json(text: &str) -> Result<Self, ContractError> {
        let value = Json::parse(text)?;
        let object = value
            .as_object()
            .ok_or_else(|| ContractError("packet must be a JSON object".into()))?;
        let id = match find(object, "$type") {
            Some(Json::String(id)) => id.as_str(),
            _ => return Err(ContractError("missing $type".into())),
        };
        match id {
            "0" => Ok(Self::Heartbeat),
            "1" => Ok(Self::CryptReq {
                exponent: optional_bytes(object, "Exponent")?,
                modulus: optional_bytes(object, "Modulus")?,
            }),
            "2" => Ok(Self::CryptResp {
                key_encrypted_s2c: optional_bytes(object, "KeyEncryptedS2C")?,
                key_encrypted_c2s: optional_bytes(object, "KeyEncryptedC2S")?,
            }),
            "3" => Ok(Self::LoginReq {
                wc_id: optional_string_field(object, "WcID")?,
                nick_name: optional_string_field(object, "NickName")?,
            }),
            "4" => Ok(Self::LoginResp {
                session_id: optional_string_field(object, "SessionID")?,
            }),
            "5" => Ok(Self::GetServerInfoReq),
            "6" => Ok(Self::GetServerInfoResp {
                version: optional_string_field(object, "Version")?,
                start_time_utc: required_string(object, "StartTimeUTC")?,
                current_time_utc: required_string(object, "CurrentTimeUTC")?,
                user_count: i32_or_zero(object, "UserCount")?,
            }),
            "7" => Ok(Self::GetAllUsersReq),
            "8" => Ok(Self::GetAllUsersResp {
                users: optional_users(object, "Users")?,
            }),
            "9" => Ok(Self::SendChat {
                message: optional_json(object, "Message"),
                group: i32_or_zero(object, "Group")?,
            }),
            "10" => Ok(Self::OnChat {
                from_id: optional_string_field(object, "FromID")?,
                message: optional_json(object, "Message"),
                group: i32_or_zero(object, "Group")?,
            }),
            "11" => Ok(Self::OnServerMessage {
                message_type: i32_or_zero(object, "Type")?,
                message: optional_json(object, "Message"),
            }),
            "12" => Ok(Self::CustomPackage {
                target: i32_or_zero(object, "Target")?,
                id: optional_id_array(object, "ID")?,
                package: optional_json(object, "Package"),
            }),
            "13" => Ok(Self::OnCustomPackage {
                from_id: optional_string_field(object, "FromID")?,
                package: optional_json(object, "Package"),
            }),
            "14" => Ok(Self::OnUserUpdate {
                update_reason: i32_or_zero(object, "UpdateReason")?,
                user_info: match find(object, "UserInfo") {
                    Some(Json::Null) | None => None,
                    Some(value) => Some(UserInfo::from_json_value(value)?),
                },
            }),
            "15" => Ok(Self::UserProfileUpdateReq {
                nick_name: optional_string_field(object, "NickName")?,
            }),
            other => Err(ContractError(format!("unknown $type {other}"))),
        }
    }
}

fn option_bytes(value: &Option<Vec<u8>>) -> Json {
    match value {
        Some(data) => Json::string(base64::encode(data)),
        None => Json::Null,
    }
}

fn option_json(value: &Option<Json>) -> Json {
    value.clone().unwrap_or(Json::Null)
}

fn optional_bytes(object: &[(String, Json)], key: &str) -> Result<Option<Vec<u8>>, ContractError> {
    match find(object, key) {
        Some(Json::String(text)) => base64::decode(text)
            .map(Some)
            .ok_or_else(|| ContractError(format!("{key} is not valid base64"))),
        // 원본 컨버터는 문자열이 아닌 값을 null로 읽는다.
        Some(Json::Null) | None | Some(_) => Ok(None),
    }
}

fn optional_string_field(
    object: &[(String, Json)],
    key: &str,
) -> Result<Option<String>, ContractError> {
    crate::contracts::optional_string(object, key)
}

fn optional_json(object: &[(String, Json)], key: &str) -> Option<Json> {
    match find(object, key) {
        Some(Json::Null) | None => None,
        Some(value) => Some(value.clone()),
    }
}

fn i32_or_zero(object: &[(String, Json)], key: &str) -> Result<i32, ContractError> {
    match find(object, key) {
        Some(Json::Null) | None => Ok(0),
        _ => required_i32(object, key),
    }
}

fn optional_users(
    object: &[(String, Json)],
    key: &str,
) -> Result<Option<Vec<UserInfo>>, ContractError> {
    match find(object, key) {
        Some(Json::Null) | None => Ok(None),
        Some(Json::Array(items)) => items
            .iter()
            .map(UserInfo::from_json_value)
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(ContractError(format!("{key} must be an array"))),
    }
}

fn optional_id_array(
    object: &[(String, Json)],
    key: &str,
) -> Result<Option<Vec<Option<String>>>, ContractError> {
    match find(object, key) {
        Some(Json::Null) | None => Ok(None),
        Some(Json::Array(items)) => items
            .iter()
            .map(|item| match item {
                Json::Null => Ok(None),
                Json::String(text) => Ok(Some(text.clone())),
                _ => Err(ContractError(format!("{key} must contain strings"))),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(ContractError(format!("{key} must be an array"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::CONTRACT_TYPES;

    #[test]
    fn every_contract_has_stable_type_id() {
        let names = [
            (Packet::Heartbeat, "0"),
            (Packet::GetServerInfoReq, "5"),
            (Packet::GetAllUsersReq, "7"),
            (
                Packet::SendChat {
                    message: None,
                    group: 0,
                },
                "9",
            ),
            (Packet::UserProfileUpdateReq { nick_name: None }, "15"),
        ];
        for (packet, id) in names {
            assert_eq!(packet.type_id(), id);
        }
        assert_eq!(CONTRACT_TYPES.len(), 17);
    }

    #[test]
    fn heartbeat_frame() {
        let frame = Packet::Heartbeat.encode().unwrap();
        assert_eq!(frame, b"\x0d\x00{\"$type\":\"0\"}");
    }

    #[test]
    fn null_fields_stay_null() {
        let packet = Packet::LoginReq {
            wc_id: None,
            nick_name: None,
        };
        assert_eq!(
            packet.json(),
            r#"{"$type":"3","WcID":null,"NickName":null}"#
        );
        assert_eq!(Packet::from_json(&packet.json()).unwrap(), packet);
    }
}
