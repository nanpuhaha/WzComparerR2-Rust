//! Integration tests for `wz-model`.

use std::collections::HashMap;
use wz_core::node::Value;
use wz_core::tree::Tree;
use wz_model::{
    format_bool, format_float, AvatarPart, AvatarPartType, Character, Equip, EquipCategory, Item,
    ItemCategory, LinkResolver, Mob, Npc, PartFrame, Quest, SkillFormulaEvaluator, StringTable,
    ZMap,
};

#[test]
fn test_complex_uol_and_inlink_chain() {
    let mut tree = Tree::new();
    let img = tree.alloc("Character.img");
    tree.get_mut(img).image = Some(0);

    // stand1/0/arm -> value 42
    let stand = tree.add_child(img, "stand1");
    let stand_0 = tree.add_child(stand, "0");
    let target_arm = tree.add_child(stand_0, "arm");
    tree.get_mut(target_arm).value = Some(Value::Int(42));

    // walk1/0/arm has _inlink "stand1/0/arm"
    let walk = tree.add_child(img, "walk1");
    let walk_0 = tree.add_child(walk, "0");
    let inlink_arm = tree.add_child(walk_0, "arm");
    let inlink_prop = tree.add_child(inlink_arm, "_inlink");
    tree.get_mut(inlink_prop).value = Some(Value::Text("stand1/0/arm".to_string()));

    // jump/0/arm has UOL "../../walk1/0/arm"
    let jump = tree.add_child(img, "jump");
    let jump_0 = tree.add_child(jump, "0");
    let uol_arm = tree.add_child(jump_0, "arm");
    tree.get_mut(uol_arm).value = Some(Value::Uol("../../walk1/0/arm".to_string()));

    let resolver = LinkResolver::new();
    let resolved = resolver.resolve_canvas(&tree, uol_arm, None).unwrap();
    assert_eq!(resolved, target_arm);
    assert_eq!(tree.get(resolved).value, Some(Value::Int(42)));
}

#[test]
fn test_item_with_string_table_integration() {
    let mut tree = Tree::new();
    let root = tree.alloc("root");

    // Build String.wz structure
    let str_img = tree.add_child(root, "Item.img");
    let consume = tree.add_child(str_img, "Consume");
    let str_entry = tree.add_child(consume, "2000001");
    let name = tree.add_child(str_entry, "name");
    tree.get_mut(name).value = Some(Value::Text("Orange Potion".to_string()));
    let desc = tree.add_child(str_entry, "desc");
    tree.get_mut(desc).value = Some(Value::Text("Restores 150 HP".to_string()));

    let mut string_table = StringTable::new();
    string_table.index_tree(&tree, root);

    // Build Item node
    let item_node = tree.add_child(root, "02000001");
    let info = tree.add_child(item_node, "info");
    let price = tree.add_child(info, "price");
    tree.get_mut(price).value = Some(Value::Int(160));
    let slot_max = tree.add_child(info, "slotMax");
    tree.get_mut(slot_max).value = Some(Value::Int(100));

    let item = Item::from_wz_node(&tree, item_node, Some(&string_table)).unwrap();
    assert_eq!(item.id, 2000001);
    assert_eq!(item.category, ItemCategory::Consume);
    assert_eq!(item.name.as_deref(), Some("Orange Potion"));
    assert_eq!(item.desc.as_deref(), Some("Restores 150 HP"));
    assert_eq!(item.price, 160);
    assert_eq!(item.slot_max, 100);
}

