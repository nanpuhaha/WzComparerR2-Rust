use wz_core::node::Value;
use wz_core::Structure;
use wz_map::{resolve_bgm_node, MapCatalog};

#[test]
fn test_map_catalog_indexing_and_search() {
    let mut st = Structure::empty();
    let root = st.root;

    // String/Map.img
    let str_dir = st.tree.add_child(root, "String");
    let str_map = st.tree.add_child(str_dir, "Map.img");
    st.tree.get_mut(str_map).image = Some(0);
    let str_vic = st.tree.add_child(str_map, "victoria");
    let str_100 = st.tree.add_child(str_vic, "100000000");
    let mn = st.tree.add_child(str_100, "mapName");
    st.tree.get_mut(mn).value = Some(Value::Text("헤네시스".to_string()));
    let sn = st.tree.add_child(str_100, "streetName");
    st.tree.get_mut(sn).value = Some(Value::Text("빅토리아로드".to_string()));

    // Map/Map0/100000000.img
    let map_dir = st.tree.add_child(root, "Map");
    let map0 = st.tree.add_child(map_dir, "Map0");
    let map_henesys = st.tree.add_child(map0, "100000000.img");
    st.tree.get_mut(map_henesys).image = Some(1);

    // Map/Map1/101000000.img (Ellinia)
    let map1 = st.tree.add_child(map_dir, "Map1");
    let map_ellinia = st.tree.add_child(map1, "101000000.img");
    st.tree.get_mut(map_ellinia).image = Some(2);
    let ellinia_info = st.tree.add_child(map_ellinia, "info");
    let ellinia_name = st.tree.add_child(ellinia_info, "mapName");
    st.tree.get_mut(ellinia_name).value = Some(Value::Text("엘리니아".to_string()));

    let catalog = MapCatalog::from_structure(&st);
    assert_eq!(catalog.len(), 2);

    let henesys = catalog.get("100000000").expect("Henesys must be indexed");
    assert_eq!(henesys.name, "헤네시스");
    assert_eq!(henesys.street_name, "빅토리아로드");

    let ellinia = catalog.get("101000000").expect("Ellinia must be indexed");
    assert_eq!(ellinia.name, "엘리니아");

    // Search query
    let results = catalog.search("헤네");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].id, "100000000");

    let results2 = catalog.search("101000000");
    assert_eq!(results2.len(), 1);
    assert_eq!(results2[0].name, "엘리니아");
}

#[test]
fn test_resolve_bgm_track() {
    let mut st = Structure::empty();
    let root = st.root;

    // Create Sound/Bgm00.img/SleepyWood
    let sound_dir = st.tree.add_child(root, "Sound");
    let bgm00_img = st.tree.add_child(sound_dir, "Bgm00.img");
    st.tree.get_mut(bgm00_img).image = Some(5);
    let track = st.tree.add_child(bgm00_img, "SleepyWood");

    let resolved = resolve_bgm_node(&st, "Bgm00/SleepyWood");
    assert!(resolved.is_some());
    let (node_id, img_idx) = resolved.unwrap();
    assert_eq!(node_id, track);
    assert_eq!(img_idx, 5);

    // Non-existent BGM
    assert!(resolve_bgm_node(&st, "Bgm99/NonExistent").is_none());
}
