//! 로컬 루프백으로 프레이밍/RC4/로그인 상태 머신을 검증한다.

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::thread;
use wz_network::pack::Packet;
use wz_network::session::{read_frame, write_frame, ClientSession, ClientState};
use wz_network::Rc4;

fn b64(data: &[u8]) -> String {
    // 테스트용 간단 인코더 (RFC4648)
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[test]
fn handshake_and_login_over_tcp() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut read = None;
        let mut write = None;
        let req = read_frame(&mut stream, &mut read).unwrap().unwrap();
        assert!(String::from_utf8_lossy(&req).contains("\"$type\":\"1\""));
        let resp = format!(
            "{{\"$type\":\"2\",\"KeyEncryptedS2C\":\"{}\",\"KeyEncryptedC2S\":\"{}\"}}",
            b64(b"s2c-key"),
            b64(b"c2s-key")
        );
        write_frame(&mut stream, &mut write, resp.as_bytes()).unwrap();
        read = Rc4::new(b"c2s-key");
        write = Rc4::new(b"s2c-key");
        let login = read_frame(&mut stream, &mut read).unwrap().unwrap();
        let text = String::from_utf8_lossy(&login).to_string();
        assert!(text.contains("\"$type\":\"3\""));
        assert!(text.contains("\"WcID\":\"wc-01\""));
        let login_resp = br#"{"$type":"4","SessionID":"sess-42"}"#;
        write_frame(&mut stream, &mut write, login_resp).unwrap();
        stream.flush().unwrap();
        text
    });

    let stream = TcpStream::connect(addr).unwrap();
    let mut client = ClientSession::new(stream);
    assert_eq!(client.state, ClientState::Connected);

    client.send_crypt_req(&[1, 0, 1], &[9, 9]).unwrap();
    assert_eq!(client.state, ClientState::CryptoRequested);

    let body = client.recv_packet().unwrap().unwrap();
    let identity = |data: &[u8]| Some(data.to_vec());
    assert!(client.handle_crypt_resp(&body, &identity).unwrap());
    assert_eq!(client.state, ClientState::Ready);
    assert_eq!(client.server_key.as_deref(), Some(&b"s2c-key"[..]));
    assert_eq!(client.client_key.as_deref(), Some(&b"c2s-key"[..]));

    client.send_login("wc-01", "테스터").unwrap();
    assert_eq!(client.state, ClientState::LoginSent);
    let body = client.recv_packet().unwrap().unwrap();
    assert!(client.handle_login_resp(&body));
    assert_eq!(client.state, ClientState::LoggedIn);

    let seen = server.join().unwrap();
    assert!(seen.contains("\"NickName\":\"테스터\""));
}

#[test]
fn packet_codec_type_ids_are_stable() {
    assert!(Packet::Heartbeat.json().contains("\"$type\":\"0\""));
    assert!(Packet::LoginReq {
        wc_id: Some("a".into()),
        nick_name: Some("b".into())
    }
    .json()
    .contains("\"$type\":\"3\""));
}

