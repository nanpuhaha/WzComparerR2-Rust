use wz_core::node::Value;
use wz_core::Structure;
use wz_map::{parse_map, BackType, LifeType, PortalType};

#[test]
fn test_parse_synthetic_map() {
    let mut st = Structure::empty();
    let root = st.root;

    // Create Map directory and Map/Map0/100000000.img
    let map_dir = st.tree.add_child(root, "Map");
    let map0_dir = st.tree.add_child(map_dir, "Map0");
    let img_node = st.tree.add_child(map0_dir, "100000000.img");
    st.tree.get_mut(img_node).image = Some(0);

    // 1. info
    let info = st.tree.add_child(img_node, "info");
    let bgm = st.tree.add_child(info, "bgm");
    st.tree.get_mut(bgm).value = Some(Value::Text("Bgm00/SleepyWood".to_string()));
    let map_mark = st.tree.add_child(info, "mapMark");
    st.tree.get_mut(map_mark).value = Some(Value::Text("Henesys".to_string()));
    let vr_left = st.tree.add_child(info, "VRLeft");
    st.tree.get_mut(vr_left).value = Some(Value::Int(-800));
    let vr_top = st.tree.add_child(info, "VRTop");
    st.tree.get_mut(vr_top).value = Some(Value::Int(-600));
    let vr_right = st.tree.add_child(info, "VRRight");
    st.tree.get_mut(vr_right).value = Some(Value::Int(800));
    let vr_bottom = st.tree.add_child(info, "VRBottom");
    st.tree.get_mut(vr_bottom).value = Some(Value::Int(600));
    let town = st.tree.add_child(info, "town");
    st.tree.get_mut(town).value = Some(Value::Int(1));

    // 2. back
    let back = st.tree.add_child(img_node, "back");
    let back0 = st.tree.add_child(back, "0");
    let bs = st.tree.add_child(back0, "bS");
    st.tree.get_mut(bs).value = Some(Value::Text("grassySoil".to_string()));
    let no = st.tree.add_child(back0, "no");
    st.tree.get_mut(no).value = Some(Value::Int(0));
    let x = st.tree.add_child(back0, "x");
    st.tree.get_mut(x).value = Some(Value::Int(120));
    let y = st.tree.add_child(back0, "y");
    st.tree.get_mut(y).value = Some(Value::Int(-50));
    let b_type = st.tree.add_child(back0, "type");
    st.tree.get_mut(b_type).value = Some(Value::Int(1)); // HTiled

    // 3. layer 0 (tile & obj)
    let layer0 = st.tree.add_child(img_node, "0");
    let layer_info = st.tree.add_child(layer0, "info");
    let ts = st.tree.add_child(layer_info, "tS");
    st.tree.get_mut(ts).value = Some(Value::Text("grassySoil".to_string()));

    let tile_container = st.tree.add_child(layer0, "tile");
    let tile0 = st.tree.add_child(tile_container, "0");
    let tile_x = st.tree.add_child(tile0, "x");
    st.tree.get_mut(tile_x).value = Some(Value::Int(-200));
    let tile_y = st.tree.add_child(tile0, "y");
    st.tree.get_mut(tile_y).value = Some(Value::Int(100));
    let tile_u = st.tree.add_child(tile0, "u");
    st.tree.get_mut(tile_u).value = Some(Value::Text("enH0".to_string()));
    let tile_no = st.tree.add_child(tile0, "no");
    st.tree.get_mut(tile_no).value = Some(Value::Int(2));
    let tile_z = st.tree.add_child(tile0, "z");
    st.tree.get_mut(tile_z).value = Some(Value::Int(0));

    let obj_container = st.tree.add_child(layer0, "obj");
    let obj0 = st.tree.add_child(obj_container, "0");
    let obj_os = st.tree.add_child(obj0, "oS");
    st.tree.get_mut(obj_os).value = Some(Value::Text("acc1".to_string()));
    let obj_l0 = st.tree.add_child(obj0, "l0");
    st.tree.get_mut(obj_l0).value = Some(Value::Text("grassySoil".to_string()));
    let obj_l1 = st.tree.add_child(obj0, "l1");
    st.tree.get_mut(obj_l1).value = Some(Value::Text("foot".to_string()));
    let obj_l2 = st.tree.add_child(obj0, "l2");
    st.tree.get_mut(obj_l2).value = Some(Value::Text("0".to_string()));
    let obj_x = st.tree.add_child(obj0, "x");
    st.tree.get_mut(obj_x).value = Some(Value::Int(50));
    let obj_y = st.tree.add_child(obj0, "y");
    st.tree.get_mut(obj_y).value = Some(Value::Int(90));
    let obj_z = st.tree.add_child(obj0, "z");
    st.tree.get_mut(obj_z).value = Some(Value::Int(5));

    // 4. foothold: foothold/0/0/1
    let foothold_root = st.tree.add_child(img_node, "foothold");
    let fh_layer = st.tree.add_child(foothold_root, "0");
    let fh_group = st.tree.add_child(fh_layer, "0");
    let fh1 = st.tree.add_child(fh_group, "1");
    let x1 = st.tree.add_child(fh1, "x1");
    st.tree.get_mut(x1).value = Some(Value::Int(-200));
    let y1 = st.tree.add_child(fh1, "y1");
    st.tree.get_mut(y1).value = Some(Value::Int(100));
    let x2 = st.tree.add_child(fh1, "x2");
    st.tree.get_mut(x2).value = Some(Value::Int(200));
    let y2 = st.tree.add_child(fh1, "y2");
    st.tree.get_mut(y2).value = Some(Value::Int(100));

    // 5. portal
    let portal_root = st.tree.add_child(img_node, "portal");
    let p0 = st.tree.add_child(portal_root, "0");
    let pn = st.tree.add_child(p0, "pn");
    st.tree.get_mut(pn).value = Some(Value::Text("sp".to_string()));
    let pt = st.tree.add_child(p0, "pt");
    st.tree.get_mut(pt).value = Some(Value::Int(0)); // StartPoint
    let px = st.tree.add_child(p0, "x");
    st.tree.get_mut(px).value = Some(Value::Int(0));
    let py = st.tree.add_child(p0, "y");
    st.tree.get_mut(py).value = Some(Value::Int(80));

    // 6. ladderRope
    let lr_root = st.tree.add_child(img_node, "ladderRope");
    let lr0 = st.tree.add_child(lr_root, "0");
    let lrx = st.tree.add_child(lr0, "x");
    st.tree.get_mut(lrx).value = Some(Value::Int(-50));
    let lry1 = st.tree.add_child(lr0, "y1");
    st.tree.get_mut(lry1).value = Some(Value::Int(-100));
    let lry2 = st.tree.add_child(lr0, "y2");
    st.tree.get_mut(lry2).value = Some(Value::Int(100));
    let lrl = st.tree.add_child(lr0, "l");
    st.tree.get_mut(lrl).value = Some(Value::Int(0)); // Ladder

    // 7. life
    let life_root = st.tree.add_child(img_node, "life");
    let life0 = st.tree.add_child(life_root, "0");
    let life_id = st.tree.add_child(life0, "id");
    st.tree.get_mut(life_id).value = Some(Value::Text("1012000".to_string()));
    let life_type = st.tree.add_child(life0, "type");
    st.tree.get_mut(life_type).value = Some(Value::Text("n".to_string()));
    let lifex = st.tree.add_child(life0, "x");
    st.tree.get_mut(lifex).value = Some(Value::Int(30));
    let lifey = st.tree.add_child(life0, "y");
    st.tree.get_mut(lifey).value = Some(Value::Int(100));

    // Test parse_map
    let map = parse_map(&mut st, img_node, "100000000").expect("parse_map should succeed");

    assert_eq!(map.map_id, "100000000");
    assert_eq!(map.info.bgm, "Bgm00/SleepyWood");
    assert_eq!(map.info.map_mark, "Henesys");
    assert!(map.info.town);
    assert_eq!(map.info.vr_rect.unwrap().left, -800);
    assert_eq!(map.info.vr_rect.unwrap().bottom, 600);

    // Back verification
    assert_eq!(map.backs.len(), 1);
    assert_eq!(map.backs[0].b_s, "grassySoil");
    assert_eq!(map.backs[0].back_type, BackType::HTiled);
    assert_eq!(map.backs[0].x, 120);

    // Layers verification
    assert_eq!(map.layers.len(), 8);
    assert_eq!(map.layers[0].tiles.len(), 1);
    assert_eq!(map.layers[0].tiles[0].tile_set, "grassySoil");
    assert_eq!(map.layers[0].tiles[0].u, "enH0");
    assert_eq!(map.layers[0].objs.len(), 1);
    assert_eq!(map.layers[0].objs[0].o_s, "acc1");

    // Foothold verification
    assert_eq!(map.footholds.len(), 1);
    assert_eq!(map.footholds[0].id, 1);
    assert_eq!(map.footholds[0].x1, -200);
    assert_eq!(map.footholds[0].x2, 200);

    // Portal verification
    assert_eq!(map.portals.len(), 1);
    assert_eq!(map.portals[0].pn, "sp");
    assert_eq!(map.portals[0].pt, PortalType::StartPoint);

    // LadderRope verification
    assert_eq!(map.ladder_ropes.len(), 1);
    assert_eq!(map.ladder_ropes[0].x, -50);
    assert!(!map.ladder_ropes[0].is_rope);

    // Life verification
    assert_eq!(map.life.len(), 1);
    assert_eq!(map.life[0].id, "1012000");
    assert_eq!(map.life[0].life_type, LifeType::Npc);

    // Bounds calculation
    let bounds = map.calculate_bounds();
    assert_eq!(bounds.left, -800);
    assert_eq!(bounds.right, 800);
}
