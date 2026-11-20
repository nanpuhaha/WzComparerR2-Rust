//! High-level WZ archive repacker and disk serializer pipeline.

use std::fs;
use std::path::Path;
use wz_core::node::{NodeData, NodeId};
use wz_core::Structure;

use crate::error::Result;
use crate::repacker::package_writer::{build_pkg1_archive, PackageNode, DEFAULT_HEADER_LEN};
use crate::repacker::serializer::PropertySerializer;

/// WZ package repacker transforming in-memory property trees into valid WZ files.
pub struct RePacker;

impl RePacker {
    /// Pack a `Structure` tree into a PKG1 byte vector for the given client version.
    pub fn pack_to_bytes(structure: &Structure, client_version: u32) -> Result<Vec<u8>> {
        let serializer = PropertySerializer::new(structure);
        let root_node = structure.tree.get(structure.root);

        let mut package_nodes = Vec::new();
        for &child_id in &root_node.children {
            let child = structure.tree.get(child_id);
            let pkg_node = Self::convert_node(child_id, child, structure, &serializer)?;
            package_nodes.push(pkg_node);
        }

        build_pkg1_archive(&package_nodes, client_version, DEFAULT_HEADER_LEN)
    }

    /// Save the packed WZ archive to disk.
    pub fn save_to_disk(
        structure: &Structure,
        output_path: &Path,
        client_version: u32,
    ) -> Result<()> {
        let bytes = Self::pack_to_bytes(structure, client_version)?;
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(output_path, bytes)?;
        Ok(())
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
}
