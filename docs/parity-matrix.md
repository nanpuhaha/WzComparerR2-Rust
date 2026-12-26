# 원본 WzComparerR2 기능 패리티 매트릭스 (#43)

원본(KMS 포크 `seotbeo/WzComparerR2`, 솔루션 `WzComparerR2.sln`)의 기능을 **사용자가 쓰는 단위**로 나눠,
이 저장소에서 어디까지 옮겼는지 적는다. 파일·LOC 단위 감사는 [`csharp-coverage.md`](csharp-coverage.md),
툴팁 속성별 대조 결과는 [`parity-inventory.md`](parity-inventory.md)에 있다.

상태:

- **구현됨**: 원본과 같은 입력에 같은 결과를 내고, 근거(시험·대조)가 있다.
- **부분**: 핵심은 있지만 빠진 기능이 있다. 빠진 것은 이슈로 연결한다.
- **미구현**: 대응 코드가 없다. 이슈로 연결한다.
- **의도적 제외**: 옮기지 않기로 했다. ADR로 연결한다.

근거의 시험 이름은 `crates/<크레이트>/tests/<파일>` 이다. "C# 대조"는 원본 DLL을 실행한 결과(하네스 fixture)와
비교하는 시험이다. 실데이터 확인은 Windows 환경에서 한다(게임 데이터는 저장소에 없다, ADR-0004).

## 파일 열기

