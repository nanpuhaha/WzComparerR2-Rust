#![allow(unused_imports)]
//! Unit tests for MapleStory dialogue script AST parser, formatting tags, choices, and state machine.

use std::collections::{HashMap, HashSet};
use wz_model::{
    DialogueChoice, DialoguePage, DialogueScript, DialogueSession, PlayerContext, ScriptCondition,
    ScriptSegment, TextStyle, MAX_DIALOGUE_DEPTH,
};

#[test]
fn test_parse_raw_colors_and_styles() {
    let raw = "안녕하세요, #b모험가님#k! #r위험한#k 몬스터가 #e출현#n했습니다.";
    let script = DialogueScript::parse_raw(raw);

    assert_eq!(script.pages.len(), 1);
    let page = &script.pages[0];

    // Segments:
    // 0: "안녕하세요, " (default style)
    // 1: "모험가님" (blue: [80, 140, 255])
    // 2: "! " (default: [240, 240, 240])
    // 3: "위험한" (red: [255, 80, 80])
    // 4: " 몬스터가 " (default)
    // 5: "출현" (bold: true)
    // 6: "했습니다." (bold: false)

    assert_eq!(page.segments.len(), 7);

    match &page.segments[1] {
        ScriptSegment::Text { text, style } => {
            assert_eq!(text, "모험가님");
            assert_eq!(style.color_rgb, [80, 140, 255]);
            assert!(!style.bold);
        }
        _ => panic!("Expected ScriptSegment::Text"),
    }

    match &page.segments[3] {
        ScriptSegment::Text { text, style } => {
            assert_eq!(text, "위험한");
            assert_eq!(style.color_rgb, [255, 80, 80]);
        }
        _ => panic!("Expected ScriptSegment::Text"),
    }

    match &page.segments[5] {
        ScriptSegment::Text { text, style } => {
            assert_eq!(text, "출현");
            assert!(style.bold);
        }
        _ => panic!("Expected ScriptSegment::Text"),
    }
}

#[test]
fn test_parse_entities() {
    let raw = "반갑습니다 #h 0#님! 이곳은 #m 100000000#이며, #o 100100#를 처치하고 #i 4000000# #t 4000000# #c 4000000#개를 가져오세요.";
    let script = DialogueScript::parse_raw(raw);
    let page = &script.pages[0];

    let has_player = page
        .segments
        .iter()
        .any(|s| matches!(s, ScriptSegment::PlayerName));
    assert!(has_player, "PlayerName placeholder missing");

    let map_seg = page
        .segments
        .iter()
        .find(|s| matches!(s, ScriptSegment::MapName { .. }));
    assert_eq!(map_seg, Some(&ScriptSegment::MapName { map_id: 100000000 }));

    let mob_seg = page
        .segments
        .iter()
        .find(|s| matches!(s, ScriptSegment::MobName { .. }));
    assert_eq!(mob_seg, Some(&ScriptSegment::MobName { mob_id: 100100 }));

    let icon_seg = page
        .segments
        .iter()
        .find(|s| matches!(s, ScriptSegment::ItemIcon { .. }));
    assert_eq!(
        icon_seg,
        Some(&ScriptSegment::ItemIcon { item_id: 4000000 })
    );

    let item_name_seg = page
        .segments
        .iter()
        .find(|s| matches!(s, ScriptSegment::ItemName { .. }));
    assert_eq!(
        item_name_seg,
        Some(&ScriptSegment::ItemName { item_id: 4000000 })
    );

    let item_cnt_seg = page
        .segments
        .iter()
        .find(|s| matches!(s, ScriptSegment::ItemCount { .. }));
    assert_eq!(
        item_cnt_seg,
        Some(&ScriptSegment::ItemCount { item_id: 4000000 })
    );
}

#[test]
fn test_parse_choices() {
    let raw = "어떤 용무로 찾아오셨습니까?\n#L0#1. 전사 전직에 대해 알고 싶습니다.#l\n#L1#2. 퀘스트를 받겠습니다.#l\n#L2#3. 아무것도 아닙니다.#l";
    let script = DialogueScript::parse_raw(raw);
    let page = &script.pages[0];

    assert_eq!(page.choices.len(), 3);
    assert_eq!(page.choices[0].id, 0);
    assert_eq!(page.choices[0].label, "1. 전사 전직에 대해 알고 싶습니다.");
    assert_eq!(page.choices[1].id, 1);
    assert_eq!(page.choices[1].label, "2. 퀘스트를 받겠습니다.");
    assert_eq!(page.choices[2].id, 2);
    assert_eq!(page.choices[2].label, "3. 아무것도 아닙니다.");
}

