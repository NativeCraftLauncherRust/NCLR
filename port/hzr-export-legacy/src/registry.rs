//! Read the 1.12.2 block/item numeric registries from the player's own
//! client.jar bytecode. Nothing is shipped with the launcher: the jar is the
//! source of truth and this module only interprets `Block.registerBlocks`
//! and `Item.registerItems`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;

use hzr_bytecode::classfile::{
    class_name, descriptor_types, field_ref, method_ref, parse, string_constant, ClassFile,
    Constant, Member,
};
use hzr_bytecode::interp::decode;
use serde_json::{json, Map};

use crate::mapping::LegacyMapping;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyBlock {
    pub id: u16,
    pub name: String,
    pub class: String,
    pub item: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyItem {
    pub id: u16,
    pub name: String,
    pub class: String,
    pub block: Option<u16>,
}

#[derive(Debug, Clone, Default)]
pub struct LegacyRegistry {
    pub blocks: Vec<LegacyBlock>,
    pub items: Vec<LegacyItem>,
}

impl LegacyRegistry {
    pub fn block(&self, name: &str) -> Option<&LegacyBlock> {
        self.blocks.iter().find(|block| block.name == name)
    }

    pub fn item(&self, name: &str) -> Option<&LegacyItem> {
        self.items.iter().find(|item| item.name == name)
    }

    pub fn block_item_count(&self) -> usize {
        self.blocks.iter().filter(|block| block.item.is_some()).count()
    }
}

trait ClassSource {
    fn class(&mut self, name: &str) -> Result<ClassFile, String>;
}

struct JarClasses {
    archive: zip::ZipArchive<File>,
}

impl JarClasses {
    fn open(jar: &Path) -> Result<Self, String> {
        let file = File::open(jar).map_err(|error| format!("open {}: {error}", jar.display()))?;
        let archive = zip::ZipArchive::new(file)
            .map_err(|error| format!("read zip {}: {error}", jar.display()))?;
        Ok(Self { archive })
    }
}

impl ClassSource for JarClasses {
    fn class(&mut self, name: &str) -> Result<ClassFile, String> {
        let entry = format!("{name}.class");
        let mut file = self
            .archive
            .by_name(&entry)
            .map_err(|error| format!("missing {entry} in client.jar: {error}"))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|error| format!("read {entry}: {error}"))?;
        parse(&bytes).map_err(|error| format!("parse {entry}: {error}"))
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Int(i32),
    Float(f32),
    Str(String),
    Obj { class: String },
    BlockField(String),
    Array,
    Other,
}

impl Value {
    fn as_int(&self, context: &str) -> Result<i32, String> {
        match self {
            Value::Int(value) => Ok(*value),
            other => Err(format!("{context}: expected int, got {other:?}")),
        }
    }

    fn as_string(&self, context: &str) -> Result<String, String> {
        match self {
            Value::Str(value) => Ok(value.clone()),
            other => Err(format!("{context}: expected string, got {other:?}")),
        }
    }

    fn as_class(&self, context: &str) -> Result<String, String> {
        match self {
            Value::Obj { class } => Ok(class.clone()),
            other => Err(format!("{context}: expected object, got {other:?}")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    Block {
        id: i32,
        name: String,
        class: String,
    },
    BlockItemDefault {
        block_field: String,
    },
    BlockItemCustom {
        block_field: String,
        class: String,
    },
    ItemDirect {
        id: i32,
        name: String,
        class: String,
    },
}

struct Machine<'a> {
    mapping: &'a LegacyMapping,
    block_fields: &'a BTreeMap<String, String>,
    constants: &'a [Constant],
    stack: Vec<Value>,
    locals: BTreeMap<usize, Value>,
    events: Vec<Event>,
    block_mode: bool,
}

impl<'a> Machine<'a> {
    fn new(
        mapping: &'a LegacyMapping,
        block_fields: &'a BTreeMap<String, String>,
        constants: &'a [Constant],
        block_mode: bool,
    ) -> Self {
        Self {
            mapping,
            block_fields,
            constants,
            stack: Vec::new(),
            locals: BTreeMap::new(),
            events: Vec::new(),
            block_mode,
        }
    }

    fn push(&mut self, value: Value) {
        self.stack.push(value);
    }

    fn pop(&mut self, context: &str) -> Result<Value, String> {
        self.stack
            .pop()
            .ok_or_else(|| format!("{context}: operand stack underflow"))
    }

    fn pop_args(&mut self, descriptor: &str, context: &str) -> Result<Vec<Value>, String> {
        let end = descriptor
            .find(')')
            .ok_or_else(|| format!("{context}: bad descriptor {descriptor}"))?;
        let params = descriptor_types(&descriptor[..end]);
        let mut values = Vec::with_capacity(params.len());
        for param in params.iter().rev() {
            let slots = if param == "J" || param == "D" { 2 } else { 1 };
            let mut value = Value::Other;
            for slot in 0..slots {
                let popped = self.pop(context)?;
                if slot + 1 == slots {
                    value = popped;
                }
            }
            values.push(value);
        }
        values.reverse();
        Ok(values)
    }

    fn push_return(&mut self, descriptor: &str, receiver: Option<Value>) {
        let result = descriptor
            .split_once(')')
            .map(|(_, result)| result)
            .unwrap_or("V");
        match result {
            "V" => {}
            "J" | "D" => {
                self.push(Value::Other);
                self.push(Value::Other);
            }
            _ if result.starts_with('L') || result.starts_with('[') => {
                if let Some(value @ Value::Obj { .. }) = receiver {
                    self.push(value);
                } else {
                    self.push(Value::Other);
                }
            }
            _ => self.push(Value::Other),
        }
    }

    fn load(&mut self, slot: usize) {
        self.push(
            self.locals
                .get(&slot)
                .cloned()
                .unwrap_or(Value::Other),
        );
    }

    fn store(&mut self, slot: usize, value: Value) {
        self.locals.insert(slot, value);
    }

    fn get_static(&mut self, index: usize) {
        let value = field_ref(self.constants, index)
            .map(|(class, name, _)| {
                if class == self.mapping.block_class
                    && name == self.mapping.block_air_location_field
                {
                    Value::Str("air".to_string())
                } else if class == self.mapping.blocks_class
                    && self.block_fields.contains_key(&name)
                {
                    Value::BlockField(name)
                } else {
                    Value::Other
                }
            })
            .unwrap_or(Value::Other);
        self.push(value);
    }

    fn constant(&mut self, index: usize, wide: bool) {
        if wide {
            self.push(Value::Other);
            self.push(Value::Other);
            return;
        }
        let value = match self.constants.get(index) {
            Some(Constant::String(_)) => string_constant(self.constants, index)
                .map(Value::Str)
                .unwrap_or(Value::Other),
            Some(Constant::Utf8(text)) => Value::Str(text.clone()),
            Some(Constant::Integer(value)) => Value::Int(*value),
            Some(Constant::Float(value)) => Value::Float(*value),
            Some(Constant::Long(_)) | Some(Constant::Double(_)) => {
                self.push(Value::Other);
                Value::Other
            }
            _ => Value::Other,
        };
        self.push(value);
    }

    fn invoke(&mut self, opcode: u8, index: usize) -> Result<(), String> {
        let (class, name, descriptor) = match (opcode, method_ref(self.constants, index)) {
            (_, Some(reference)) => reference,
            (_, None) => {
                return Err(format!("unresolved method constant #{index}"));
            }
        };
        if opcode == 0xb8 {
            let args = self.pop_args(&descriptor, &format!("{class}.{name}"))?;
            if self.block_mode {
                if self.mapping.block_register_by_name.matches(&class, &name, &descriptor)
                    || self
                        .mapping
                        .block_register_by_location
                        .matches(&class, &name, &descriptor)
                {
                    let id = args
                        .first()
                        .ok_or("Block.registerBlock: missing id argument")?
                        .as_int("Block.registerBlock id")?;
                    let block_name = args
                        .get(1)
                        .ok_or("Block.registerBlock: missing name argument")?
                        .as_string("Block.registerBlock name")?;
                    let block_class = args
                        .get(2)
                        .ok_or("Block.registerBlock: missing block argument")?
                        .as_class("Block.registerBlock block")?;
                    self.events.push(Event::Block {
                        id,
                        name: normalize_name(&block_name),
                        class: block_class,
                    });
                    return Ok(());
                }
            } else {
                if self
                    .mapping
                    .item_register_block_default
                    .matches(&class, &name, &descriptor)
                {
                    let block_field = match args.first() {
                        Some(Value::BlockField(field)) => field.clone(),
                        other => {
                            return Err(format!(
                                "Item.registerItemBlock default: missing block field, got {other:?}"
                            ));
                        }
                    };
                    self.events.push(Event::BlockItemDefault { block_field });
                    return Ok(());
                }
                if self
                    .mapping
                    .item_register_block_custom
                    .matches(&class, &name, &descriptor)
                {
                    let block_field = match args.first() {
                        Some(Value::BlockField(field)) => field.clone(),
                        other => {
                            return Err(format!(
                                "Item.registerItemBlock custom: missing block field, got {other:?}"
                            ));
                        }
                    };
                    let item_class = args
                        .get(1)
                        .ok_or("Item.registerItemBlock custom: missing item argument")?
                        .as_class("Item.registerItemBlock custom item")?;
                    self.events.push(Event::BlockItemCustom {
                        block_field,
                        class: item_class,
                    });
                    return Ok(());
                }
                if self
                    .mapping
                    .item_register_by_name
                    .matches(&class, &name, &descriptor)
                    || self
                        .mapping
                        .item_register_by_location
                        .matches(&class, &name, &descriptor)
                {
                    let id = args
                        .first()
                        .ok_or("Item.registerItem: missing id argument")?
                        .as_int("Item.registerItem id")?;
                    let item_name = args
                        .get(1)
                        .ok_or("Item.registerItem: missing name argument")?
                        .as_string("Item.registerItem name")?;
                    let item_class = args
                        .get(2)
                        .ok_or("Item.registerItem: missing item argument")?
                        .as_class("Item.registerItem item")?;
                    self.events.push(Event::ItemDirect {
                        id,
                        name: normalize_name(&item_name),
                        class: item_class,
                    });
                    return Ok(());
                }
            }
            self.push_return(&descriptor, None);
            return Ok(());
        }

        let args = self.pop_args(&descriptor, &format!("{class}.{name}"))?;
        if opcode == 0xb7 {
            let receiver = self.pop(&format!("{class}.{name}"))?;
            if name == "<init>" && class == "nf" && matches!(receiver, Value::Obj { .. }) {
                if let Some(Value::Str(location)) = args.first() {
                    let normalized = normalize_name(location);
                    for value in self.stack.iter_mut() {
                        if matches!(value, Value::Obj { class } if class == "nf") {
                            *value = Value::Str(normalized.clone());
                        }
                    }
                }
            }
            return Ok(());
        }
        let receiver = if opcode == 0xb6 || opcode == 0xb9 {
            Some(self.pop(&format!("{class}.{name}"))?)
        } else {
            None
        };
        self.push_return(&descriptor, receiver);
        Ok(())
    }

    fn run(&mut self, member: &Member) -> Result<(), String> {
        let code = member
            .code
            .as_ref()
            .ok_or_else(|| format!("method {} has no Code attribute", member.name))?;
        for instruction in decode(&code.bytes) {
            let opcode = instruction.opcode;
            match opcode {
                0x00 => {}
                0x01 => self.push(Value::Other),
                0x02..=0x08 => self.push(Value::Int((opcode as i32) - 3)),
                0x09..=0x0a => {
                    self.push(Value::Other);
                    self.push(Value::Other);
                }
                0x0b..=0x0d => self.push(Value::Float((opcode as f32) - 0x0b as f32)),
                0x0e..=0x0f => {
                    self.push(Value::Other);
                    self.push(Value::Other);
                }
                0x10 | 0x11 => {
                    let value = instruction.immediate.ok_or("push without immediate")?;
                    self.push(Value::Int(value));
                }
                0x12..=0x13 => {
                    let index = instruction.index.ok_or("ldc without index")?;
                    self.constant(index, false);
                }
                0x14 => {
                    let index = instruction.index.ok_or("ldc2_w without index")?;
                    self.constant(index, true);
                }
                0x15 | 0x16 | 0x17 | 0x18 | 0x19 => {
                    let slot = instruction.index.ok_or("load without slot")?;
                    self.load(slot);
                }
                0x1a..=0x2d => {
                    self.load(((opcode - 0x1a) % 4) as usize);
                }
                0x2e..=0x35 => {
                    self.pop("array load")?;
                    self.pop("array load")?;
                    self.push(Value::Other);
                }
                0xbe => {
                    self.pop("arraylength")?;
                    self.push(Value::Other);
                }
                0x36 | 0x37 | 0x38 | 0x39 | 0x3a => {
                    let slot = instruction.index.ok_or("store without slot")?;
                    let value = self.pop("store")?;
                    self.store(slot, value);
                }
                0x3b..=0x4e => {
                    let base = match opcode {
                        0x3b..=0x3e => 0x3b,
                        0x3f..=0x42 => 0x3f,
                        0x43..=0x46 => 0x43,
                        0x47..=0x4a => 0x47,
                        _ => 0x4b,
                    };
                    let slot = ((opcode - base) % 4) as usize;
                    let value = self.pop("store")?;
                    self.store(slot, value);
                }
                0x4f..=0x56 => {
                    self.pop("array store")?;
                    self.pop("array store")?;
                    self.pop("array store")?;
                }
                0x57 => {
                    self.pop("pop")?;
                }
                0x58 => {
                    self.pop("pop2")?;
                    self.pop("pop2")?;
                }
                0x59 => {
                    let value = self.pop("dup")?;
                    self.push(value.clone());
                    self.push(value);
                }
                0x5a => {
                    let first = self.pop("dup_x1")?;
                    let second = self.pop("dup_x1")?;
                    self.push(first.clone());
                    self.push(second);
                    self.push(first);
                }
                0x5b => {
                    let first = self.pop("dup_x2")?;
                    let second = self.pop("dup_x2")?;
                    let third = self.pop("dup_x2")?;
                    self.push(first.clone());
                    self.push(third);
                    self.push(second);
                    self.push(first);
                }
                0x5c => {
                    let first = self.pop("dup2")?;
                    let second = self.pop("dup2")?;
                    self.push(second.clone());
                    self.push(first.clone());
                    self.push(second);
                    self.push(first);
                }
                0x5f => {
                    let first = self.pop("swap")?;
                    let second = self.pop("swap")?;
                    self.push(first);
                    self.push(second);
                }
                0x60..=0x73 => {
                    self.pop("binary arithmetic")?;
                    self.pop("binary arithmetic")?;
                    self.push(Value::Other);
                }
                0x74..=0x77 => {
                    self.pop("unary arithmetic")?;
                    self.push(Value::Other);
                }
                0x78..=0x83 => {
                    self.pop("shift")?;
                    self.pop("shift")?;
                    self.push(Value::Other);
                }
                0x84 => {}
                0x85..=0x93 => {
                    self.pop("conversion")?;
                    self.push(Value::Other);
                }
                0x94..=0x98 => {
                    self.pop("comparison")?;
                    self.pop("comparison")?;
                    self.push(Value::Other);
                }
                0x99..=0xa8 | 0xc6 | 0xc7 | 0xaa | 0xab => break,
                0xac..=0xb1 => break,
                0xb2 => {
                    let index = instruction.index.ok_or("getstatic without index")?;
                    self.get_static(index);
                }
                0xb3 => {
                    self.pop("putstatic")?;
                }
                0xb4 => {
                    self.pop("getfield")?;
                    self.push(Value::Other);
                }
                0xb5 => {
                    self.pop("putfield")?;
                    self.pop("putfield")?;
                }
                0xb6 | 0xb7 | 0xb8 | 0xb9 => {
                    let index = instruction.index.ok_or("invoke without index")?;
                    self.invoke(opcode, index)?;
                }
                0xbb => {
                    let index = instruction.index.ok_or("new without index")?;
                    self.push(Value::Obj {
                        class: class_name(self.constants, index),
                    });
                }
                0xbc | 0xbd => {
                    self.pop("array allocation")?;
                    self.push(Value::Array);
                }
                0xbf => return Err("encountered athrow while scanning registry bytecode".into()),
                0xc0 => {
                    let value = self.pop("checkcast")?;
                    self.push(value);
                }
                0xc1 => {
                    self.pop("instanceof")?;
                    self.push(Value::Other);
                }
                0xc2 | 0xc3 => {}
                0xc4 => {
                    return Err("wide local instruction is not supported in registry scan".into());
                }
                0xc5 => {
                    return Err("multianewarray is not supported in registry scan".into());
                }
                other => {
                    return Err(format!(
                        "unsupported opcode 0x{other:02x} in {}",
                        member.name
                    ));
                }
            }
        }
        Ok(())
    }
}

fn normalize_name(raw: &str) -> String {
    raw.strip_prefix("minecraft:").unwrap_or(raw).to_string()
}

fn method<'a>(class: &'a ClassFile, key: &crate::mapping::MethodKey) -> Result<&'a Member, String> {
    class
        .methods
        .iter()
        .find(|member| member.name == key.name && member.descriptor == key.descriptor)
        .ok_or_else(|| {
            format!(
                "missing method {}.{}{} ({})",
                class.name, key.name, key.descriptor, "mapping anchor mismatch"
            )
        })
}

fn parse_block_fields(
    class: &ClassFile,
    mapping: &LegacyMapping,
) -> Result<BTreeMap<String, String>, String> {
    let clinit = class
        .method("<clinit>")
        .ok_or("Blocks class has no <clinit>")?;
    let code = clinit
        .code
        .as_ref()
        .ok_or("Blocks.<clinit> has no Code attribute")?;
    let mut pending_name: Option<String> = None;
    let mut awaiting_field: Option<String> = None;
    let mut fields = BTreeMap::new();
    for instruction in decode(&code.bytes) {
        match instruction.opcode {
            0x12 | 0x13 => {
                if let Some(index) = instruction.index {
                    if let Some(name) = string_constant(&class.constants, index) {
                        pending_name = Some(normalize_name(&name));
                    }
                }
            }
            0xb8 => {
                if let Some(index) = instruction.index {
                    if let Some((call_class, name, descriptor)) =
                        method_ref(&class.constants, index)
                    {
                        if mapping
                            .blocks_lookup
                            .matches(&call_class, &name, &descriptor)
                        {
                            awaiting_field = pending_name.take();
                        } else {
                            pending_name = None;
                        }
                    }
                }
            }
            0xb3 => {
                if let Some(index) = instruction.index {
                    if let Some((field_class, field_name, _)) =
                        field_ref(&class.constants, index)
                    {
                        if field_class == mapping.blocks_class {
                            if let Some(name) = awaiting_field.take() {
                                if fields.insert(field_name.clone(), name).is_some() {
                                    return Err(format!(
                                        "Blocks.<clinit> assigns field {field_name} twice"
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if fields.is_empty() {
        return Err("no Blocks fields found in <clinit>".into());
    }
    Ok(fields)
}

fn read_blocks(
    source: &mut dyn ClassSource,
    mapping: &LegacyMapping,
) -> Result<(Vec<LegacyBlock>, BTreeMap<String, String>), String> {
    let blocks_class = source.class(mapping.blocks_class)?;
    let block_fields = parse_block_fields(&blocks_class, mapping)?;
    let block_class = source.class(mapping.block_class)?;
    let register = method(&block_class, &mapping.block_register_blocks)?;
    let mut machine = Machine::new(mapping, &block_fields, &block_class.constants, true);
    machine.run(register)?;
    let mut blocks = Vec::new();
    for event in machine.events {
        match event {
            Event::Block { id, name, class } => {
                if !(0..=255).contains(&id) {
                    return Err(format!("block id {id} for {name} is outside 0..=255"));
                }
                validate_name("block", &name)?;
                blocks.push(LegacyBlock {
                    id: id as u16,
                    name,
                    class,
                    item: None,
                });
            }
            other => return Err(format!("unexpected event while reading blocks: {other:?}")),
        }
    }
    blocks.sort_by_key(|block| block.id);
    for pair in blocks.windows(2) {
        if pair[0].id == pair[1].id {
            return Err(format!(
                "duplicate block id {} ({} and {})",
                pair[0].id, pair[0].name, pair[1].name
            ));
        }
        if pair[0].name == pair[1].name {
            return Err(format!(
                "duplicate block name {} (ids {} and {})",
                pair[0].name, pair[0].id, pair[1].id
            ));
        }
    }
    Ok((blocks, block_fields))
}

fn read_items(
    source: &mut dyn ClassSource,
    mapping: &LegacyMapping,
    block_fields: &BTreeMap<String, String>,
    blocks: &mut [LegacyBlock],
) -> Result<Vec<LegacyItem>, String> {
    let block_ids: BTreeMap<String, u16> = blocks
        .iter()
        .map(|block| (block.name.clone(), block.id))
        .collect();
    let item_class = source.class(mapping.item_class)?;
    let register = method(&item_class, &mapping.item_register_items)?;
    let mut machine = Machine::new(mapping, block_fields, &item_class.constants, false);
    machine.run(register)?;
    let mut items = Vec::new();
    for event in machine.events {
        match event {
            Event::BlockItemDefault { block_field } => {
                let block_name = block_fields.get(&block_field).ok_or_else(|| {
                    format!("default block item references unknown field {block_field}")
                })?;
                let id = *block_ids
                    .get(block_name)
                    .ok_or_else(|| format!("default block item references unknown block {block_name}"))?;
                items.push(LegacyItem {
                    id,
                    name: block_name.clone(),
                    class: mapping.item_block_class.to_string(),
                    block: Some(id),
                });
            }
            Event::BlockItemCustom { block_field, class } => {
                let block_name = block_fields.get(&block_field).ok_or_else(|| {
                    format!("custom block item references unknown field {block_field}")
                })?;
                let id = *block_ids
                    .get(block_name)
                    .ok_or_else(|| format!("custom block item references unknown block {block_name}"))?;
                items.push(LegacyItem {
                    id,
                    name: block_name.clone(),
                    class,
                    block: Some(id),
                });
            }
            Event::ItemDirect { id, name, class } => {
                if !(0..=65535).contains(&id) {
                    return Err(format!("item id {id} for {name} is outside 0..=65535"));
                }
                validate_name("item", &name)?;
                items.push(LegacyItem {
                    id: id as u16,
                    name,
                    class,
                    block: None,
                });
            }
            other => return Err(format!("unexpected event while reading items: {other:?}")),
        }
    }
    items.sort_by_key(|item| item.id);
    for pair in items.windows(2) {
        if pair[0].id == pair[1].id {
            return Err(format!(
                "duplicate item id {} ({} and {})",
                pair[0].id, pair[0].name, pair[1].name
            ));
        }
        if pair[0].name == pair[1].name {
            return Err(format!(
                "duplicate item name {} (ids {} and {})",
                pair[0].name, pair[0].id, pair[1].id
            ));
        }
    }
    for item in &items {
        if let Some(block_id) = item.block {
            let block = blocks
                .iter_mut()
                .find(|block| block.id == block_id)
                .ok_or_else(|| format!("block item {} references missing block {}", item.name, block_id))?;
            if block.item.is_some_and(|existing| existing != item.id) {
                return Err(format!("block {} has two item ids", block.name));
            }
            block.item = Some(item.id);
        }
    }
    Ok(items)
}

fn validate_name(kind: &str, name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_')
    {
        return Err(format!("invalid {kind} registry name {name:?}"));
    }
    Ok(())
}

fn validate_vanilla_1_12_2(registry: &LegacyRegistry) -> Result<(), String> {
    if registry.blocks.len() != 254 {
        return Err(format!(
            "expected 254 blocks in vanilla 1.12.2, got {}",
            registry.blocks.len()
        ));
    }
    for (id, name) in [
        (0, "air"),
        (1, "stone"),
        (2, "grass"),
        (3, "dirt"),
        (4, "cobblestone"),
        (217, "structure_void"),
        (218, "observer"),
        (251, "concrete"),
        (252, "concrete_powder"),
        (255, "structure_block"),
    ] {
        match registry.blocks.iter().find(|block| block.id == id) {
            Some(block) if block.name == name => {}
            Some(block) => {
                return Err(format!(
                    "block id {id} anchor mismatch: expected {name}, got {}",
                    block.name
                ));
            }
            None => return Err(format!("missing block anchor id {id} {name}")),
        }
    }
    for missing in [253u16, 254u16] {
        if registry.blocks.iter().any(|block| block.id == missing) {
            return Err(format!("vanilla 1.12.2 must not register block id {missing}"));
        }
    }
    let block_items = registry.block_item_count();
    let direct_items = registry.items.len().saturating_sub(block_items);
    if registry.items.len() != 411 || block_items != 202 || direct_items != 209 {
        return Err(format!(
            "expected 411 items (202 block items + 209 direct), got {} ({} + {})",
            registry.items.len(),
            block_items,
            direct_items
        ));
    }
    for (name, id) in [
        ("air", 0u16),
        ("stone", 1),
        ("iron_shovel", 256),
        ("record_13", 2256),
        ("record_wait", 2267),
    ] {
        match registry.item(name) {
            Some(item) if item.id == id => {}
            Some(item) => {
                return Err(format!(
                    "item {name} anchor mismatch: expected id {id}, got {}",
                    item.id
                ));
            }
            None => return Err(format!("missing item anchor {name}")),
        }
    }
    if registry.item("record_wait").is_some_and(|item| item.block.is_some()) {
        return Err("record_wait must be a direct item".into());
    }
    if registry
        .item("stone")
        .is_some_and(|item| item.block != Some(1) || item.class != "aiz")
    {
        return Err(format!("stone block item anchor mismatch: {:?}", registry.item("stone")));
    }
    Ok(())
}

fn read_registry(
    source: &mut dyn ClassSource,
    mapping: &LegacyMapping,
) -> Result<LegacyRegistry, String> {
    let (mut blocks, block_fields) = read_blocks(source, mapping)?;
    let items = read_items(source, mapping, &block_fields, &mut blocks)?;
    let registry = LegacyRegistry { blocks, items };
    validate_vanilla_1_12_2(&registry)?;
    Ok(registry)
}

/// Read and validate the vanilla 1.12.2 block/item registries from a local
/// client.jar. The caller must have already verified the jar SHA-1.
pub fn export_1_12_2(jar: &Path) -> Result<LegacyRegistry, String> {
    let mut classes = JarClasses::open(jar)?;
    read_registry(&mut classes, &crate::mapping::MCP_STABLE_39_1_12_2)
}

/// Write `registries.json` (the two registries read so far) and a small
/// `legacy-export.json` progress document. This is the first slice of M2;
/// block states, behaviours, worldgen and runtime tables are still pending,
/// so the launcher gate must stay closed.
pub fn write_registry_tables(out: &Path, registry: &LegacyRegistry) -> Result<(), String> {
    let mut block_entries = Map::new();
    for block in &registry.blocks {
        block_entries.insert(
            format!("minecraft:{}", block.name),
            json!({ "protocol_id": block.id }),
        );
    }
    let mut item_entries = Map::new();
    for item in &registry.items {
        item_entries.insert(
            format!("minecraft:{}", item.name),
            json!({ "protocol_id": item.id }),
        );
    }
    let document = json!({
        "minecraft:block": {
            "default": "minecraft:air",
            "entries": block_entries,
        },
        "minecraft:item": {
            "default": "minecraft:air",
            "entries": item_entries,
        },
    });
    let bytes = serde_json::to_vec_pretty(&document)
        .map_err(|error| format!("serialize registries.json: {error}"))?;
    std::fs::write(out.join("registries.json"), bytes)
        .map_err(|error| format!("write registries.json: {error}"))?;

    let mut block_classes = BTreeSet::new();
    for block in &registry.blocks {
        block_classes.insert(block.class.clone());
    }
    let meta = json!({
        "minecraft": "1.12.2",
        "protocol": 340,
        "mapping": crate::mapping::MCP_STABLE_39_1_12_2.source,
        "registries": {
            "minecraft:block": registry.blocks.len(),
            "minecraft:item": registry.items.len(),
        },
        "block_items": registry.block_item_count(),
        "direct_items": registry.items.len() - registry.block_item_count(),
        "block_class_count": block_classes.len(),
        "partial": true,
        "note": "M2 slice 1: block/item numeric registries from player's official client.jar bytecode; block states, behaviours, worldgen, entities and runtime are not exported yet",
    });
    let meta_bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|error| format!("serialize legacy-export.json: {error}"))?;
    std::fs::write(out.join("legacy-export.json"), meta_bytes)
        .map_err(|error| format!("write legacy-export.json: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::MCP_STABLE_39_1_12_2;
    use serde_json::Value as Json;

    #[test]
    fn mapping_anchor_keys_are_stable() {
        assert_eq!(MCP_STABLE_39_1_12_2.block_class, "aow");
        assert_eq!(MCP_STABLE_39_1_12_2.blocks_class, "aox");
        assert_eq!(MCP_STABLE_39_1_12_2.item_class, "ain");
        assert_eq!(MCP_STABLE_39_1_12_2.item_block_class, "ahb");
        assert!(MCP_STABLE_39_1_12_2.block_register_blocks.matches("aow", "w", "()V"));
        assert!(MCP_STABLE_39_1_12_2
            .block_register_by_name
            .matches("aow", "a", "(ILjava/lang/String;Laow;)V"));
        assert!(MCP_STABLE_39_1_12_2
            .item_register_block_default
            .matches("ain", "b", "(Laow;)V"));
        assert!(MCP_STABLE_39_1_12_2
            .item_register_by_name
            .matches("ain", "a", "(ILjava/lang/String;Lain;)V"));
    }

    #[test]
    fn official_1_12_2_registry_anchors_when_jar_is_available() {
        let path = std::env::var_os("MC_1122_JAR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("/tmp/mc1122/client.jar"));
        if !path.is_file() {
            return;
        }
        let registry = export_1_12_2(&path).expect("official 1.12.2 registries parse");
        assert_eq!(registry.blocks.len(), 254);
        assert_eq!(registry.items.len(), 411);
        assert_eq!(registry.block_item_count(), 202);
        assert_eq!(registry.block("air").map(|block| block.id), Some(0));
        assert_eq!(registry.block("observer").map(|block| block.id), Some(218));
        assert_eq!(registry.block("structure_block").map(|block| block.id), Some(255));
        assert!(registry.block("air").is_some_and(|block| block.item == Some(0)));
        assert!(registry.block("water").is_some_and(|block| block.item.is_none()));
        assert_eq!(registry.item("iron_shovel").map(|item| item.id), Some(256));
        assert_eq!(registry.item("record_13").map(|item| item.id), Some(2256));
        assert_eq!(registry.item("record_wait").map(|item| item.id), Some(2267));
        assert!(registry.item("stone").is_some_and(|item| {
            item.id == 1 && item.block == Some(1) && item.class == "aiz"
        }));
    }

    #[test]
    fn write_registry_tables_emits_26_3_shape_for_1_12_2() {
        let mut registry = LegacyRegistry::default();
        registry.blocks.push(LegacyBlock {
            id: 0,
            name: "air".into(),
            class: "aom".into(),
            item: Some(0),
        });
        registry.blocks.push(LegacyBlock {
            id: 1,
            name: "stone".into(),
            class: "aow".into(),
            item: Some(1),
        });
        registry.items.push(LegacyItem {
            id: 0,
            name: "air".into(),
            class: "ahb".into(),
            block: Some(0),
        });
        registry.items.push(LegacyItem {
            id: 1,
            name: "stone".into(),
            class: "ahb".into(),
            block: Some(1),
        });
        registry.items.push(LegacyItem {
            id: 256,
            name: "iron_shovel".into(),
            class: "ajn".into(),
            block: None,
        });
        let out = std::env::temp_dir().join(format!(
            "nclr-legacy-registry-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&out).expect("create temp output");
        write_registry_tables(&out, &registry).expect("write tables");
        let document: Json = serde_json::from_slice(
            &std::fs::read(out.join("registries.json")).expect("read registries"),
        )
        .expect("parse registries");
        assert_eq!(document["minecraft:block"]["default"], "minecraft:air");
        assert_eq!(document["minecraft:block"]["entries"]["minecraft:stone"]["protocol_id"], 1);
        assert_eq!(
            document["minecraft:item"]["entries"]["minecraft:iron_shovel"]["protocol_id"],
            256
        );
        let meta: Json = serde_json::from_slice(
            &std::fs::read(out.join("legacy-export.json")).expect("read meta"),
        )
        .expect("parse meta");
        assert_eq!(meta["minecraft"], "1.12.2");
        assert_eq!(meta["protocol"], 340);
        assert_eq!(meta["partial"], true);
        std::fs::remove_dir_all(&out).expect("remove temp output");
    }
}