#[test]
fn test_equip_with_string_table_integration() {
    let mut tree = Tree::new();
    let root = tree.alloc("root");

    let str_img = tree.add_child(root, "Eqp.img");
    let eqp_dir = tree.add_child(str_img, "eqp");
    let cap_dir = tree.add_child(eqp_dir, "Cap");
    let cap_str = tree.add_child(cap_dir, "1002000");
    let name = tree.add_child(cap_str, "name");
    tree.get_mut(name).value = Some(Value::Text("Red Bandana".to_string()));

    let mut string_table = StringTable::new();
    string_table.index_tree(&tree, root);

    let equip_node = tree.add_child(root, "01002000.img");
    let info = tree.add_child(equip_node, "info");
    let inc_str = tree.add_child(info, "incSTR");
    tree.get_mut(inc_str).value = Some(Value::Int(1));
    let req_level = tree.add_child(info, "reqLevel");
    tree.get_mut(req_level).value = Some(Value::Int(10));
    let tuc = tree.add_child(info, "tuc");
    tree.get_mut(tuc).value = Some(Value::Int(7));

    let equip = Equip::from_wz_node(&tree, equip_node, Some(&string_table)).unwrap();
    assert_eq!(equip.id, 1002000);
    assert_eq!(equip.category, EquipCategory::Cap);
    assert_eq!(equip.name.as_deref(), Some("Red Bandana"));
    assert_eq!(equip.stats.inc_str, 1);
    assert_eq!(equip.stats.req_level, 10);
    assert_eq!(equip.stats.tuc, 7);
}

#[test]
fn test_character_avatar_multi_part_layering() {
    let zmap = ZMap::default();
    let mut character = Character {
        parts: Vec::new(),
        zmap,
    };

    // Body
    let mut body_frame = PartFrame {
        z: "body".to_string(),
        origin: (10, 20),
        map_points: HashMap::new(),
        delay: 100,
        canvas: None,
    };
    body_frame.map_points.insert("navel".to_string(), (10, 15));
    body_frame.map_points.insert("neck".to_string(), (10, 5));
    let mut body_actions = HashMap::new();
    body_actions.insert("stand1".to_string(), vec![body_frame]);
    character.add_part(AvatarPart {
        id: 2000,
        part_type: AvatarPartType::Body,
        actions: body_actions,
    });

    // Head
    let mut head_frame = PartFrame {
        z: "head".to_string(),
        origin: (15, 30),
        map_points: HashMap::new(),
        delay: 100,
        canvas: None,
    };
    head_frame.map_points.insert("neck".to_string(), (5, 10));
    let mut head_actions = HashMap::new();
    head_actions.insert("stand1".to_string(), vec![head_frame]);
    character.add_part(AvatarPart {
        id: 12000,
        part_type: AvatarPartType::Head,
        actions: head_actions,
    });

    // Cap (hat)
    let mut cap_frame = PartFrame {
        z: "cap".to_string(),
        origin: (20, 25),
        map_points: HashMap::new(),
        delay: 100,
        canvas: None,
    };
    cap_frame.map_points.insert("neck".to_string(), (5, 10));
    let mut cap_actions = HashMap::new();
    cap_actions.insert("stand1".to_string(), vec![cap_frame]);
    character.add_part(AvatarPart {
        id: 1002000,
        part_type: AvatarPartType::Cap,
        actions: cap_actions,
    });

    let sprites = character.compose_frame("stand1", 0);
    assert_eq!(sprites.len(), 3);

    // Verify ordering: Body -> Head -> Cap
    assert_eq!(sprites[0].layer, "body");
    assert_eq!(sprites[1].layer, "head");
    assert_eq!(sprites[2].layer, "cap");
    assert!(sprites[0].z_index < sprites[1].z_index);
    assert!(sprites[1].z_index < sprites[2].z_index);
}

#[test]
fn test_csharp_formatting_parity() {
    assert_eq!(format_float(0.0), "0.0");
    assert_eq!(format_float(1.0), "1.0");
    assert_eq!(format_float(0.5), "0.5");
    assert_eq!(format_float(0.123456789), "0.12345679");
    assert_eq!(format_bool(true), "True");
    assert_eq!(format_bool(false), "False");
}

