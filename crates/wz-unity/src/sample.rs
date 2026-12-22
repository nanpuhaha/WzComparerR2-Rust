//! 다른 크레이트(wz-app·wz-cli)와 이 크레이트의 시험이 함께 쓰는 합성 Classic World 폴더.
//! 실제 게임 자산은 쓰지 않는다.

use std::path::Path;

/// `dir` 에 번들 하나짜리 Classic World 폴더를 만든다.
///
/// - `Character/00002000.img`: WZJS(`stand/0`·`walk/0` 캔버스, `info` = 7)
/// - KR 스프라이트시트(WZSS, 2x2 RGBA32 페이지, 1x2 프레임 두 개)
/// - `Sound/Bgm00.img` 의 `GoPicnic`·`Field/Wind`(같은 AudioClip, 2채널 44.1kHz 1.5초, 자원 노드
///   `CAB-1.resource` 의 FSB5)
/// - `Etc/Data` TextAsset(`{}`)
///
/// # Errors
///
/// 폴더나 파일을 쓰지 못하면.
pub fn write_classic_dir(dir: &Path) -> std::io::Result<()> {
    write_classic_dir_with(dir, false)
}

/// [`write_classic_dir`] 과 같되, `text_sheet` 이면 WZSS 색인을 TextAsset(49)로 담는다.
///
/// # Errors
///
/// 폴더나 파일을 쓰지 못하면.
pub fn write_classic_dir_with(dir: &Path, text_sheet: bool) -> std::io::Result<()> {
    use crate::bundle::testing::{build as bundle, NodeSpec};
    use crate::objects::testing::{texture, W};
    use crate::serialized::testing::{build as serialized, ObjSpec};
    use crate::spritesheet::WzssRect;
    use crate::texture::FORMAT_RGBA32;
    use crate::wzjs::testing::{build as wzjs, dir as wzdir, leaf};
    use crate::wzjs::WzjsValue;

    fn mono(payload: &[u8]) -> Vec<u8> {
        let mut w = W::default();
        w.pptr(0, 0)
            .u8(1)
            .align()
            .pptr(0, 0)
            .string("x")
            .bytes(payload);
        w.0
    }
    let tree = wzjs(&wzdir(
        "00002000.img",
        vec![
            wzdir("stand", vec![leaf("0", WzjsValue::Canvas)]),
            wzdir("walk", vec![leaf("0", WzjsValue::Canvas)]),
            leaf("info", WzjsValue::Int(7)),
        ],
    ));
    let r = |x, y| WzssRect {
        x,
        y,
        width: 1,
        height: 2,
    };
    let sheet = crate::classic::wzss::testing::build(
        "Character/00002000.img",
        &[("stand/0", r(0, 0)), ("walk/0", r(1, 0))],
        &[],
    );
    // 2x2, 행은 Unity 순서(아래 행 먼저). 왼쪽 열 = 빨강(아래)·초록(위).
    let pixels: Vec<u8> = [
        [255, 0, 0, 255],
        [0, 0, 255, 255],
        [0, 255, 0, 255],
        [255, 255, 255, 255],
    ]
    .concat();
    // 소리 자원: Vorbis 패킷 세 개짜리 FSB5(재생할 수는 없지만 Ogg 로 다시 쌀 수 있다).
    let fsb = crate::audio::testing::fsb(
        crate::audio::testing::any_setup_crc(),
        &[vec![0; 8], vec![2; 8], vec![4; 8]],
        1000,
    );
    let mut clip = W::default();
    clip.string("GoPicnic")
        .i32(0)
        .i32(2)
        .i32(44100)
        .i32(16)
        .f32(1.5)
        .u8(0)
        .u8(0)
        .u8(0)
        .align()
        .i32(0)
        .u8(0)
        .u8(0)
        .align()
        .string("archive:/CAB-1/CAB-1.resource")
        .u64(0)
        .u64(fsb.len() as u64)
        .i32(2);

    let container = [
        ("Assets/WzAssets/Json/Character/00002000.img.wzjson", 2),
        (
            "Assets/WzAssets/SpriteSheet/KR/Character/00002000.img.wzspritesheet",
            3,
        ),
        (
            "Assets/WzAssets/SpriteSheet/KR/Character/00002000.img_0.png",
            4,
        ),
        ("Assets/WzAssets/Sound/KR/Sound/Bgm00.img/GoPicnic.mp3", 5),
        // 이름에 `/` 가 든 조각(같은 AudioClip).
        ("Assets/WzAssets/Sound/KR/Sound/Bgm00.img/Field/Wind.mp3", 5),
        ("Assets/WzAssets/Json/Etc/Data.json", 6),
    ];
    let mut ab = W::default();
    ab.string("data").i32(0).i32(container.len() as i32);
    for (path, id) in container {
        ab.string(path).i32(0).i32(1).pptr(0, id);
    }
    let mut text = W::default();
    text.string("Data").u32(2).bytes(b"{}");
    let file = serialized(
        &[
            ObjSpec {
                path_id: 1,
                class_id: 142,
                data: ab.0,
            },
            ObjSpec {
                path_id: 2,
                class_id: 114,
                data: mono(&tree),
            },
            ObjSpec {
                path_id: 3,
                class_id: if text_sheet { 49 } else { 114 },
                data: if text_sheet {
                    let mut t = W::default();
                    t.string("sheet").u32(sheet.len() as u32).bytes(&sheet);
                    t.0
                } else {
                    mono(&sheet)
                },
            },
            ObjSpec {
                path_id: 4,
                class_id: 28,
                data: texture("p0", 2, 2, FORMAT_RGBA32, Some(&pixels), None),
            },
            ObjSpec {
                path_id: 5,
                class_id: 83,
                data: clip.0,
            },
            ObjSpec {
                path_id: 6,
                class_id: 49,
                data: text.0,
            },
        ],
        false,
        &[],
    );
    let bytes = bundle(
        &[
            NodeSpec {
                name: "CAB-1",
                flags: 4,
                data: &file,
            },
            NodeSpec {
                name: "CAB-1.resource",
                flags: 0,
                data: &fsb,
            },
        ],
        256,
        true,
        false,
    );
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("spritesheet_kr.bundle"), &bytes)
}
