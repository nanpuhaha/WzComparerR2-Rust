//! High-level WZ archive repacker and disk serializer pipeline.

use std::fs;
use std::path::Path;
use wz_core::crypto::KeyType;
use wz_core::node::{NodeData, NodeId};
use wz_core::Structure;

use crate::error::Result;
use crate::repacker::data_dir_saver::{DataDirOptions, DataDirectorySaver, DataSaveReport};
use crate::repacker::package_writer::{
    build_pkg1_archive_with_key, PackageNode, DEFAULT_HEADER_LEN,
};
use crate::repacker::serializer::PropertySerializer;

/// WZ package repacker transforming in-memory property trees into valid WZ files.
pub struct RePacker;

impl RePacker {
    /// Pack a `Structure` tree into a PKG1 byte vector for the given client version and encryption key.
    pub fn pack_to_bytes_with_key(
        structure: &Structure,
        client_version: u32,
        key: KeyType,
    ) -> Result<Vec<u8>> {
        let serializer = PropertySerializer::with_key(structure, key);
        let root_node = structure.tree.get(structure.root);

        let mut package_nodes = Vec::new();
        for &child_id in &root_node.children {
            let child = structure.tree.get(child_id);
            let pkg_node = Self::convert_node(child_id, child, structure, &serializer)?;
            package_nodes.push(pkg_node);
        }

        build_pkg1_archive_with_key(&package_nodes, client_version, DEFAULT_HEADER_LEN, key)
    }

    /// Pack a `Structure` tree into a PKG1 byte vector (defaulting to BMS / no AES encryption).
    pub fn pack_to_bytes(structure: &Structure, client_version: u32) -> Result<Vec<u8>> {
        Self::pack_to_bytes_with_key(structure, client_version, KeyType::Bms)
    }

    /// Save the packed WZ archive to disk with a specified regional encryption key.
    pub fn save_to_disk_with_key(
        structure: &Structure,
        output_path: &Path,
        client_version: u32,
        key: KeyType,
    ) -> Result<()> {
        let bytes = Self::pack_to_bytes_with_key(structure, client_version, key)?;
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(output_path, bytes)?;
        Ok(())
    }

    /// Save the packed WZ archive to disk (defaulting to BMS encryption).
    pub fn save_to_disk(
        structure: &Structure,
        output_path: &Path,
        client_version: u32,
    ) -> Result<()> {
        Self::save_to_disk_with_key(structure, output_path, client_version, KeyType::Bms)
    }

    /// Save the entire structure into a modern KMS/KMST `Data/` directory hierarchy with specified key.
    pub fn save_to_data_dir(
        structure: &Structure,
        data_dir: &Path,
        key: KeyType,
    ) -> Result<DataSaveReport> {
        let options = DataDirOptions {
            key,
            flatten_root: true,
            client_version: 400,
        };
        DataDirectorySaver::save(structure, data_dir, &options)
    }

