//! Network plugin panel (`WzComparerR2.Network` parity).

use wz_network::pack::Packet;
use wz_network::Rc4;

pub struct NetworkPanelState {
    pub host: String,
    pub port: String,
    pub nickname: String,
    pub message: String,
    pub status: String,
    pub log: Vec<String>,
}

impl Default for NetworkPanelState {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: "12100".into(),
            nickname: "WzUser".into(),
            message: "hello".into(),
            status: "대기 중".into(),
            log: Vec::new(),
        }
    }
}

pub fn show(ui: &mut egui::Ui, panel: &mut NetworkPanelState) {
    ui.horizontal(|ui| {
        ui.label("Host:");
        ui.text_edit_singleline(&mut panel.host);
        ui.label("Port:");
        ui.text_edit_singleline(&mut panel.port);
    });
    ui.horizontal(|ui| {
        ui.label("Nickname:");
        ui.text_edit_singleline(&mut panel.nickname);
        ui.label("Msg:");
        ui.text_edit_singleline(&mut panel.message);
        if ui.button("패킷 RC4 라운드트립 테스트").clicked() {
            let pkt = Packet::LoginReq {
                wc_id: Some(panel.nickname.clone()),
                nick_name: Some(panel.nickname.clone()),
            };
            if let Some(encoded) = pkt.encode() {
                let key = b"wcr2_test_key";
                if let (Some(mut enc), Some(mut dec)) = (Rc4::new(key), Rc4::new(key)) {
                    let cipher = enc.transform(&encoded);
                    let plain = dec.transform(&cipher);
                    let ok = plain == encoded;
                    panel.status = format!(
                        "{}:{} ({}) -> {} bytes, RC4 roundtrip={ok}",
                        panel.host,
                        panel.port,
                        panel.nickname,
                        encoded.len()
                    );
                    panel.log.push(panel.status.clone());
                }
            }
        }
    });
    ui.label(&panel.status);
    for line in panel.log.iter().rev().take(5) {
        ui.label(line);
    }
}