| 기능 | 원본 | Rust | 상태 | 근거 / 연결 |
|---|---|---|---|---|
| WZ 열기(PKG1·PKG2, KMST 버전 감지·`hashVersion` 탐색) | `WzLib/Wz_File`·`Wz_Header`·`WzVersionVerifier` | `wz-core::{detect,detect_version,dirtree,archive}` / `wz detect`·`tree`, `archive.detect`·`archive.tree` | 구현됨 | `wz-core` 단위 시험, 차분 오라클 `tree`·`image` op(`scripts/differential.sh`), #103 퍼징 |
| 분할 WZ(`_000`)·데이터 루트 가상 경로 | `Wz_Structure` | `wz-app` 작업 공간(`workspace.rs`) | 구현됨 | `crates/wz-app/tests/workspace.rs` |
| MS 팩(`Data/Packs/*.ms`, v1·v2) | `Compatibility/Ms_File*`·`Ms_ImageV2` | `wz-core::ms`·`wz-core::packs`, `wz-app` 작업 공간이 데이터 루트의 `Packs` 를 루트에 합침(같은 이미지는 팩이 이김) | 부분 | 합성 왕복 시험, `crates/wz-app/tests/packs.rs`(같은 이미지를 WZ 배치와 비교). 실측 nonce 검증 #27 |
| Img 단독 열기 | `MainForm.openImg` | `WzArchive::open_img`(확장자 `.img` 면 `open` 이 고른다), 작업 공간의 폴더 안 `.img` 파일·`.img` 루트, `wz tree`·`export-png` 등, GUI 열기 대화상자 | 구현됨 | `crates/wz-app/tests/workspace.rs`·`crates/wz-cli/tests/export_cli.rs`(같은 본문을 WZ 팩 안과 비교). 실데이터 확인은 Windows |
| Unity 폴더 열기 | `WzComparerR2.UnityLib` | `wz-unity`(UnityFS 번들·Addressable Shield·SerializedFile 까지) | 부분 | #105 를 #148~#152 로 나눔. #148: UnityFS v8(raw·LZ4, blocksInfo 앞·끝, 0x200 정렬), Addressable Shield(SHA-256 검증·AES-256-CBC), SerializedFile v22 표. #149: Texture2D·Sprite·SpriteAtlas·TextAsset·AudioClip·MonoScript·MonoBehaviour·AssetBundle 파서, 픽셀 풀기(Alpha8·RGB24·RGBA32·ARGB32·BGRA32·DXT5, `.resS` 스트림), 스프라이트시트 에셋. #150: WZJS(버전 4~6) 를 노드 트리로(값 형식 전부, 자식 순서·부모 검사, 에셋 경로 → WZ 종류). #151: Classic 카탈로그(번들 폴더 찾기·논리 경로·소리 묶음·프리팹·스프라이트시트/셋 색인), `ClassicSource`(WZJS 트리 캐시·TextAsset·소리 메타데이터·폴더 목록), 그림(WZSS·SpriteSheet asset·spriteset, 지역판·UOL 프레임 추정), 클라이언트 이름·버전, 연산 `unity.info`·`unity.list`·`unity.dump`·`unity.image`(CLI `wz unity-*`, MCP), GUI "Unity 폴더 열기" 패널. #152: FSB5→Ogg(`unity.sound`, `wz unity-sound --out`, GUI "Ogg 저장"). Unity 패널 안에서 소리를 바로 재생하지는 못한다(원본은 뷰어에서 재생, Ogg 내보내기만 지원). #170: 원본 `WzjsNodeBuilder` 의 열쇠 밖 마디 — `_Prefab/<경로>.prefab`(GameObject·`_Components`·`_Children`, `UnityPrefabNodeInfo` 설명 줄, MonoBehaviour 가 가리키는 Sprite·Texture2D), `_Prefab/_Texture2D`, `<분류>/_SpriteSheet`(지역/페이지), `<분류>/_SpriteSet`(텍스처 페이지)를 `unity.list`·`unity.image`·GUI 패널에서. #171: 가상 경로 연산(`node.list`·`node.get`·`node.search`·`node.query`·`canvas.export_png`·`node.export_xml`·`sound.export`, CLI `wz call`·MCP)이 Classic World 폴더를 데이터 루트로 받는다(폴더 → 디렉터리, WZJS·소리 묶음·프리팹 → 이미지, 그 안 → 속성, TextAsset 은 펼치지 않는 이미지). 소리 조각은 Ogg Vorbis 로, XML 은 캔버스 픽셀 없이(`include_png` 는 `unsupported_format`) 내보낸다. 툴팁·캐릭터·말풍선·문자열·Spine·애니메이션 등 WZ 에서만 되는 연산은 경로를 풀기 전에 `unsupported_format`. 처음 색인하는 동안에도 취소를 본다. #173: `map.render`·`map.minimap`·몬스터·NPC·맵 모델이 Classic World 폴더의 WZJS 이미지를 WZ 이미지처럼 읽고(그림은 스프라이트시트), 미니맵 아이콘은 `Map/MapHelper.img/minimap` 이 없으면 원본 `UIMiniMap3` 처럼 `_Prefab/UI/UIMiniMap.prefab/UIMiniMap/_Components/1` 에서 읽는다. 스프라이트셋에만 있는 그림 마디(원본 `image.AddSprite`)는 아직 트리에 붙이지 않는다. #172: GUI 에서 Unity 폴더를 열면 메인 트리에 `Base (Classic World: …)` 줄로도 붙고(원본 메인 창의 `Base` 노드), 그 아래는 가상 경로 연산으로 펼친다. 줄을 고르면 Unity 패널이 그 마디를 열어 미리보기·지역판·PNG·Ogg 저장을 맡는다. 트리 필터와 검색 패널은 접힌 가지 아래 이미지·소리 묶음도 찾고, 값 마디는 상세 영역에 값을 보인다. HTML 보고서는 #174. 실데이터 확인은 Windows |
| `.patch` 확인·적용 | `Patcher/*`, `FrmPatcher` | `wz-core::patch` / `wz patch`, GUI 패처 패널 | 구현됨 | `wz-core::patch` 시험, #103 퍼징 |

## 뷰어