    fn convert_node(
        node_id: NodeId,
        node: &NodeData,
        structure: &Structure,
        serializer: &PropertySerializer,
    ) -> Result<PackageNode> {
        let is_image = node.image.is_some() || node.text.ends_with(".img");

        if is_image {
            let payload = serializer.serialize_image_node(node_id)?;
            Ok(PackageNode::Image {
                name: node.text.clone(),
                payload,
            })
        } else {
            let mut children = Vec::new();
            for &child_id in &node.children {
                let child = structure.tree.get(child_id);
                children.push(Self::convert_node(child_id, child, structure, serializer)?);
            }
            Ok(PackageNode::Directory {
                name: node.text.clone(),
                children,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wz_core::node::Value;

    #[test]
    fn test_repacker_round_trip() {
        let mut structure = Structure::empty();
        let root = structure.root;

        // Create an image node: "Item.img"
        let img_id = structure.tree.add_child(root, "Item.img");
        structure.tree.get_mut(img_id).image = Some(0);

        // Add properties under "Item.img"
        let prop1 = structure.tree.add_child(img_id, "name");
        structure.tree.get_mut(prop1).value = Some(Value::Text("Red Potion".to_string()));

        let prop2 = structure.tree.add_child(img_id, "price");
        structure.tree.get_mut(prop2).value = Some(Value::Int(50));

        let client_version = 776; // odd version key
        let packed_bytes = RePacker::pack_to_bytes(&structure, client_version).unwrap();

        assert!(packed_bytes.len() > 60);
        assert_eq!(&packed_bytes[0..4], b"PKG1");

        // Now load back using wz-core parser!
        let mut reloaded = Structure::from_bytes(packed_bytes, "test.wz").unwrap();
        reloaded.extract_image(0).unwrap();
        let reloaded_root = reloaded.tree.get(reloaded.root);

        assert_eq!(reloaded_root.children.len(), 1);
        let reloaded_img = reloaded.tree.get(reloaded_root.children[0]);
        assert_eq!(reloaded_img.text, "Item.img");

        let child_names: Vec<String> = reloaded_img
            .children
            .iter()
            .map(|&c| reloaded.tree.get(c).text.clone())
            .collect();

        assert!(child_names.contains(&"name".to_string()));
        assert!(child_names.contains(&"price".to_string()));
    }

    #[test]
    fn test_repacker_kms_gms_msea_keys() {
        for key in [KeyType::Bms, KeyType::Kms, KeyType::Gms, KeyType::Msea] {
            let mut structure = Structure::empty();
            let root = structure.root;

            let img_id = structure.tree.add_child(root, "Skill.img");
            structure.tree.get_mut(img_id).image = Some(0);

            let prop_name = structure.tree.add_child(img_id, "skillName");
            structure.tree.get_mut(prop_name).value = Some(Value::Text("Flash Jump".to_string()));

            let prop_mp = structure.tree.add_child(img_id, "mpCon");
            structure.tree.get_mut(prop_mp).value = Some(Value::Int(12));

            let client_version = 100;
            let packed = RePacker::pack_to_bytes_with_key(&structure, client_version, key).unwrap();

            let mut reloaded = Structure::from_bytes(packed, "skill.wz").unwrap();
            reloaded.extract_image(0).unwrap();
            let img_node_id = reloaded.tree.get(reloaded.root).children[0];
            let reloaded_img = reloaded.tree.get(img_node_id);
            assert_eq!(reloaded_img.text, "Skill.img");

            let name_id = reloaded.tree.child(img_node_id, "skillName").unwrap();
            assert_eq!(
                reloaded.tree.get(name_id).value,
                Some(Value::Text("Flash Jump".to_string()))
            );

            let mp_id = reloaded.tree.child(img_node_id, "mpCon").unwrap();
            assert_eq!(reloaded.tree.get(mp_id).value, Some(Value::Int(12)));
        }
    }

    #[test]
    fn test_data_dir_saver_round_trip() {
        let test_dir =
            std::env::temp_dir().join(format!("wz_data_dir_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&test_dir);
        fs::create_dir_all(&test_dir).unwrap();

        let mut structure = Structure::empty();
        let root = structure.root;
        structure.tree.get_mut(root).text = "Data".to_string();

        // 1. Character/Cap/01000000.img
        let char_node = structure.tree.add_child(root, "Character");
        let cap_node = structure.tree.add_child(char_node, "Cap");
        let hat_img = structure.tree.add_child(cap_node, "01000000.img");
        structure.tree.get_mut(hat_img).image = Some(0);

        let info_node = structure.tree.add_child(hat_img, "info");
        let name_node = structure.tree.add_child(info_node, "name");
        structure.tree.get_mut(name_node).value = Some(Value::Text("Wizet Hat".to_string()));
        let price_node = structure.tree.add_child(info_node, "price");
        structure.tree.get_mut(price_node).value = Some(Value::Int(1000));

        // 2. Item/Consume/02000000.img
        let item_node = structure.tree.add_child(root, "Item");
        let consume_node = structure.tree.add_child(item_node, "Consume");
        let potion_img = structure.tree.add_child(consume_node, "02000000.img");
        structure.tree.get_mut(potion_img).image = Some(1);

        let pot_info = structure.tree.add_child(potion_img, "info");
        let pot_name = structure.tree.add_child(pot_info, "name");
        structure.tree.get_mut(pot_name).value = Some(Value::Text("Red Potion".to_string()));
        let pot_hp = structure.tree.add_child(pot_info, "recoveryHP");
        structure.tree.get_mut(pot_hp).value = Some(Value::Int(50));

        // Save as modern Data/ directory structure with KMS key
        let data_dir = test_dir.join("Data");
        let report = RePacker::save_to_data_dir(&structure, &data_dir, KeyType::Kms).unwrap();

        assert_eq!(report.images_saved, 2);
        assert!(report.directories_created >= 4); // Character, Cap, Item, Consume
        assert!(data_dir.join("Character/Cap/01000000.img").exists());
        assert!(data_dir.join("Item/Consume/02000000.img").exists());

        // Now load back with wz_core::load_directory
        let mut reloaded = wz_core::load_directory(&data_dir).unwrap();
        assert_eq!(reloaded.images.len(), 2);

        // Extract and verify both images (auto-decrypts using KMS!)
        reloaded.extract_image(0).unwrap();
        reloaded.extract_image(1).unwrap();

        // Verify tree hierarchy in reloaded structure
        let reloaded_root = reloaded.root;
        let rel_char = reloaded.tree.child(reloaded_root, "Character").unwrap();
        let rel_cap = reloaded.tree.child(rel_char, "Cap").unwrap();
        let rel_hat = reloaded.tree.child(rel_cap, "01000000.img").unwrap();
        let rel_hat_info = reloaded.tree.child(rel_hat, "info").unwrap();
        let rel_hat_name = reloaded.tree.child(rel_hat_info, "name").unwrap();
        assert_eq!(
            reloaded.tree.get(rel_hat_name).value,
            Some(Value::Text("Wizet Hat".to_string()))
        );

        let rel_item = reloaded.tree.child(reloaded_root, "Item").unwrap();
        let rel_consume = reloaded.tree.child(rel_item, "Consume").unwrap();
        let rel_pot = reloaded.tree.child(rel_consume, "02000000.img").unwrap();
        let rel_pot_info = reloaded.tree.child(rel_pot, "info").unwrap();
        let rel_pot_hp = reloaded.tree.child(rel_pot_info, "recoveryHP").unwrap();
        assert_eq!(reloaded.tree.get(rel_pot_hp).value, Some(Value::Int(50)));

        let _ = fs::remove_dir_all(&test_dir);
    }
}