#[test]
fn test_mob_and_npc_with_string_table_integration() {
    let mut tree = Tree::new();
    let root = tree.alloc("root");

    // String.wz Mob.img & Npc.img
    let mob_str_img = tree.add_child(root, "Mob.img");
    let snail_str = tree.add_child(mob_str_img, "100100");
    let name_node = tree.add_child(snail_str, "name");
    tree.get_mut(name_node).value = Some(Value::Text("달팽이".to_string()));

    let npc_str_img = tree.add_child(root, "Npc.img");
    let roger_str = tree.add_child(npc_str_img, "2000");
    let roger_name = tree.add_child(roger_str, "name");
    tree.get_mut(roger_name).value = Some(Value::Text("로저".to_string()));

    let mut string_table = StringTable::new();
    string_table.index_tree(&tree, root);

    // Mob node
    let mob_node = tree.add_child(root, "0100100.img");
    let mob_info = tree.add_child(mob_node, "info");
    let lv = tree.add_child(mob_info, "level");
    tree.get_mut(lv).value = Some(Value::Int(1));
    let hp = tree.add_child(mob_info, "maxHP");
    tree.get_mut(hp).value = Some(Value::Int(8));
    let boss = tree.add_child(mob_info, "boss");
    tree.get_mut(boss).value = Some(Value::Int(0));

    let mob = Mob::from_wz_node(&tree, mob_node, Some(&string_table)).unwrap();
    assert_eq!(mob.id, 100100);
    assert_eq!(mob.name.as_deref(), Some("달팽이"));
    assert_eq!(mob.level, 1);
    assert_eq!(mob.max_hp, 8);
    assert!(!mob.boss);

    // NPC node
    let npc_node = tree.add_child(root, "2000.img");
    let npc_info = tree.add_child(npc_node, "info");
    let script = tree.add_child(npc_info, "script");
    tree.get_mut(script).value = Some(Value::Text("q2000s".to_string()));

    let npc = Npc::from_wz_node(&tree, npc_node, Some(&string_table)).unwrap();
    assert_eq!(npc.id, 2000);
    assert_eq!(npc.name.as_deref(), Some("로저"));
    assert_eq!(npc.script.as_deref(), Some("q2000s"));
}

#[test]
fn test_quest_and_skill_formula_integration() {
    let mut tree = Tree::new();
    let root = tree.alloc("root");

    let quest_str_img = tree.add_child(root, "Quest.img");
    let q_entry = tree.add_child(quest_str_img, "2001");
    let q_name = tree.add_child(q_entry, "name");
    tree.get_mut(q_name).value = Some(Value::Text("로저의 사과".to_string()));

    let mut string_table = StringTable::new();
    string_table.index_tree(&tree, root);

    let quest_node = tree.add_child(root, "2001");
    let info = tree.add_child(quest_node, "info");
    let lvmin = tree.add_child(info, "lvmin");
    tree.get_mut(lvmin).value = Some(Value::Int(2));

    let check = tree.add_child(quest_node, "Check");
    let check1 = tree.add_child(check, "1");
    let item_list = tree.add_child(check1, "item");
    let req_item = tree.add_child(item_list, "0");
    let item_id = tree.add_child(req_item, "id");
    tree.get_mut(item_id).value = Some(Value::Int(2010000));
    let item_cnt = tree.add_child(req_item, "count");
    tree.get_mut(item_cnt).value = Some(Value::Int(1));

    let quest = Quest::from_wz_node(&tree, quest_node, Some(&string_table)).unwrap();
    assert_eq!(quest.id, 2001);
    assert_eq!(quest.name.as_deref(), Some("로저의 사과"));
    assert_eq!(quest.min_level, 2);
    assert_eq!(quest.check_end.items, vec![(2010000, 1)]);

    // SkillFormulaEvaluator test
    let eval = SkillFormulaEvaluator::new();
    let mut vars = HashMap::new();
    vars.insert("x".to_string(), 15.0);

    // Formula: x * u(slv / 2)
    let val = eval.eval("x*u(slv/2)", 4, &vars).unwrap();
    assert_eq!(val, 30.0); // 15 * ceil(4/2) = 15 * 2 = 30

    // Formula: d(slv / 3)
    let floor_val = eval.eval("d(slv/3)", 8, &vars).unwrap();
    assert_eq!(floor_val, 2.0); // floor(8/3) = 2

    // Template with #damage#% and #h1#
    let mut formulas = HashMap::new();
    formulas.insert("damage".to_string(), "100+x*slv".to_string());
    formulas.insert("mpCon".to_string(), "10+d(slv/3)".to_string());

    let template = "#h1#MP #mpCon 소비, #damage#% 데미지로 공격";
    let formatted = eval.format_description(template, 2, &formulas, &vars);
    // slv=2: mpCon = 10 + floor(2/3) = 10, damage = 100 + 15*2 = 130 -> 130%
    assert_eq!(formatted, "MP 10 소비, 130% 데미지로 공격");
}
