//! Anchors for the vanilla Minecraft 1.12.2 obfuscated runtime.
//!
//! These symbols were verified against the official 1.12.2 client.jar
//! (SHA-1 0f275bc1547d01fa5f56ba34bdc87d981ee12daf) with MCP
//! stable_39-1.12 / MCPConfig 1.12.2 joined.tsrg. This table is deliberately
//! tiny: it is an anchor set for the exporter, not a redistributed MCP mapping.

/// One method anchor: (obfuscated class, method name, descriptor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MethodKey {
    pub class: &'static str,
    pub name: &'static str,
    pub descriptor: &'static str,
}

impl MethodKey {
    pub fn matches(&self, class: &str, name: &str, descriptor: &str) -> bool {
        self.class == class && self.name == name && self.descriptor == descriptor
    }
}

/// Mapping anchors needed to read block and item registry setup from the
/// obfuscated 1.12.2 client classes.
#[derive(Debug, Clone, Copy)]
pub struct LegacyMapping {
    pub source: &'static str,
    pub block_class: &'static str,
    pub blocks_class: &'static str,
    pub block_air_location_field: &'static str,
    pub block_register_blocks: MethodKey,
    pub block_register_by_name: MethodKey,
    pub block_register_by_location: MethodKey,
    pub blocks_lookup: MethodKey,
    pub item_class: &'static str,
    pub item_block_class: &'static str,
    pub item_register_items: MethodKey,
    pub item_register_by_name: MethodKey,
    pub item_register_by_location: MethodKey,
    pub item_register_block_default: MethodKey,
    pub item_register_block_custom: MethodKey,
}

/// MCP stable_39-1.12 / 1.12.2 anchors. These are constants checked against
/// the official client.jar; a different jar version must not use this route.
pub const MCP_STABLE_39_1_12_2: LegacyMapping = LegacyMapping {
    source: "MCP stable_39-1.12 + MCPConfig 1.12.2 joined.tsrg (minimal anchors, official 1.12.2 client.jar SHA-1 0f275bc1547d01fa5f56ba34bdc87d981ee12daf)",
    block_class: "aow",
    blocks_class: "aox",
    block_air_location_field: "a",
    block_register_blocks: MethodKey {
        class: "aow",
        name: "w",
        descriptor: "()V",
    },
    block_register_by_name: MethodKey {
        class: "aow",
        name: "a",
        descriptor: "(ILjava/lang/String;Laow;)V",
    },
    block_register_by_location: MethodKey {
        class: "aow",
        name: "a",
        descriptor: "(ILnf;Laow;)V",
    },
    blocks_lookup: MethodKey {
        class: "aox",
        name: "a",
        descriptor: "(Ljava/lang/String;)Laow;",
    },
    item_class: "ain",
    item_block_class: "ahb",
    item_register_items: MethodKey {
        class: "ain",
        name: "t",
        descriptor: "()V",
    },
    item_register_by_name: MethodKey {
        class: "ain",
        name: "a",
        descriptor: "(ILjava/lang/String;Lain;)V",
    },
    item_register_by_location: MethodKey {
        class: "ain",
        name: "a",
        descriptor: "(ILnf;Lain;)V",
    },
    item_register_block_default: MethodKey {
        class: "ain",
        name: "b",
        descriptor: "(Laow;)V",
    },
    item_register_block_custom: MethodKey {
        class: "ain",
        name: "a",
        descriptor: "(Laow;Lain;)V",
    },
};