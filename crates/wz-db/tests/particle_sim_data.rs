//! 실제 `Effect/particle.img` 설명으로 시뮬레이션하는 스모크 테스트.
//!
//! `WZ_DATA_ROOT` 가 없으면 조용히 건너뛴다(다른 데이터 테스트와 같은 규칙).

use wz_db::particle::parse_particle_desc;
use wz_db::particle_sim::ParticleSystem;

fn find_particle_desc(root: &std::path::Path, name: &str) -> Option<wz_core::image::Node> {
    let base = root.join("Effect");
    for entry in std::fs::read_dir(base).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("wz") {
            continue;
        }
        let Ok(archive) = wz_core::WzArchive::open(&path) else {
            continue;
        };
        let Ok(tree) = archive.read_tree() else {
            continue;
        };
        let Some(image_entry) = tree
            .root
            .entries
            .iter()
            .find(|e| e.name.as_deref() == Some("particle.img"))
        else {
            continue;
        };
        let Some(offset) = image_entry.offset else {
            continue;
        };
        let Ok(node) = archive.parse_image_at(offset) else {
            continue;
        };
        if let Some(found) = node
            .object_children()
            .iter()
            .find(|c| c.name.as_ref() == name)
        {
            return Some(found.clone());
        }
    }
    None
}

#[test]
fn simulates_real_particle_desc() {
    let Some(root) = std::env::var_os("WZ_DATA_ROOT").map(std::path::PathBuf::from) else {
        return;
    };
    let name = "adventure2022_tree_burn_00_Fog2";
    let Some(node) = find_particle_desc(root.as_path(), name) else {
        return;
    };
    let desc = parse_particle_desc(&node);
    assert_eq!(desc.total_particle, 10);
    assert_eq!(desc.life, 2.0);

    let mut system = ParticleSystem::new(20240101);
    system.load_description(&desc);
    assert!(system.emitter.emission_rate > 0.0);

    let mut group = system.create_group(Some("0".into()));
    group.position = [-825.0, -167.0];
    group.activate();
    system.groups.push(group);

    let dt = 1.0 / 60.0;
    let mut max_alive = 0;
    for _ in 0..180 {
        system.update(dt);
        max_alive = max_alive.max(system.groups[0].particles.len());
    }

    assert!(max_alive > 0);
    assert!(max_alive <= desc.total_particle as usize);
    // 실제 desc 는 positionType/rx/ry 와 무관하게 파티클 상태가 유한해야 한다.
    for p in &system.groups[0].particles {
        assert!(p.pos[0].is_finite() && p.pos[1].is_finite());
        assert!(p.dir[0].is_finite() && p.dir[1].is_finite());
        assert!((0.0..1.0).contains(&p.normalized_time));
    }
}
