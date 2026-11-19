//! Z-Map layering and priority engine for MapleStory avatar rendering.
//!
//! MapleStory characters are assembled from multiple overlapping sprites. The visual
//! back-to-front rendering order is determined strictly by `zmap.img`.
//! Sprites with lower z-index values render underneath sprites with higher z-index values.

use std::cmp::Ordering;
use std::collections::HashMap;
use wz_core::node::NodeId;
use wz_core::tree::Tree;

/// Comprehensive fallback sequence of MapleStory Z-Map layers from back to front.
/// Lower index renders underneath higher index.
pub const MAPLESTORY_ZMAP_LAYERS: &[&str] = &[
    // Backmost layers (behind character body and background cape)
    "backMobMask",
    "backMask",
    "backPetMask",
    "backHairBelowCapNarrow",
    "backHairBelowCapWide",
    "backHairBelowCap",
    "backHairBelowHead",
    "backHair",
    "backCapAccessory",
    "backCap",
    "backWings",
    "backShield",
    "backWeaponOverHead",
    "backWeaponOverHeadNarrow",
    "backWeaponOverHeadWide",
    "backWeaponOverHeadOverMail",
    "backWeaponOverHeadOverMailNarrow",
    "backWeaponOverHeadOverMailWide",
    "backWeapon",
    "backCape",
    "capeBelowBody",
    "backBody",
    // Base character body & shadow layers
    "shadow",
    "shieldBelowBody",
    "hairBelowBody",
    "shoesBelowPants",
    "shoes",
    "pantsBelowShoes",
    "pants",
    "pantsOverShoesBelowMail",
    "mailBelowPants",
    "mail",
    "mailArmBelowHeadOverMail",
    "mailArmBelowHead",
    "body",
    // Head and facial features
    "head",
    "armBelowHead",
    "armBelowHeadOverMail",
    "mailArmOverHead",
    "hairShade",
    "hair",
    "hairOverHead",
    "earring",
    "face",
    "accessoryEyeBelowHead",
    "accessoryEye",
    "accessoryEyeOverHead",
    "accessoryFaceBelowHead",
    "accessoryFace",
    "accessoryFaceOverHead",
    "accessoryEar",
    // Cap and hair modifications
    "capAccessoryBelowCap",
    "capBelowAccessory",
    "capAccessory",
    "cap",
    "capOverHair",
    "capAccessoryOverHair",
    "hairOverCap",
    // Front equipment (cape, arms, gloves, weapons)
    "cape",
    "capeOverHead",
    "arm",
    "mailArm",
    "gloveBelowWeapon",
    "weaponBelowArm",
    "weapon",
    "weaponOverArm",
    "weaponOverBody",
    "weaponOverGlove",
    "weaponOverHand",
    "armOverHair",
    "mailArmOverHair",
    "glove",
    "gloveOverHair",
    "handBelowWeapon",
    "hand",
    "handOverHair",
    "shield",
    "shieldOverHair",
    // Forefront effects & mob masks
    "characterEnd",
    "frontMobMask",
    "frontMask",
];

/// Z-Map layering registry that assigns an integer priority to each layer name.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ZMapRegistry {
    layers: HashMap<String, i32>,
}

impl Default for ZMapRegistry {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl ZMapRegistry {
    /// Create a registry initialized with the standard MapleStory layer sequence.
    pub fn with_defaults() -> Self {
        let mut layers = HashMap::with_capacity(MAPLESTORY_ZMAP_LAYERS.len());
        for (idx, &layer) in MAPLESTORY_ZMAP_LAYERS.iter().enumerate() {
            layers.insert(layer.to_string(), idx as i32);
        }
        Self { layers }
    }

    /// Load layer priorities from a `zmap.img` WZ property node.
    ///
    /// In `zmap.img`, child nodes are listed in order from back to front.
    pub fn from_wz_node(tree: &Tree, zmap_node: NodeId) -> Self {
        let mut layers = HashMap::new();
        let children = &tree.get(zmap_node).children;

        for (idx, &child_id) in children.iter().enumerate() {
            let layer_name = &tree.get(child_id).text;
            layers.insert(layer_name.clone(), idx as i32);
        }

        if layers.is_empty() {
            Self::with_defaults()
        } else {
            Self { layers }
        }
    }

    /// Get the z-index priority of a layer name.
    ///
    /// Lower index renders underneath higher index. Unknown layers default to 999
    /// (rendered in front of standard layers).
    pub fn z_index(&self, layer: &str) -> i32 {
        self.layers.get(layer).copied().unwrap_or(999)
    }

    /// Compare the render ordering between two layer names.
    pub fn compare(&self, layer_a: &str, layer_b: &str) -> Ordering {
        self.z_index(layer_a).cmp(&self.z_index(layer_b))
    }

    /// Number of registered layers.
    pub fn len(&self) -> usize {
        self.layers.len()
    }

    /// Returns `true` if registry contains no layers.
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// Insert or override a layer's priority index.
    pub fn set_priority(&mut self, layer: impl Into<String>, priority: i32) {
        self.layers.insert(layer.into(), priority);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_zmap_priorities() {
        let zmap = ZMapRegistry::default();

        let cape_below = zmap.z_index("capeBelowBody");
        let body = zmap.z_index("body");
        let head = zmap.z_index("head");
        let hair = zmap.z_index("hair");
        let cap = zmap.z_index("cap");
        let arm = zmap.z_index("arm");
        let weapon = zmap.z_index("weapon");

        assert!(cape_below < body, "capeBelowBody should be behind body");
        assert!(body < head, "body should be behind head");
        assert!(head < hair, "head should be behind hair");
        assert!(hair < cap, "hair should be behind cap");
        assert!(body < arm, "body should be behind arm");
        assert!(
            arm <= weapon || weapon > body,
            "weapon is on or above body/arm"
        );
    }

    #[test]
    fn test_custom_zmap_node_loading() {
        let mut tree = Tree::new();
        let root = tree.alloc("root");
        let zmap_node = tree.add_child(root, "zmap.img");

        tree.add_child(zmap_node, "backLayer");
        tree.add_child(zmap_node, "middleLayer");
        tree.add_child(zmap_node, "frontLayer");

        let zmap = ZMapRegistry::from_wz_node(&tree, zmap_node);
        assert_eq!(zmap.z_index("backLayer"), 0);
        assert_eq!(zmap.z_index("middleLayer"), 1);
        assert_eq!(zmap.z_index("frontLayer"), 2);
        assert_eq!(zmap.z_index("unknown"), 999);
    }
}