#[test]
fn test_multipage_and_session_transition() {
    let pages = [
        "안녕하세요 모험가님. #L0#다음으로 넘어가기#l",
        "두 번째 페이지입니다. #L1#퀘스트 완료하기#l",
        "수고하셨습니다. 보상을 지급합니다.",
    ];

    let script = DialogueScript::parse_multipage(&pages, Some(2000));
    assert_eq!(script.pages.len(), 3);
    assert_eq!(script.pages[0].speaker_npc_id, Some(2000));

    let mut session = DialogueSession::new();
    assert_eq!(session.current_page, 0);

    // Select choice 0 on page 0 -> advances to page 1
    let next1 = session
        .select_choice(&script, 0, None)
        .expect("Choice 0 failed");
    assert_eq!(next1, Some(1));
    assert_eq!(session.current_page, 1);

    // Select choice 1 on page 1 -> advances to page 2
    let next2 = session
        .select_choice(&script, 1, None)
        .expect("Choice 1 failed");
    assert_eq!(next2, Some(2));
    assert_eq!(session.current_page, 2);

    // Step back
    let back = session.go_back();
    assert_eq!(back, Some(1));
    assert_eq!(session.current_page, 1);

    // Reset session
    session.reset();
    assert_eq!(session.current_page, 0);
    assert!(session.history.is_empty());
}

#[test]
fn test_player_context_conditions() {
    let mut context = PlayerContext::new(15, 100); // Level 15, Beginner/Warrior
    context.items.insert(4000000, 10);
    context.completed_quests.insert(1001);

    assert!(context.meets_condition(&ScriptCondition::MinLevel(10)));
    assert!(!context.meets_condition(&ScriptCondition::MinLevel(20)));
    assert!(context.meets_condition(&ScriptCondition::MaxLevel(30)));
    assert!(!context.meets_condition(&ScriptCondition::MaxLevel(10)));

    assert!(context.meets_condition(&ScriptCondition::RequiredItem {
        item_id: 4000000,
        count: 5
    }));
    assert!(!context.meets_condition(&ScriptCondition::RequiredItem {
        item_id: 4000000,
        count: 20
    }));
    assert!(!context.meets_condition(&ScriptCondition::RequiredItem {
        item_id: 4000001,
        count: 1
    }));

    assert!(context.meets_condition(&ScriptCondition::JobCategory(1))); // 100 / 100 == 1
    assert!(!context.meets_condition(&ScriptCondition::JobCategory(2))); // Magician

    assert!(context.meets_condition(&ScriptCondition::CompletedQuest(1001)));
    assert!(!context.meets_condition(&ScriptCondition::CompletedQuest(9999)));

    // Test conditional choice selection in DialogueSession
    let mut script = DialogueScript::new("conditional");
    let mut page = DialoguePage::default();
    page.choices.push(DialogueChoice {
        id: 10,
        label: "레벨 20 이상 전용 선택지".into(),
        segments: Vec::new(),
        target_page: Some(1),
        condition: Some(ScriptCondition::MinLevel(20)),
    });
    script.pages.push(page);
    script.pages.push(DialoguePage::default());

    let mut session = DialogueSession::new();
    let res = session.select_choice(&script, 10, Some(&context));
    assert!(
        res.is_err(),
        "Should reject choice due to unmet level 20 condition"
    );

    // Upgrade player level
    context.level = 25;
    let res_ok = session.select_choice(&script, 10, Some(&context));
    assert_eq!(res_ok, Ok(Some(1)));
}

#[test]
fn test_cycle_detection_and_dos_prevention() {
    // Construct circular script: Page 0 -> Page 1 -> Page 0
    let mut script = DialogueScript::new("circular");

    let mut page0 = DialoguePage {
        page_index: 0,
        ..Default::default()
    };
    page0.choices.push(DialogueChoice {
        id: 0,
        label: "Go to 1".into(),
        segments: Vec::new(),
        target_page: Some(1),
        condition: None,
    });

    let mut page1 = DialoguePage {
        page_index: 1,
        ..Default::default()
    };
    page1.choices.push(DialogueChoice {
        id: 1,
        label: "Go back to 0".into(),
        segments: Vec::new(),
        target_page: Some(0),
        condition: None,
    });

    script.pages = vec![page0, page1];

    // Static DAG validation must detect the cycle
    assert!(
        !script.validate_cycle_free(),
        "Script has a cycle, validate_cycle_free should return false"
    );

    // Runtime session navigation must detect and block the cycle
    let mut session = DialogueSession::new();
    let step1 = session.select_choice(&script, 0, None);
    assert_eq!(step1, Ok(Some(1)));

    let step2 = session.select_choice(&script, 1, None);
    assert!(
        step2.is_err(),
        "Must prevent navigation back to previously visited page on this trail"
    );
}

#[test]
fn test_unclosed_tags_and_empty_string() {
    let empty_script = DialogueScript::parse_raw("");
    assert_eq!(empty_script.pages.len(), 1);
    assert!(empty_script.pages[0].segments.is_empty());

    let unclosed = "끝나지 않은 태그 #b 파란색";
    let script = DialogueScript::parse_raw(unclosed);
    assert!(!script.pages[0].segments.is_empty());

    let literal_hash = "가격은 #1000메소 입니다.";
    let script2 = DialogueScript::parse_raw(literal_hash);
    assert!(!script2.pages[0].segments.is_empty());
}

#[test]
fn test_dialogue_session_default_initialization() {
    let session_new = DialogueSession::new();
    let session_def = DialogueSession::default();

    assert_eq!(session_new.current_page, session_def.current_page);
    assert_eq!(session_new.visited_pages, session_def.visited_pages);
    assert!(session_def.visited_pages.contains(&0));
}