#[test]
fn contracts_round_trip_over_tcp() {
    use wz_network::contracts::{Json, UserInfo};

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let user = |sid: &str, nick: &str| UserInfo {
        client_type: 1,
        sid: Some(sid.into()),
        uid: Some(format!("uid-{sid}")),
        nick_name: Some(nick.into()),
        login_time_utc: "2024-01-02T03:04:05Z".into(),
    };

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut read = None;
        let mut write = None;

        let login = read_frame(&mut stream, &mut read).unwrap().unwrap();
        let login = Packet::from_json(&String::from_utf8_lossy(&login)).unwrap();
        assert_eq!(
            login,
            Packet::LoginReq {
                wc_id: Some("wc-01".into()),
                nick_name: Some("테스터".into()),
            }
        );
        write_frame(
            &mut stream,
            &mut write,
            br#"{"$type":"4","SessionID":"sess-42"}"#,
        )
        .unwrap();

        // 클라이언트 → 서버 계약 5종.
        for expected in [
            Packet::GetAllUsersReq,
            Packet::GetServerInfoReq,
            Packet::SendChat {
                message: Some(Json::string("안녕")),
                group: 0,
            },
            Packet::UserProfileUpdateReq {
                nick_name: Some("새이름".into()),
            },
            Packet::CustomPackage {
                target: 4,
                id: Some(vec![Some("uid-sid-01".into())]),
                package: Some(Json::parse(r#"{"kind":"ping"}"#).unwrap()),
            },
        ] {
            let body = read_frame(&mut stream, &mut read).unwrap().unwrap();
            let packet = Packet::from_json(&String::from_utf8_lossy(&body)).unwrap();
            assert_eq!(packet, expected);
            let reply = match packet {
                Packet::GetAllUsersReq => Packet::GetAllUsersResp {
                    users: Some(vec![user("sid-01", "테스터"), user("sid-02", "둘째")]),
                },
                Packet::GetServerInfoReq => Packet::GetServerInfoResp {
                    version: Some("1.2.3".into()),
                    start_time_utc: "2024-01-02T03:04:05Z".into(),
                    current_time_utc: "2024-02-03T04:05:06.789Z".into(),
                    user_count: 2,
                },
                Packet::SendChat { message, .. } => Packet::OnChat {
                    from_id: Some("uid-sid-01".into()),
                    message,
                    group: 0,
                },
                Packet::UserProfileUpdateReq { nick_name } => Packet::OnUserUpdate {
                    update_reason: 0,
                    user_info: Some(UserInfo {
                        nick_name,
                        ..user("sid-01", "테스터")
                    }),
                },
                Packet::CustomPackage { package, .. } => Packet::OnCustomPackage {
                    from_id: Some("uid-sid-01".into()),
                    package,
                },
                other => panic!("unexpected packet {other:?}"),
            };
            write_frame(&mut stream, &mut write, reply.json().as_bytes()).unwrap();
        }

        // 서버 → 클라이언트 계약 2종 (요청 없이).
        for packet in [
            Packet::OnServerMessage {
                message_type: 1,
                message: Some(Json::string("점검 중")),
            },
            Packet::OnUserUpdate {
                update_reason: 2,
                user_info: Some(user("sid-02", "둘째")),
            },
        ] {
            write_frame(&mut stream, &mut write, packet.json().as_bytes()).unwrap();
        }
        stream.flush().unwrap();
    });

    let stream = TcpStream::connect(addr).unwrap();
    let mut client = ClientSession::new(stream);
    client.send_login("wc-01", "테스터").unwrap();
    let body = client.recv_packet().unwrap().unwrap();
    assert!(client.handle_login_resp(&body));
    assert_eq!(client.state, ClientState::LoggedIn);

    client.send_packet(&Packet::GetAllUsersReq).unwrap();
    let body = client.recv_packet().unwrap().unwrap();
    let users = Packet::from_json(&String::from_utf8_lossy(&body)).unwrap();
    match users {
        Packet::GetAllUsersResp { users: Some(users) } => {
            assert_eq!(users.len(), 2);
            assert_eq!(users[1].nick_name.as_deref(), Some("둘째"));
            assert_eq!(users[0].client_type, 1);
        }
        other => panic!("expected users, got {other:?}"),
    }

    client.send_packet(&Packet::GetServerInfoReq).unwrap();
    let body = client.recv_packet().unwrap().unwrap();
    let info = Packet::from_json(&String::from_utf8_lossy(&body)).unwrap();
    assert_eq!(
        info,
        Packet::GetServerInfoResp {
            version: Some("1.2.3".into()),
            start_time_utc: "2024-01-02T03:04:05Z".into(),
            current_time_utc: "2024-02-03T04:05:06.789Z".into(),
            user_count: 2,
        }
    );

    client
        .send_packet(&Packet::SendChat {
            message: Some(Json::string("안녕")),
            group: 0,
        })
        .unwrap();
    let body = client.recv_packet().unwrap().unwrap();
    let chat = Packet::from_json(&String::from_utf8_lossy(&body)).unwrap();
    assert_eq!(
        chat,
        Packet::OnChat {
            from_id: Some("uid-sid-01".into()),
            message: Some(Json::string("안녕")),
            group: 0,
        }
    );

    client
        .send_packet(&Packet::UserProfileUpdateReq {
            nick_name: Some("새이름".into()),
        })
        .unwrap();
    let body = client.recv_packet().unwrap().unwrap();
    let update = Packet::from_json(&String::from_utf8_lossy(&body)).unwrap();
    match update {
        Packet::OnUserUpdate {
            update_reason,
            user_info: Some(info),
        } => {
            assert_eq!(update_reason, 0);
            assert_eq!(info.nick_name.as_deref(), Some("새이름"));
        }
        other => panic!("expected user update, got {other:?}"),
    }

    client
        .send_packet(&Packet::CustomPackage {
            target: 4,
            id: Some(vec![Some("uid-sid-01".into())]),
            package: Some(Json::parse(r#"{"kind":"ping"}"#).unwrap()),
        })
        .unwrap();
    let body = client.recv_packet().unwrap().unwrap();
    let custom = Packet::from_json(&String::from_utf8_lossy(&body)).unwrap();
    assert_eq!(
        custom,
        Packet::OnCustomPackage {
            from_id: Some("uid-sid-01".into()),
            package: Some(Json::parse(r#"{"kind":"ping"}"#).unwrap()),
        }
    );

    let body = client.recv_packet().unwrap().unwrap();
    assert_eq!(
        Packet::from_json(&String::from_utf8_lossy(&body)).unwrap(),
        Packet::OnServerMessage {
            message_type: 1,
            message: Some(Json::string("점검 중")),
        }
    );

    let body = client.recv_packet().unwrap().unwrap();
    match Packet::from_json(&String::from_utf8_lossy(&body)).unwrap() {
        Packet::OnUserUpdate {
            update_reason,
            user_info: Some(info),
        } => {
            assert_eq!(update_reason, 2);
            assert_eq!(info.uid.as_deref(), Some("uid-sid-02"));
        }
        other => panic!("expected offline update, got {other:?}"),
    }

    server.join().unwrap();
}