| 기능 | 원본 | Rust | 상태 | 근거 / 연결 |
|---|---|---|---|---|
| 노드 트리·값 보기 | `MainForm`(advTree) | `node.list`·`node.get`, `wz image`, GUI 트리·인스펙터 | 구현됨 | `crates/wz-app/tests/p0_ops.rs` |
| 메인 창 트리 탐색(중첩 디렉터리·속성 노드, 이동 취소·다시 이동, 모두·같은 단계·같은 종류 펼치기/접기, 전체 경로 복사) | `MainForm.tsmi2*`, `HistoryList` | `wz-gui` 트리 패널, `wz-db::tree_nav` | 구현됨 | `tree_nav` 단위 시험, `wz-gui` `nav_tests`. 펼치기는 읽어 둔 노드만 |
| 여러 WZ 파일 함께 열기·모두 닫기 | `MainForm` 열기(여러 파일)·`tsmi1CloseAll` | `wz-gui` 트리 패널 파일 목록(`AppState::parked`) | 구현됨 | `open_files_tests`. 원본은 파일마다 트리 루트를 두고, egui 판은 파일 목록에서 골라 그 파일의 트리를 보인다(고른 노드·펼침·기록은 파일마다 남는다) |
| 검색(트리 이름·문자열 표, 포함·정확히·정규식), 문자열 결과에서 객체 노드로 이동 | `MainForm.searchAdvTree`·`searchStringLinker`·`detectObjPathByStringPath`·`listViewExStringFind` | `wz-gui` 검색 패널(`panels/query.rs`), `wz-db::tree_nav::object_paths_for_string` | 부분 | `tree_nav` 시험, `wz-gui` `query`·`nav_tests`. 업적 표·`이름,값` 검색(`searchAdvTreeEx`)·전체 경로 검색은 아직 |
| 메인 창 조작(여러 WZ, 검색 결과 탭, 미리보기 자동 경로) | `MainForm` | GUI: 여러 파일 열기·전환·닫기, 검색 패널, KMST1125 `Base.wz` 를 열면 `Data/Packs` 의 `.ms`·`.mn` 도 이어서 열기 | 부분 | #109. `.mn` 실데이터 확인은 Windows |
| 노드·문자열 검색, 질의 | `SearchWzNode`·`SearchString` | `node.search`·`node.query`, `wz query`, GUI 질의 패널 | 구현됨 | `crates/wz-app/tests/query_ops.rs` |
| PNG·UOL 링크 따라가기(`source`·`_inlink`·`_outlink`) | `GetLinkedSourceNode` | `wz_app::ops::CanvasPixels` | 구현됨 | `crates/wz-app/tests/canvas_link_ops.rs`(#52) |
| PNG·오디오 내보내기 | `PNG, 오디오 파일 출력` | `canvas.export_png`·`canvas.export_anim`·`sound.export`, `wz export-png`·`export-anim`·`sound` | 구현됨 | `crates/wz-app/tests/export_ops.rs`, `crates/wz-app/tests/canvas_link_ops.rs`, `crates/wz-cli/tests/export_cli.rs` |
| XML 내보내기 | `XML로 내보내기` | `node.export_xml`, `wz export-xml` | 구현됨 | `export_ops.rs` |
| 사운드 재생 | `SoundPlayer/*` | `wz-gui::sound_player` | 구현됨 | `csharp-coverage.md` WzComparerR2 표 |
| 애니메이션 미리보기·GIF/APNG 내보내기 | `FrmGifMaker`, `AnimateEncoderFactory`(BuildIn GIF·APNG) | `wz export-anim`, GUI 인스펙터 | 구현됨 | `export_ops.rs`, `wz-db::common_controls`(`common_controls_parity.rs`, C# 대조) |
| FFmpeg·인덱스 GIF 인코더, 잘라내기, 한 시점 캡처 | `FFmpegEncoder`·`IndexGifEncoder`, `FrmGifClipOptions`, `FrmGifSetting`(배경·모자이크) | `wz export-anim --format index-gif\|ffmpeg`, `--start-ms`·`--stop-ms`·`--clip`·`--size`·`--background`·`--capture-ms`·`--ffmpeg`·`--ffmpeg-args`·`--min-delay` | 구현됨 | `wz-image::anim_tools`, `export_cli.rs` (실데이터는 Windows 확인) |
| 애니메이션 오버레이(층 겹치기·사각형·원·다각형 범위) | `OverlayAnimator`·`OverlayOptions`, `AddOverlayLayer`·`AddHitboxOverlay`, `FrmOverlayRectOptions`·`FrmOverlayPolygonOptions`, `OverlayEditorControl` | `wz_image::overlay`(시간·변환·마스크·도형), `anim.overlay` 연산(MCP), `wz overlay <루트> <장면.json> --format apng|gif|frames` | 부분 | #134. 층 시작 시각·프레임 범위·이동·회전·크기·알파 그라데이션·색·Erase/Keep 마스크·범위(자동 범위 포함)·`GetGifTimeLine` 그대로. GUI "오버레이" 패널(층 목록·표시·순서·복사·지우기, 층 설정, 범위 층, 미리보기, APNG·GIF 저장)은 층마다 그 노드를 연 WZ 파일을 루트로 쓴다. 말풍선 반지는 `chat_balloon: true` 층(GUI "말풍선 반지를 층으로")으로 얹는다. 멀티프레임 층(`multi_frame`: 프레임 노드 0,1,… 중 한 애니메이션 이름, 원본 `MultiFrameAnimationData`)과 Spine 층(`spine`: 애니메이션·스킨, 33fps·최대 600프레임, `spine` 기능 빌드에서만), 아래 층과 합치기(원본 `BakeOverlayLayer`, 마스크 층은 안 합침, GUI "아래 층과 합치기"), 미리보기를 끌어 고른 층 옮기기(원본 `OverlayEditorControl`)는 #139. GPU·GDI+ 가장자리 값은 근사(ADR-0008). 실데이터 비교는 Windows |
| 설정 파일 | `Config/*`, `Setting.config` | `wz-config`, `wz config`, GUI 설정 패널 | 구현됨 | `crates/wz-config/tests/roundtrip.rs` |
| 옵션 창 | `FrmOptions`, `MainForm.sortWzNode`, `UpdateWzLoadingSettings` | GUI 도구 → 옵션 (실행 파일 옆 `Setting.config` 의 `WcR2` 일곱 값) | 부분 | #109. 열 때 정렬(`StrCmpLogicalW` 자연 정렬)·이미지 번호 정렬은 트리 디렉터리에 바로 반영, OpenAPI 키 가리기. WZ 인코딩·확장 파일 감지·IMG 검사·업데이트 확인은 저장만 하고 Rust 리더는 아직 쓰지 않는다 |
| StringLinker(문자열 표) | `StringLinker` | `wz-db::StringLinker`, `string.lookup` | 구현됨 | ADR-0006 |

## 비교

| 기능 | 원본 | Rust | 상태 | 근거 / 연결 |
|---|---|---|---|---|
| WZ 비교(트리 차이) | `Comparer/WzFileComparer` | `wz-diff`, `archive.diff`, `wz diff`, GUI 비교 패널 | 구현됨 | `crates/wz-diff/tests/diffdata_parity.rs`(C# 대조) |
| EasyComparer HTML 보고서 | `Comparer/EasyComparer` | `archive.easy_compare`, `wz easy-compare`(`--output-png`·`--output-added-img`·`--output-removed-img`·`--hash-png-file-name`·`--tooltips`·`--old-root`·`--new-root`), GUI 비교 패널 | 부분 | `crates/wz-diff/tests/easy_compare_parity.rs`(C# 참조 구현과 바이트 대조), `crates/wz-app/tests/easy_ops.rs`(PNG·MP3 이름·크기·상한). Base 분할 비교·`ResolvePngLink` 는 아직 없다. #174: `tooltips` 를 주면 바뀐 행에서 원본 `EasyComparer.TooltipRegex.cs` 정규식으로 스킬·아이템·장비·맵·몬스터·NPC·퀘스트·업적 ID 와 몬스터·스킬 꼬리표, 바뀐 동작을 모아 `tooltip_ids` 로 돌려준다(`crates/wz-diff/src/tooltip_ids.rs`). 나눈 파일(`String_000`)은 타입 이름으로 보고, 하위 폴더의 분할 팩(`Map1_000.wz`)은 쪽마다 위쪽 팩 폴더·타입 이름 폴더를 따라 논리 경로(`Map\Map\Map1\…`)를 붙인다. `old_root`·`new_root`(두 데이터 루트)를 함께 주면 원본 `SaveTooltips` 처럼 모은 ID 의 툴팁을 `<종류> 툴팁/<종류>_<ID><정보>_<변경|삭제|추가>.png` 로 낸다(옛 그림 왼쪽·새 그림 오른쪽, `crates/wz-app/src/ops/easy_tooltip_images.rs`). 데이터 루트·게임 폰트·`String` 은 비교 전에 확인하고, 설치 아이템의 다른 책 길이·이름 끝 공백·구형 `QuestInfo.img/<ID>` 도 찾으며, 스킬 그림엔 원본 비교처럼 동작 딜레이 줄(`[딜레이] 동작: ms`)을 적는다(딜레이 표는 쪽마다 한 번 읽는다). 구형 `QuestInfo.img` 퀘스트도 보상은 같은 루트의 `Quest/Act.img` 에서 찾는다. 장비는 `Character` 분류를 앞에서부터 보고, 깨진 분류가 있어도 다른 분류에서 찾으면 그린다(장비 ID 는 한 분류에만 있다). 바뀐 동작을 쓰는 스킬은 원본(`Skill` 만)과 달리 `Skill001`~`Skill003` 도 본다. 툴팁 폴더 링크는 `index.html` 과 그 비교의 타입 페이지 끝에 단다. 고른 종류의 ID 는 모두 `written`·`missing`·`unsupported`·`skipped`·`failed` 중 하나에 든다(고르지 않은 종류는 세지 않는다)(`crates/wz-app/tests/easy_tooltip_images.rs`). 그림은 `tooltip.image`·`item.tooltip_image` 와 같은 CPU 합성이라 원본 GDI+ 툴팁과 픽셀이 다르고, 바뀐 꼬리표 강조가 없으며(레벨별 `action` 식의 딜레이도 없다), NPC·업적은 렌더러가 없어 세기만 한다(`unsupported`). 원본은 `String` 비교 뒤에만 그리지만 여기서는 단일 타입 비교마다 그린다. 원본과 다르게 한 것(#205 리뷰): 같은 이름 형제(같은 폴더의 같은 이름 이미지, 이미지 안 같은 이름 마디)는 차례로 짝지어 둘째 것도 비교하고, 그 그림·소리 파일은 쪽 안에서 두 번째부터 `~1` 을 붙여 덮어쓰지 않는다(처음 것은 원본과 같은 이름). 대소문자나 유니코드 조합 방식(NFC·NFD)만 다른 파일 이름도 같은 이름으로 보아 `~1` 을 붙이고(OS 와 상관없이), 255 바이트를 넘는 그림·소리 파일 이름은 원본(Windows 의 그림만 해시)과 달리 OS 와 상관없이 md5 이름으로 쓴다(#208 리뷰). 인덱스·그림·소리 링크의 `#`·`&`·공백 등은 경로 조각으로 인코딩한다(원본은 그대로 두거나 공백을 `+` 로 바꿔 파일을 못 찾는다). 월드 아카이브·상점 가격 비교는 옮기지 않았다 |
| Unity 데이터 비교 | `EasyComparer.Unity`·`UnityFileComparer` | `wz-unity` `classic::compare`, 연산 `unity.compare`(CLI `wz unity-compare [--pixels]`, MCP), `unity.easy_compare`(CLI `wz unity-easy-compare --out [--pixels] [--output-added-img] [--output-removed-img] [--tooltips …] [--tooltip-language …]`, MCP) | 부분 | #152: 값·텍스트·소리 조각 메타데이터(채널·주파수·길이·자원 위치·크기, 오디오 본문은 비교하지 않음)·캔버스 지역판(또는 픽셀) 비교, 이미지당 마디 상한·취소. 바뀐 이미지 수는 끝까지 세지만 목록은 5,000개까지만 담고 넘치면 응답 맨 위 `truncated: true`. #174: 분류(`Character`·`Map`…·`_Prefab`)마다 WZ 와 같은 EasyComparer HTML 페이지(`index.html`·`style.css`), 값은 `UnityFileComparer` 처럼(캔버스 지역판 또는 픽셀, 프리팹 설명 줄, 소리 조각 메타데이터, `ResolvePngLink` 끔). 원본 `WzjsNodeBuilder` 처럼 WZJS·TextAsset 이미지 이름에 `.img` 를 붙이고(짝짓기는 원래 카탈로그 열쇠로 해 `Mob`·`Mob.img` 가 섞이지 않는다; 원본은 한 마디로 덮어쓴다), TextAsset 은 JSON 이면 `UnityJson.Populate` 처럼 속성 트리(`//` 주석 허용, 참·거짓은 1·0), 아니면 본문 한 마디로 비교한다(`wz-unity` `classic::json`). 툴팁 ID 는 원본 `CollectUnityTooltipIDs` 처럼 이미지 이름으로 거르지 않고 `String` 정규식 앞에 새·옛 쪽 언어 폴더(`GetUnityTooltipLanguage`)를 붙여 모은다. 바뀐 캔버스 PNG(`-OutputPng`)와 툴팁 그림은 아직 없다(WZ 툴팁 렌더러는 Unity 데이터를 읽지 못한다). 시트·셋·텍스처 마디는 이미지 쪽 캔버스로 비교해 보고서에 따로 넣지 않는다 |

## CharaSim

| 기능 | 원본 | Rust | 상태 | 근거 / 연결 |
|---|---|---|---|---|
| 모델(장비·아이템·스킬·몬스터·NPC·퀘스트·맵·레시피·세트·변신·패밀리어) | `Common/CharaSim/*` | `wz-avatar` 모델, `*.model` 연산, `wz *-model` | 구현됨 | `crates/wz-avatar/tests/*_models_parity.rs`(C# 대조) |
| 툴팁 텍스트(아이템·장비·스킬·몬스터·NPC·리액터·맵·퀘스트·업적·월드 아카이브·도움말·캐시 패키지) | `CharaSimControl/*TooltipRender*` | `item/mob/map/skill/quest.tooltip` 연산, `wz item-tooltip` 등 | 구현됨 | `parity-inventory.md`, `crates/wz-avatar/tests/*_parity.rs`·`crates/wz-db/tests/*_parity.rs` |
| 툴팁 이미지 | 같은 렌더러(GDI+) | `item.tooltip_image`(#99), `tooltip.image`(몬스터·맵·스킬·퀘스트·장비, #108) | 구현됨 | `crates/wz-app/tests/render_ops.rs`·`tooltip_image_ops.rs`. 픽셀은 ADR-0008 |
| 스킬 툴팁 일괄 내보내기 | `FrmSkillTooltipExport` | `wz skill-tooltip-export`, GUI 패널 | 구현됨 | `csharp-coverage.md` |
| 모든 툴팁 저장 | `MainForm` 메뉴 | `tooltip.image`(경로 1..=50개), `wz tooltip-images --out <폴더>` | 구현됨 | `crates/wz-cli/tests/tooltip_images_cli.rs`. 종류 하나·여러 경로로 받는다(메뉴의 종류별 전체 저장은 경로 목록을 넘기면 된다) |
| 아바타(부위 선택·위치·합성) | `AvatarCommon/*`, `Avatar/*` | `wz-avatar`, `avatar.render` 연산(#102, MCP `wz_avatar_render`·`wz avatar-render`), GUI 아바타 패널 | 구현됨 | `crates/wz-avatar/tests/chara_loader_parity.rs`(부위 로딩 C# 대조), `crates/wz-app/tests/render_ops.rs` 의 `avatar_render_*`(그리기 순서·프레임·합성). 픽셀은 ADR-0008 |
| 캐릭터 능력치·장비 규칙 | `CharaSim/Character*`·`CharaEquip` | `character.stats` 연산(MCP), `wz character`·`chara-equip`·`gear-upgrade` | 구현됨 | `crates/wz-avatar/tests/character_parity.rs`, `character_ops.rs`(연산과 `wz character --json` 이 같은 함수) |
| CharaSim 창(능력치·장비창·인벤토리) | `CharaSimControl/AfrmStat`·`AfrmEquip`·`AfrmItem` | GUI `CharaSim (장비 착용·능력치)` 패널(`wz-gui/src/panels/chara_sim.rs`): 아이템 ID·트리에서 고른 장비를 인벤토리에 넣고 착용·벗기, 능력치·세트 효과 표시. 원본 `Character` 처럼 한 걸음씩 바뀌어 조건 미달 장비는 착용된 채 `disable` | 구현됨 | #110. 원본 GUI 는 착용(`frmEquip_DragDrop`)이 비어 있어 여기서 `ChangeGear` 를 버튼으로 연다. 계산은 `character.stats` 와 같은 `wz-avatar::Character`(시험이 같은 장비로 숫자 비교). UI.wz 스킨·드래그는 옮기지 않음(ADR-0008) |
| 세트 아이템 정리(캐시 비우기) | `MainForm.buttonItemClearSetItems_Click` | 필요 없음 | 의도적 제외 | 세트 표를 계산할 때마다 새로 읽어 비울 캐시가 없다 |
| 말풍선 반지 합치기 | `PictureBoxEx.ShowChatBalloonRingOverlay`, `MultiFrameAnimationData.CreateFromNode` | `chat_balloon.ring` 연산(MCP), `wz chat-balloon-ring --format apng|gif|frames` | 부분 | #129. 원본 자리표·그리는 순서·`head`/`arrow` 대체·프레임 수 검사 그대로. 결과는 APNG·GIF·프레임 PNG, 오버레이 층으로도 얹는다(`anim.overlay` 의 `chat_balloon`, GUI 오버레이 패널). 실데이터 비교는 Windows |
| OpenAPI(캐릭터·아바타 코드) | `Common/OpenAPI/*` | `wz-openapi`, `wz open-api-fetch [--equip|--look]`·`avatar-unpack`, GUI 아바타 창 "넥슨 OpenAPI에서 불러오기" | 부분 | 오류 경로·해제는 C# 대조. `GetAvatarResult`(외형 코드 → `SetProperties` → AvatarForm Type1 코드)와 `GetAvatarResult2`(장비·캐시·뷰티)는 목 서버와 `openapi-live.yml`(저장소 비밀 키)로 확인. https 는 시스템 curl. Type2 코드는 `--equip --string <String.wz>`(`FindIDFromString`, 캐시 아이콘의 18자 코드는 앞 8자로 아이템 ID 를 푼다 — 원본은 예외, #145 실데이터, 같은 이름·성별이 여럿이면 원본은 읽은 순서, 여기서는 가장 작은 ID). GUI 는 같은 코드를 `LoadCode` 정규식(`wz_openapi::code::parse_load_code`)으로 풀어 장비 칸·몸·믹스를 채운다. 파츠별 프리즘(아이템·머리 ID 로, 동작 프레임에도)·사용자 원점 `co`·의자·Type1 무기 동작(stand/walk 손)은 적용. 남은 것: 무기 이펙트 프리즘, 탈것 스킬 `s<id>`, 귀 모양·표정 얼굴장식(이 창에 설정 자체가 없음) |

## 맵

| 기능 | 원본 | Rust | 상태 | 근거 / 연결 |
|---|---|---|---|---|
| 맵 데이터·카메라·좌표 계산 | `MapRender/MapData`·`Camera`·`MathHelper2` | `wz-db::{map,map_camera,map_math,...}` | 구현됨 | `crates/wz-db/tests/map_math_parity.rs`(C# 대조) |
| 몹·NPC 이동(행동 상태 기계) | `Patches2/BehaviorController` | `wz-db::behavior` | 구현됨 | `crates/wz-db/tests/behavior_parity.rs`(C# 대조) |
| 맵 장면 그리기(GUI) | `FrmMapRender2`(XNA) | `wz-gui` + `wz-render`(wgpu) | 부분 | 헤드리스 렌더 #101, Spine #111, 미니맵 프레임 #114 |
| 맵 장면 헤드리스 렌더(배경·오브젝트·타일) | `MapScene`·`GetDrawableItems`·`GetMeshBack` | `map.render` 연산(MCP `wz_map_render`·`wz map-render`), `wz_db::map_scene` | 부분 | `crates/wz-app/tests/map_ops.rs`·`wz-db` `map_scene` 시험(순서·origin·반전·배경 타일). 생명체·포털·반응체·파티클·스파인 배경은 아직 없음 |
| 미니맵·월드맵 | `MapRender/UI/*` | `wz-db::{map_ui,minimap_icons,minimap_panel,worldmap_panel}`, GUI 패널, `wz map-minimap`·`map.minimap` | 부분 | `crates/wz-db/tests/map_ui_parity.rs`, `minimap_ops.rs`. 미니맵 9-patch 프레임·마크·제목, 월드맵 창 배경(#114, 게임 폰트·egui 글꼴, 굵게 아님) |
| Spine 애니메이션 | `MapRender`·`Common` Spine | `wz-spine`, `spine.info`·`spine.render`, `wz spine-info`·`spine-render` | 부분 | `spine_ops.rs`. 짝짓기·버전 감지는 기본 빌드, 4.1 그리기는 `spine` 기능(공식 런타임 `rusty_spine` 0.7, 라이선스 `docs/spine.md`, 실데이터 4.1 989개·2.1 822개·4.2 0개). 2.1 그리기·GUI·맵 장면 Spine 은 아직(#111) |

## 기타 모듈

| 기능 | 원본 | Rust | 상태 | 근거 / 연결 |
|---|---|---|---|---|
| DB2(아이템·맵·몹·스킬·NPC 등 표, 아이콘 뷰어) | `WzComparerR2.DB2` | `wz db2*`, GUI 카탈로그 | 구현됨 | `csharp-coverage.md`(실데이터 행 수 대조), `crates/wz-db/tests/db2_bin_parity.rs` |
| Lua 콘솔 | `WzComparerR2.LuaConsole`(`FrmConsole`·`FrmLuaEditor`) | `wz-lua`, `wz lua-run`, GUI `LuaConsole (편집기·실행)` 패널: 칸 안 문법 색칠, 실행(F5)·중지(Shift+F5)·콘솔 초기화, 새로 만들기·열기·저장, 스크립트 폴더 기준 `require`, 한 줄 입력 | 구현됨 | `crates/wz-db/tests/luaeditor_parity.rs`, `wz-gui` `lua_console` 시험. 여러 탭·최근 문서 목록은 옮기지 않음(문서 하나) |
| 채팅(Network) | `WzComparerR2.Network` | `wz-network`, `wz net-*`, GUI 패널 | 부분 | 계약 JSON·프레임 C# 대조, 루프백. 실서버 #112 |
| 플러그인(.NET DLL 로드·리본 주입) | `WzComparerR2.PluginBase` | 탐색·메타데이터만(`wz plugin-files`·`plugin-metadata`) | 의도적 제외 | ADR-0008. `crates/wz-db/tests/plugin_metadata_parity.rs` |
| 업데이터(실행 파일 교체) | `WzComparerR2.Updater` | `wz updater-plan`(계획·검증) | 의도적 제외 | ADR-0008 |
| WinForms 셸(리본·빠른 실행·도킹·글꼴 선택) | `MainForm`(DevComponents) | `wz-gui`(egui) | 의도적 제외 | ADR-0008. 기능 차이는 #109 |
| GDI+ 픽셀 동등 | `CharaSimControl`, `MapRender/UI` | 게임 폰트 CPU 렌더 | 의도적 제외 | ADR-0008, `windows-capture.md` |

## 원본에 없는 표면

CLI(`wz`), MCP(`wz mcp`), 데몬(`wz daemon`)은 원본에 없다. 모두 `wz-app` 연산 레지스트리 하나를 쓴다
(ADR-0007, [`service-architecture.md`](service-architecture.md)).

## 자동 대조

| 영역 | 지금 | 연결 |
|---|---|---|
| 트리·이미지·통계·스킬 수식 | 차분 오라클 op `tree`·`image`·`stats`·`expr`(`differential-ci.yml`, ADR-0001) | — |
| 모델·툴팁 텍스트·맵 계산·행동 | C# 하네스 fixture 와 비교(`*_parity.rs`). CI 에서 C# 을 다시 돌리지는 않는다. 툴팁 텍스트는 fixture 에 남기고(오라클 `tooltip` 은 Advisory), fixture 재생성 검사를 더한다(`docs/oracle-spec.md` "자동 대조 확대 판단") | #120 |
| 비교 보고서(diff·EasyComparer) | C# 하네스 fixture 와 비교(`diffdata_parity.rs`·`easy_compare_parity.rs`). `diff` 는 배포본 DLL 로 오라클 짝을 만들고, EasyComparer 는 원본을 직접 부를 수 없어 fixture 로 남긴다 | #119·#120 |
| 신뢰할 수 없는 입력 | 퍼징·회귀 시드(#103) | — |
