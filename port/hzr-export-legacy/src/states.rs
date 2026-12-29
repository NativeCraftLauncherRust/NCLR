//! Read the 1.12.2 block state schema, property values, default states and
//! metadata mapping from the player's own client.jar bytecode.
//!
//! The 1.12.2 client describes these with ordinary Java classes:
//! `Block.createBlockState` lists `IProperty` fields, the property classes are
//! built in static initializers, and each block subclass implements
//! `getStateFromMeta` / `getMetaFromState`. This module interprets the small
//! bytecode subset those methods use, so no Mojang class, data table or
//! obfuscation dump is shipped with the launcher.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::rc::Rc;

use hzr_bytecode::classfile::{
    class_name, descriptor_types, field_ref, method_ref, parse, string_constant, ClassFile,
    Constant, Member,
};
use serde_json::{json, Map, Value as Json};

use crate::registry::LegacyRegistry;

const PROPERTY_DESCRIPTORS: [&str; 5] = ["Laxf;", "Laxg;", "Laxh;", "Laxi;", "Laxj;"];
const STEP_LIMIT: usize = 2_000_000;
const CALL_DEPTH_LIMIT: usize = 48;

#[derive(Debug, Clone)]
struct Op {
    offset: usize,
    code: u8,
    index: Option<usize>,
    immediate: Option<i32>,
    target: Option<usize>,
    switch: Option<Switch>,
}

#[derive(Debug, Clone)]
struct Switch {
    default: usize,
    cases: Vec<(i32, usize)>,
}

fn op_len(code: &[u8], at: usize) -> Result<(usize, Option<usize>, Option<i32>, Option<i32>, Option<Switch>), String> {
    if at >= code.len() {
        return Err("bytecode overrun".into());
    }
    let opcode = code[at];
    let mut index = None;
    let mut immediate = None;
    let mut branch = None;
    let mut switch = None;
    let length = match opcode {
        0x12 => {
            index = code.get(at + 1).map(|b| *b as usize);
            2
        }
        0x13 | 0x14 => {
            require(code, at, 3)?;
            index = Some(u16::from_be_bytes([code[at + 1], code[at + 2]]) as usize);
            3
        }
        0x10 => {
            require(code, at, 2)?;
            immediate = Some(code[at + 1] as i8 as i32);
            2
        }
        0x11 => {
            require(code, at, 3)?;
            immediate = Some(i16::from_be_bytes([code[at + 1], code[at + 2]]) as i32);
            3
        }
        0x15..=0x19 | 0x36..=0x3a => {
            require(code, at, 2)?;
            index = Some(code[at + 1] as usize);
            2
        }
        0x84 => {
            require(code, at, 3)?;
            index = Some(code[at + 1] as usize);
            immediate = Some(code[at + 2] as i8 as i32);
            3
        }
        0x99..=0xa8 | 0xc6 | 0xc7 => {
            require(code, at, 3)?;
            branch = Some(i16::from_be_bytes([code[at + 1], code[at + 2]]) as i32);
            3
        }
        0xb2..=0xb8 | 0xbb | 0xbd | 0xc0 | 0xc1 => {
            require(code, at, 3)?;
            index = Some(u16::from_be_bytes([code[at + 1], code[at + 2]]) as usize);
            3
        }
        0xb9 | 0xba => {
            require(code, at, 5)?;
            index = Some(u16::from_be_bytes([code[at + 1], code[at + 2]]) as usize);
            5
        }
        0xc5 => {
            require(code, at, 4)?;
            index = Some(u16::from_be_bytes([code[at + 1], code[at + 2]]) as usize);
            immediate = Some(code[at + 3] as i32);
            4
        }
        0xc4 => {
            require(code, at, 4)?;
            4
        }
        0xaa => {
            require(code, at, 4)?;
            let padding = (4 - ((at + 1) % 4)) % 4;
            let base = at + 1 + padding;
            require(code, base, 12)?;
            let default = i32::from_be_bytes([code[base], code[base + 1], code[base + 2], code[base + 3]]);
            let low = i32::from_be_bytes([code[base + 4], code[base + 5], code[base + 6], code[base + 7]]);
            let high = i32::from_be_bytes([code[base + 8], code[base + 9], code[base + 10], code[base + 11]]);
            if high < low {
                return Err("tableswitch high < low".into());
            }
            let count = (high - low + 1) as usize;
            let end = base + 12 + 4 * count;
            require(code, base, 12 + 4 * count)?;
            let mut pairs = Vec::with_capacity(count);
            for i in 0..count {
                let p = base + 12 + 4 * i;
                let delta = i32::from_be_bytes([code[p], code[p + 1], code[p + 2], code[p + 3]]);
                pairs.push((low + i as i32, (at as i32 + delta) as usize));
            }
            switch = Some(Switch {
                default: (at as i32 + default) as usize,
                cases: pairs,
            });
            end - at
        }
        0xab => {
            require(code, at, 4)?;
            let padding = (4 - ((at + 1) % 4)) % 4;
            let base = at + 1 + padding;
            require(code, base, 8)?;
            let default = i32::from_be_bytes([code[base], code[base + 1], code[base + 2], code[base + 3]]);
            let count = i32::from_be_bytes([code[base + 4], code[base + 5], code[base + 6], code[base + 7]]);
            if count < 0 {
                return Err("lookupswitch negative count".into());
            }
            let count = count as usize;
            let end = base + 8 + 8 * count;
            require(code, base, 8 + 8 * count)?;
            let mut pairs = Vec::with_capacity(count);
            for i in 0..count {
                let p = base + 8 + 8 * i;
                let key = i32::from_be_bytes([code[p], code[p + 1], code[p + 2], code[p + 3]]);
                let delta = i32::from_be_bytes([code[p + 4], code[p + 5], code[p + 6], code[p + 7]]);
                pairs.push((key, (at as i32 + delta) as usize));
            }
            switch = Some(Switch {
                default: (at as i32 + default) as usize,
                cases: pairs,
            });
            end - at
        }
        0x00..=0x0f
        | 0x1a..=0x35
        | 0x3b..=0x83
        | 0x85..=0x98
        | 0xa9
        | 0xac..=0xb1
        | 0xbe
        | 0xbf
        | 0xc2
        | 0xc3 => 1,
        0xbc | 0xc8 | 0xc9 => {
            if opcode == 0xbc {
                require(code, at, 2)?;
                2
            } else {
                require(code, at, 5)?;
                5
            }
        }
        other => return Err(format!("unsupported opcode 0x{other:02x} at {at}")),
    };
    Ok((length, index, immediate, branch, switch))
}

fn require(code: &[u8], at: usize, length: usize) -> Result<(), String> {
    if at + length > code.len() {
        return Err("truncated bytecode".into());
    }
    Ok(())
}

fn decode_ops(code: &[u8]) -> Result<Vec<Op>, String> {
    let mut ops = Vec::new();
    let mut at = 0usize;
    while at < code.len() {
        let (length, index, immediate, branch, switch) = op_len(code, at)?;
        let target = branch.map(|delta| (at as i32 + delta) as usize);
        ops.push(Op {
            offset: at,
            code: code[at],
            index,
            immediate,
            target,
            switch,
        });
        at += length;
    }
    Ok(ops)
}

fn class_constant(constants: &[Constant], index: usize) -> Option<String> {
    match constants.get(index)? {
        Constant::Class(_) => Some(class_name(constants, index)),
        _ => None,
    }
}

struct Classes {
    archive: zip::ZipArchive<File>,
    names: Vec<String>,
    cache: HashMap<String, Option<Rc<ClassFile>>>,
}

impl Classes {
    fn open(jar: &Path) -> Result<Self, String> {
        let file = File::open(jar).map_err(|error| format!("open {}: {error}", jar.display()))?;
        let archive = zip::ZipArchive::new(file)
            .map_err(|error| format!("read zip {}: {error}", jar.display()))?;
        let mut names: Vec<String> = archive
            .file_names()
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let entry_ref: &str = entry.as_ref();
                let stem = entry_ref.strip_suffix(".class")?;
                if stem.is_empty() || stem.contains('/') {
                    None
                } else {
                    Some(stem.to_string())
                }
            })
            .collect();
        names.sort();
        Ok(Self {
            archive,
            names,
            cache: HashMap::new(),
        })
    }

    fn load(&mut self, name: &str) -> Result<Rc<ClassFile>, String> {
        if let Some(hit) = self.cache.get(name) {
            return hit
                .clone()
                .ok_or_else(|| format!("class {name} not found in client.jar"));
        }
        let entry = format!("{name}.class");
        let mut file = match self.archive.by_name(&entry) {
            Ok(file) => file,
            Err(error) => {
                self.cache.insert(name.to_string(), None);
                return Err(format!("missing {entry} in client.jar: {error}"));
            }
        };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|error| format!("read {entry}: {error}"))?;
        let parsed = parse(&bytes).map_err(|error| format!("parse {entry}: {error}"))?;
        let shared = Rc::new(parsed);
        self.cache.insert(name.to_string(), Some(shared.clone()));
        Ok(shared)
    }

    fn root_names(&self) -> Vec<String> {
        self.names.clone()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertyKind {
    Bool,
    Integer { min: i32, max: i32 },
    Enum { enum_class: String },
}

#[derive(Debug, Clone)]
pub struct LegacyProperty {
    pub owner: String,
    pub field: String,
    pub name: String,
    pub kind: PropertyKind,
    pub allowed: Vec<String>,
}

#[derive(Debug, Clone)]
enum EnumFilter {
    All,
    Explicit(Vec<(String, String)>),
    PredicateNew(String),
    PredicateStatic(String, String, String),
}

#[derive(Debug, Clone)]
struct PropSpec {
    owner: String,
    field: String,
    name: String,
    kind_spec: KindSpec,
}

#[derive(Debug, Clone)]
enum KindSpec {
    Bool,
    Integer { min: i32, max: i32 },
    Enum { enum_class: String, filter: EnumFilter },
}

#[derive(Debug, Clone)]
struct IntInstr {
    opcode: u8,
    index: Option<usize>,
    immediate: Option<i32>,
}

fn int_value_from(instr: &IntInstr, constants: &[Constant]) -> Option<i32> {
    match instr.opcode {
        0x02 => Some(-1),
        0x03..=0x08 => Some(instr.opcode as i32 - 0x03),
        0x10 | 0x11 => instr.immediate,
        0x12 | 0x13 | 0x14 => match constants.get(instr.index?)? {
            Constant::Integer(value) => Some(*value),
            _ => None,
        },
        _ => None,
    }
}

fn string_value_from(instr: &IntInstr, constants: &[Constant]) -> Option<String> {
    if instr.opcode == 0x12 || instr.opcode == 0x13 || instr.opcode == 0x14 {
        return string_constant(constants, instr.index?);
    }
    None
}

fn class_value_from(instr: &IntInstr, constants: &[Constant]) -> Option<String> {
    if instr.opcode == 0x12 || instr.opcode == 0x13 || instr.opcode == 0x14 {
        return class_constant(constants, instr.index?);
    }
    None
}

fn parse_property_specs(classes: &mut Classes) -> Result<Vec<PropSpec>, String> {
    let mut raw: BTreeMap<(String, String), PropSpec> = BTreeMap::new();
    let mut aliases: Vec<(String, String, String, String)> = Vec::new();
    let names = classes.root_names();
    for name in names {
        let class = classes.load(&name)?;
        let property_fields: HashSet<String> = class
            .fields
            .iter()
            .filter(|field| {
                field.access & 0x0008 != 0
                    && PROPERTY_DESCRIPTORS.contains(&field.descriptor.as_str())
            })
            .map(|field| field.name.clone())
            .collect();
        if property_fields.is_empty() {
            continue;
        }
        let Some(initializer) = class.methods.iter().find(|method| method.name == "<clinit>") else {
            continue;
        };
        let Some(code) = initializer.code.as_ref() else {
            continue;
        };
        let ops = decode_ops(&code.bytes)
            .map_err(|error| format!("decode {name}.<clinit>: {error}"))?;
        let ins: Vec<IntInstr> = ops
            .iter()
            .map(|op| IntInstr {
                opcode: op.code,
                index: op.index,
                immediate: op.immediate,
            })
            .collect();
        for (at, op) in ops.iter().enumerate() {
            if op.code != 0xb3 {
                continue;
            }
            let Some(index) = op.index else { continue };
            let Some((owner, field_name, descriptor)) = field_ref(&class.constants, index) else {
                continue;
            };
            if owner != class.name
                || !property_fields.contains(&field_name)
                || !PROPERTY_DESCRIPTORS.contains(&descriptor.as_str())
            {
                continue;
            }
            if at == 0 {
                return Err(format!("{name}.{field_name}: putstatic without value"));
            }
            let previous = &ops[at - 1];
            if previous.code == 0xb2 {
                let Some(previous_index) = previous.index else {
                    return Err(format!("{name}.{field_name}: alias getstatic without index"));
                };
                let Some((source_owner, source_field, source_descriptor)) =
                    field_ref(&class.constants, previous_index)
                else {
                    return Err(format!("{name}.{field_name}: bad alias field ref"));
                };
                if PROPERTY_DESCRIPTORS.contains(&source_descriptor.as_str()) {
                    let (declaring_owner, declaring_field) =
                        declaring_property_field(classes, &source_owner, &source_field)?
                            .ok_or_else(|| {
                                format!(
                                    "{name}.{field_name}: alias target {source_owner}.{source_field} not found"
                                )
                            })?;
                    aliases.push((owner, field_name, declaring_owner, declaring_field));
                    continue;
                }
            }
            if previous.code != 0xb8 {
                return Err(format!(
                    "{name}.{field_name}: unexpected property initializer opcode 0x{:02x}",
                    previous.code
                ));
            }
            let Some(call_index) = previous.index else {
                return Err(format!("{name}.{field_name}: factory call without index"));
            };
            let Some((factory_owner, factory_name, factory_desc)) =
                method_ref(&class.constants, call_index)
            else {
                return Err(format!("{name}.{field_name}: bad factory call ref"));
            };
            let window_start = at.saturating_sub(28);
            let window = &ins[window_start..at - 1];
            let property_name = last_string(window, &class.constants)
                .ok_or_else(|| format!("{name}.{field_name}: property name missing"))?;
            let kind_spec = match (
                factory_owner.as_str(),
                factory_name.as_str(),
                factory_desc.as_str(),
            ) {
                ("axf", "a", "(Ljava/lang/String;)Laxf;") => KindSpec::Bool,
                ("axi", "a", "(Ljava/lang/String;II)Laxi;") => {
                    let ints: Vec<i32> = window
                        .iter()
                        .filter_map(|instr| int_value_from(instr, &class.constants))
                        .collect();
                    if ints.len() < 2 {
                        return Err(format!("{name}.{field_name}: integer bounds missing"));
                    }
                    let min = ints[ints.len() - 2];
                    let max = ints[ints.len() - 1];
                    KindSpec::Integer { min, max }
                }
                ("axh", "a", "(Ljava/lang/String;Ljava/lang/Class;)Laxh;") => {
                    let enum_class = last_class(window, &class.constants)
                        .ok_or_else(|| format!("{name}.{field_name}: enum class missing"))?;
                    KindSpec::Enum {
                        enum_class,
                        filter: EnumFilter::All,
                    }
                }
                (
                    "axh",
                    "a",
                    "(Ljava/lang/String;Ljava/lang/Class;Lcom/google/common/base/Predicate;)Laxh;",
                ) => {
                    let enum_class = last_class(window, &class.constants)
                        .ok_or_else(|| format!("{name}.{field_name}: filtered enum class missing"))?;
                    let filter = predicate_source(window, &class.constants)
                        .ok_or_else(|| format!("{name}.{field_name}: predicate source missing"))?;
                    KindSpec::Enum { enum_class, filter }
                }
                ("axh", "a", "(Ljava/lang/String;Ljava/lang/Class;[Ljava/lang/Enum;)Laxh;") => {
                    let enum_class = last_class(window, &class.constants)
                        .ok_or_else(|| format!("{name}.{field_name}: explicit enum class missing"))?;
                    let filter = explicit_enum_fields(window, &class.constants, &enum_class)
                        .ok_or_else(|| format!("{name}.{field_name}: explicit enum constants missing"))?;
                    KindSpec::Enum { enum_class, filter }
                }
                ("axg", "a", "(Ljava/lang/String;)Laxg;") => KindSpec::Enum {
                    enum_class: "fa".to_string(),
                    filter: EnumFilter::All,
                },
                ("axg", "a", "(Ljava/lang/String;Lcom/google/common/base/Predicate;)Laxg;") => {
                    let filter = predicate_source(window, &class.constants)
                        .ok_or_else(|| format!("{name}.{field_name}: direction predicate missing"))?;
                    KindSpec::Enum {
                        enum_class: "fa".to_string(),
                        filter,
                    }
                }
                (other_owner, other_name, other_desc) => {
                    return Err(format!(
                        "{name}.{field_name}: unknown property factory {other_owner}.{other_name}{other_desc}"
                    ));
                }
            };
            raw.insert(
                (owner, field_name.clone()),
                PropSpec {
                    owner: class.name.clone(),
                    field: field_name,
                    name: property_name,
                    kind_spec,
                },
            );
        }
    }
    for _ in 0..8 {
        let mut progressed = false;
        let mut remaining = Vec::new();
        for (owner, field_name, source_owner, source_field) in aliases.clone() {
            if raw.contains_key(&(owner.clone(), field_name.clone())) {
                continue;
            }
            if let Some(source) = raw.get(&(source_owner.clone(), source_field.clone())).cloned() {
                let mut alias_spec = source;
                alias_spec.owner = owner.clone();
                alias_spec.field = field_name.clone();
                raw.insert((owner, field_name), alias_spec);
                progressed = true;
            } else {
                remaining.push((owner, field_name, source_owner, source_field));
            }
        }
        aliases = remaining;
        if !progressed {
            break;
        }
    }
    if let Some(first) = aliases.first() {
        return Err(format!(
            "unresolved property alias {}.{} -> {}.{}",
            first.0, first.1, first.2, first.3
        ));
    }
    Ok(raw.into_values().collect())
}

fn declaring_property_field(
    classes: &mut Classes,
    owner: &str,
    field: &str,
) -> Result<Option<(String, String)>, String> {
    let mut current = owner.to_string();
    let mut seen = HashSet::new();
    while !current.is_empty() && current != "java/lang/Object" && !seen.contains(&current) {
        seen.insert(current.clone());
        let class = classes.load(&current)?;
        if class
            .fields
            .iter()
            .any(|candidate| candidate.name == field && candidate.access & 0x0008 != 0)
        {
            return Ok(Some((current, field.to_string())));
        }
        current = class.super_name.clone();
    }
    Ok(None)
}

fn last_string(window: &[IntInstr], constants: &[Constant]) -> Option<String> {
    window
        .iter()
        .rev()
        .find_map(|instr| string_value_from(instr, constants))
}

fn last_class(window: &[IntInstr], constants: &[Constant]) -> Option<String> {
    window
        .iter()
        .rev()
        .find_map(|instr| class_value_from(instr, constants))
}

fn predicate_source(window: &[IntInstr], constants: &[Constant]) -> Option<EnumFilter> {
    for instr in window.iter().rev() {
        if instr.opcode == 0xbb {
            if let Some(name) = instr.index.and_then(|index| class_constant(constants, index)) {
                return Some(EnumFilter::PredicateNew(name));
            }
        }
        if instr.opcode == 0xb2 {
            if let Some((owner, field_name, descriptor)) =
                instr.index.and_then(|index| field_ref(constants, index))
            {
                if !PROPERTY_DESCRIPTORS.contains(&descriptor.as_str()) {
                    return Some(EnumFilter::PredicateStatic(owner, field_name, descriptor));
                }
            }
        }
    }
    None
}

fn explicit_enum_fields(
    window: &[IntInstr],
    constants: &[Constant],
    enum_class: &str,
) -> Option<EnumFilter> {
    let array_at = window.iter().rposition(|instr| instr.opcode == 0xbd)?;
    let mut fields = Vec::new();
    for instr in &window[array_at + 1..] {
        if instr.opcode != 0xb2 {
            continue;
        }
        let Some(index) = instr.index else { continue };
        let Some((owner, name, descriptor)) = field_ref(constants, index) else {
            continue;
        };
        if descriptor == format!("L{enum_class};") {
            fields.push((owner, name));
        }
    }
    if fields.is_empty() {
        None
    } else {
        Some(EnumFilter::Explicit(fields))
    }
}


#[derive(Debug, Clone, PartialEq, Eq)]
struct PropRef {
    owner: String,
    field: String,
}

fn attach_registry_key(value: &Value, key: &Value, id: Option<i32>) {
    if let Value::Object(object) = value {
        let mut borrowed = object.borrow_mut();
        let name = match key {
            Value::Object(k) => k.borrow().fields.get("field").and_then(|value| match value { Value::Str(text) => Some(text.as_str()), _ => None }).map(str::to_string)
                .or_else(|| {
                    let kb = k.borrow();
                    let d = match kb.fields.get("nf.a").or_else(|| kb.fields.get("a")) { Some(Value::Str(s)) => s.clone(), _ => "minecraft".into() };
                    let p = match kb.fields.get("nf.b").or_else(|| kb.fields.get("b")) { Some(Value::Str(s)) => s.clone(), _ => String::new() };
                    Some(format!("{d}:{p}"))
                }),
            Value::Str(s) => Some(s.clone()),
            _ => None,
        };
        if let Some(name) = name {
            borrowed.fields.insert("__registry_key".to_string(), Value::Str(name));
        }
        if let Some(id) = id {
            borrowed.fields.insert("__registry_id".to_string(), Value::Int(id));
        }
    }
}

fn map_lookup_key(value: Option<&Value>) -> String {
    match value {
        Some(Value::Str(text)) => text.clone(),
        Some(Value::Null) | None => "null".to_string(),
        Some(Value::Int(number)) => format!("int:{number}"),
        Some(Value::Long(number)) => format!("long:{number}"),
        Some(Value::Float(number)) => format!("float:{number}"),
        Some(Value::Double(number)) => format!("double:{number}"),
        Some(Value::Bool(flag)) => format!("bool:{flag}"),
        Some(Value::Class(name)) => format!("class:{name}"),
        Some(Value::Object(object)) => {
            let borrowed = object.borrow();
            match borrowed.class.as_str() {
                "java/lang/Integer" | "java/lang/Short" | "java/lang/Byte" => {
                    if let Some(Value::Int(number)) = borrowed.fields.get("value") {
                        return format!("int:{number}");
                    }
                }
                "java/lang/Long" => {
                    if let Some(value) = borrowed.fields.get("value") {
                        match value {
                            Value::Long(number) => return format!("long:{number}"),
                            Value::Int(number) => return format!("long:{number}"),
                            _ => {}
                        }
                    }
                }
                "java/lang/Boolean" => {
                    if let Some(Value::Bool(flag)) = borrowed.fields.get("value") {
                        return format!("bool:{flag}");
                    }
                }
                _ => {}
            }
            if borrowed.class == "nf" {
                if let Some(Value::Str(name)) = borrowed.fields.get("field") {
                    return format!("res:{name}");
                }
                let domain = match borrowed.fields.get("nf.a").or_else(|| borrowed.fields.get("a")) {
                    Some(Value::Str(text)) => text.clone(),
                    _ => String::new(),
                };
                let path = match borrowed.fields.get("nf.b").or_else(|| borrowed.fields.get("b")) {
                    Some(Value::Str(text)) => text.clone(),
                    _ => String::new(),
                };
                if !path.is_empty() {
                    return format!("res:{domain}:{path}");
                }
            }
            format!("obj:{:p}", Rc::as_ptr(object))
        }
        Some(Value::Property(reference)) => format!("prop:{}:{}", reference.owner, reference.field),
        Some(Value::State(state)) => format!("state:{:p}", Rc::as_ptr(state)),
        Some(Value::Block(name)) => format!("block:{name}"),
        Some(Value::Array(items)) => format!("array:{:p}", Rc::as_ptr(items)),
        Some(Value::Map(map)) => format!("map:{:p}", Rc::as_ptr(map)),
        Some(Value::Container(container)) => format!("container:{:p}", Rc::as_ptr(container)),
        Some(Value::Unknown) => "unknown".to_string(),
    }
}

#[derive(Debug, Clone)]
enum Value {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Str(String),
    Bool(bool),
    Class(String),
    Null,
    Object(Rc<RefCell<Object>>),
    Array(Rc<RefCell<Vec<Value>>>),
    Property(PropRef),
    State(Rc<StateObj>),
    Container(Rc<RefCell<Container>>),
    Map(Rc<RefCell<BTreeMap<String, Value>>>),
    Block(String),
    Unknown,
}

#[derive(Debug, Clone)]
struct Object {
    class: String,
    fields: BTreeMap<String, Value>,
}

#[derive(Debug, Clone)]
struct StateObj {
    block: String,
    values: BTreeMap<String, String>,
    block_object: Option<Value>,
}

#[derive(Debug, Clone, Default)]
struct Container {
    block: String,
    block_object: Option<Value>,
    props: Vec<PropRef>,
    base: Option<StateObj>,
}

impl Value {
    fn as_int(&self) -> Option<i32> {
        match self {
            Value::Int(value) => Some(*value),
            Value::Bool(value) => Some(if *value { 1 } else { 0 }),
            Value::Long(value) => Some(*value as i32),
            Value::Float(value) => Some(*value as i32),
            Value::Double(value) => Some(*value as i32),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            Value::Int(value) => Some(*value != 0),
            _ => None,
        }
    }

    fn as_string(&self) -> Option<String> {
        match self {
            Value::Str(value) => Some(value.clone()),
            _ => None,
        }
    }
}

fn unit_aabb() -> Value {
    Value::Object(Rc::new(RefCell::new(Object {
        class: "bhb".to_string(),
        fields: BTreeMap::from([
            ("bhb.a".to_string(), Value::Double(0.0)),
            ("bhb.b".to_string(), Value::Double(0.0)),
            ("bhb.c".to_string(), Value::Double(0.0)),
            ("bhb.d".to_string(), Value::Double(1.0)),
            ("bhb.e".to_string(), Value::Double(1.0)),
            ("bhb.f".to_string(), Value::Double(1.0)),
        ]),
    })))
}

fn dummy_block_world() -> Value {
    Value::Object(Rc::new(RefCell::new(Object {
        class: "amy".to_string(),
        fields: BTreeMap::new(),
    })))
}

fn dummy_block_pos() -> Value {
    Value::Object(Rc::new(RefCell::new(Object {
        class: "et".to_string(),
        fields: BTreeMap::from([
            ("fq.a".to_string(), Value::Int(0)),
            ("fq.b".to_string(), Value::Int(0)),
            ("fq.c".to_string(), Value::Int(0)),
        ]),
    })))
}

struct Vm {
    classes: Classes,
    props: HashMap<(String, String), LegacyProperty>,
    statics: HashMap<(String, String), Value>,
    initialized: HashSet<String>,
    initializing: HashSet<String>,
    enum_cache: HashMap<String, Vec<(String, Value)>>,
    dynamic_next: usize,
    placeholders: HashMap<(String, String), Value>,
    registered_blocks: Vec<(u16, String, Value)>,
    captured_items: Vec<(u16, String, Value)>,
    captured_entities: Vec<(i32, String, String, String)>,
    captured_spawn_eggs: Vec<(String, i32, i32)>,
    captured_smelting: Vec<(String, i32, String, i32, i32, f32)>,
}

impl Vm {
    fn new(classes: Classes, specs: &[PropSpec]) -> Self {
        let mut props = HashMap::new();
        for spec in specs {
            let kind = match &spec.kind_spec {
                KindSpec::Bool => PropertyKind::Bool,
                KindSpec::Integer { min, max } => PropertyKind::Integer { min: *min, max: *max },
                KindSpec::Enum { enum_class, .. } => PropertyKind::Enum { enum_class: enum_class.clone() },
            };
            props.insert(
                (spec.owner.clone(), spec.field.clone()),
                LegacyProperty {
                    owner: spec.owner.clone(),
                    field: spec.field.clone(),
                    name: spec.name.clone(),
                    kind,
                    allowed: Vec::new(),
                },
            );
        }
        Self {
            classes,
            props,
            statics: HashMap::new(),
            initialized: HashSet::new(),
            initializing: HashSet::new(),
            enum_cache: HashMap::new(),
            dynamic_next: 0,
            placeholders: HashMap::new(),
            registered_blocks: Vec::new(),
            captured_items: Vec::new(),
            captured_entities: Vec::new(),
            captured_spawn_eggs: Vec::new(),
            captured_smelting: Vec::new(),
        }
    }

    fn property(&mut self, reference: &PropRef) -> Result<&LegacyProperty, String> {
        if let Some(found) = self.props.get(&(reference.owner.clone(), reference.field.clone())) {
            return Ok(found);
        }
        let mut owner = reference.owner.clone();
        let mut seen = HashSet::new();
        loop {
            if !seen.insert(owner.clone()) || owner == "java/lang/Object" {
                break;
            }
            let class = self
                .classes
                .load(&owner)
                .map_err(|error| format!("resolve property field {}.{}: {error}", reference.owner, reference.field))?;
            if class
                .fields
                .iter()
                .any(|field| field.name == reference.field)
            {
                if let Some(found) = self.props.get(&(owner.clone(), reference.field.clone())) {
                    return Ok(found);
                }
            }
            owner = class.super_name.clone();
            if owner.is_empty() {
                break;
            }
        }
        Err(format!("unknown property {}.{}", reference.owner, reference.field))
    }

    fn ensure_initialized(&mut self, class_name: &str) -> Result<(), String> {
        if class_name.starts_with("java/") {
            return Ok(());
        }
        if self.initialized.contains(class_name) || self.initializing.contains(class_name) {
            return Ok(());
        }
        let class = self.classes.load(class_name)?;
        self.initializing.insert(class_name.to_string());
        if let Some(initializer) = class
            .methods
            .iter()
            .find(|method| method.name == "<clinit>" && method.access & 0x0008 != 0)
            .cloned()
        {
            self.exec_method(class.clone(), &initializer, None, Vec::new(), 0)
                .map_err(|error| format!("{class_name}.<clinit>: {error}"))?;
        }
        self.initializing.remove(class_name);
        self.initialized.insert(class_name.to_string());
        Ok(())
    }

    fn placeholder(&mut self, class: &str, key: &str) -> Value {
        let cache_key = (class.to_string(), key.to_string());
        if let Some(value) = self.placeholders.get(&cache_key) {
            return value.clone();
        }
        let value = Value::Object(Rc::new(RefCell::new(Object {
            class: class.to_string(),
            fields: BTreeMap::from([("field".to_string(), Value::Str(key.to_string()))]),
        })));
        self.placeholders.insert(cache_key, value.clone());
        value
    }

    fn get_aow_static(&mut self, name: &str, descriptor: &str) -> Result<Value, String> {
        match (name, descriptor) {
            ("a", "Lnf;") => Ok(self.placeholder("nf", "air")),
            ("h", "Ley;") => Ok(self.placeholder("fake/Registry", "root")),
            ("i", "Lfd;") => Ok(self.placeholder("fake/IdMap", "root")),
            ("j", "Lbhb;") => Ok(unit_aabb()),
            ("k", "Lbhb;") => Ok(Value::Null),
            other => Err(format!("aow static field not modelled: {other:?}")),
        }
    }

    fn get_static(&mut self, owner: &str, name: &str, descriptor: &str) -> Result<Value, String> {
        if owner == "java/util/Locale" {
            return Ok(Value::Null);
        }
        if owner == "java/lang/System" && matches!(name, "out" | "err") {
            return Ok(self.placeholder("java/io/PrintStream", name));
        }
        if owner == "aow" {
            return self.get_aow_static(name, descriptor);
        }
        if owner == "vb" && descriptor == "Luz;" {
            return Ok(self.placeholder("luz", &format!("mob_effect_{name}")));
        }
        if PROPERTY_DESCRIPTORS.contains(&descriptor) {
            return Ok(Value::Property(PropRef {
                owner: owner.to_string(),
                field: name.to_string(),
            }));
        }
        let declaring = self.resolve_field_owner(owner, name, descriptor);
        if declaring == "aow" {
            return self.get_aow_static(name, descriptor);
        }
        self.ensure_initialized(&declaring)?;
        if let Some(value) = self.statics.get(&(declaring.clone(), name.to_string())) {
            return Ok(value.clone());
        }
        if declaring != owner {
            if let Some(value) = self.statics.get(&(owner.to_string(), name.to_string())) {
                return Ok(value.clone());
            }
        }
        let default = match descriptor {
            "Z" => Some(Value::Bool(false)),
            "B" | "C" | "S" | "I" => Some(Value::Int(0)),
            "J" => Some(Value::Long(0)),
            "F" => Some(Value::Float(0.0)),
            "D" => Some(Value::Double(0.0)),
            d if d.starts_with('L') || d.starts_with('[') => Some(Value::Null),
            _ => None,
        };
        if let Some(value) = default {
            return Ok(value);
        }
        Err(format!("missing static field {owner}.{name}:{descriptor} (declaring {declaring})"))
    }

    fn set_static(&mut self, owner: &str, name: &str, value: Value) {
        self.statics.insert((owner.to_string(), name.to_string()), value);
    }

    fn enum_constants(&mut self, enum_class: &str) -> Result<Vec<(String, Value)>, String> {
        if let Some(found) = self.enum_cache.get(enum_class) {
            return Ok(found.clone());
        }
        self.ensure_initialized(enum_class)?;
        let class = self.classes.load(enum_class)?;
        let mut constants = Vec::new();
        for field in &class.fields {
            if field.access & 0x0008 == 0 {
                continue;
            }
            if field.descriptor == format!("L{enum_class};") {
                if let Some(value) = self
                    .statics
                    .get(&(enum_class.to_string(), field.name.clone()))
                    .cloned()
                {
                    constants.push((field.name.clone(), value));
                }
            }
        }
        self.enum_cache
            .insert(enum_class.to_string(), constants.clone());
        Ok(constants)
    }

    fn enum_string(&mut self, value: &Value) -> Result<String, String> {
        let class_name = match value {
            Value::Object(object) => object.borrow().class.clone(),
            other => return Err(format!("enum value expected, got {other:?}")),
        };
        if self
            .find_method(&class_name, "m", "()Ljava/lang/String;")?
            .is_some()
        {
            let result = self.call_method(
                &class_name,
                Some(value.clone()),
                "m",
                "()Ljava/lang/String;",
                Vec::new(),
                0,
            )?;
            if let Some(text) = result.as_string() {
                return Ok(text);
            }
            return Err(format!("{class_name}.m() did not return a string"));
        }
        if let Some(object) = match value {
            Value::Object(object) => Some(object.borrow().fields.get("name").cloned()),
            _ => None,
        } {
            if let Some(Value::Str(name)) = object {
                return Ok(name.to_lowercase());
            }
        }
        Err(format!("enum {class_name} has no string name method"))
    }

    fn find_method(
        &mut self,
        class_name: &str,
        name: &str,
        descriptor: &str,
    ) -> Result<Option<(Rc<ClassFile>, Member)>, String> {
        let mut current = class_name.to_string();
        let mut seen = HashSet::new();
        while !current.is_empty() && !seen.contains(&current) {
            seen.insert(current.clone());
            let class = match self.classes.load(&current) {
                Ok(class) => class,
                Err(_) => return Ok(None),
            };
            if let Some(method) = class
                .methods
                .iter()
                .find(|method| method.name == name && method.descriptor == descriptor)
            {
                return Ok(Some((class.clone(), method.clone())));
            }
            current = class.super_name.clone();
        }
        Ok(None)
    }

    fn pop_args(&self, descriptor: &str, stack: &mut Vec<Value>) -> Result<Vec<Value>, String> {
        let end = descriptor.find(')').ok_or_else(|| format!("bad descriptor {descriptor}"))?;
        let parameters = descriptor_types(&descriptor[..end]);
        let mut values = Vec::with_capacity(parameters.len());
        for _ in parameters.iter().rev() {
            values.push(stack.pop().ok_or_else(|| {
                format!("operand stack underflow calling {descriptor}")
            })?);
        }
        values.reverse();
        Ok(values)
    }

    fn call_method(
        &mut self,
        owner: &str,
        receiver: Option<Value>,
        name: &str,
        descriptor: &str,
        args: Vec<Value>,
        depth: usize,
    ) -> Result<Value, String> {
        if depth > CALL_DEPTH_LIMIT {
            return Err(format!("call depth limit in {owner}.{name}{descriptor}"));
        }
        if let Some(Value::Null) = receiver.as_ref() {
            if owner == "bhk" && name == "g" && descriptor == "(Ljava/lang/String;)Lbhh;" {
                return Ok(Value::Null);
            }
        }
        if let Some(target) = receiver.as_ref() {
            if let Value::Object(object) = target {
                if object.borrow().class == "java/util/UUID" {
                    match (name, descriptor) {
                        ("toString", "()Ljava/lang/String;") => {
                            let value = object.borrow().fields.get("value").and_then(Value::as_string)
                                .unwrap_or_else(|| "00000000-0000-0000-0000-000000000000".to_string());
                            return Ok(Value::Str(value.to_ascii_lowercase()));
                        }
                        ("equals", "(Ljava/lang/Object;)Z") => {
                            let left = object.borrow().fields.get("value").and_then(Value::as_string).unwrap_or_default().to_ascii_lowercase();
                            let right = match args.first() {
                                Some(Value::Object(other)) => other.borrow().fields.get("value").and_then(Value::as_string).unwrap_or_default().to_ascii_lowercase(),
                                _ => String::new(),
                            };
                            return Ok(Value::Bool(left == right));
                        }
                        ("hashCode", "()I") => return Ok(Value::Int(0)),
                        _ => {}
                    }
                }
            }
            if let Value::Object(object) = target {
                let class = object.borrow().class.clone();
                if class == "com/google/common/base/Splitter" {
                    match name {
                        "limit" | "omitEmptyStrings" | "trimResults" => return Ok(Value::Object(object.clone())),
                        "split" => return Ok(Value::Array(Rc::new(RefCell::new(Vec::new())))),
                        _ => {}
                    }
                }
                if class == "java/lang/reflect/Constructor" && name == "newInstance" {
                    return Ok(Value::Object(Rc::new(RefCell::new(Object {
                        class: "fake/Phase".into(),
                        fields: BTreeMap::new(),
                    }))));
                }
                if class == "java/util/regex/Pattern" && name == "matcher" {
                    return Ok(Value::Object(Rc::new(RefCell::new(Object {
                        class: "fake/Matcher".into(),
                        fields: BTreeMap::from([
                            ("input".to_string(), args.first().cloned().unwrap_or(Value::Null)),
                        ]),
                    }))));
                }
                if class == "fake/Matcher" {
                    match (name, descriptor) {
                        ("matches", "()Z") => return Ok(Value::Bool(true)),
                        ("find", "()Z") => return Ok(Value::Bool(false)),
                        ("replaceAll", "(Ljava/lang/String;)Ljava/lang/String;") | ("replaceFirst", "(Ljava/lang/String;)Ljava/lang/String;") => {
                            return Ok(object.borrow().fields.get("input").cloned().unwrap_or(Value::Str(String::new())));
                        }
                        _ => {}
                    }
                }
                if class == "fake/Phase" {
                    match (name, descriptor) {
                        ("d", "()V") | ("e", "()V") | ("b", "()V") | ("c", "()V") => return Ok(Value::Null),
                        ("a", "()Z") => return Ok(Value::Bool(false)),
                        ("f", "()F") | ("h", "()F") => return Ok(Value::Float(0.0)),
                        ("i", "()Labt;") => return Ok(Value::Null),
                        ("g", "()Lbhe;") => return Ok(Value::Null),
                        _ => {}
                    }
                }
                if class == "bhk" && name == "g" && descriptor == "(Ljava/lang/String;)Lbhh;" {
                    return Ok(Value::Null);
                }
                if class == "com/google/common/base/Optional" {
                    let present = matches!(object.borrow().fields.get("present"), Some(Value::Bool(true)));
                    let value = object.borrow().fields.get("value").cloned().unwrap_or(Value::Null);
                    match (name, descriptor) {
                        ("isPresent", "()Z") => return Ok(Value::Bool(present)),
                        ("get", "()Ljava/lang/Object;") => return Ok(if present { value } else { Value::Null }),
                        ("orNull", "()Ljava/lang/Object;") => return Ok(if present { value } else { Value::Null }),
                        ("or", "(Ljava/lang/Object;)Ljava/lang/Object;") | ("orElse", "(Ljava/lang/Object;)Ljava/lang/Object;") => {
                            return Ok(if present { value } else { args.first().cloned().unwrap_or(Value::Null) });
                        }
                        ("toString", "()Ljava/lang/String;") => return Ok(Value::Str(if present { "Optional.present".into() } else { "Optional.absent".into() })),
                        _ => {}
                    }
                }
                if class == "com/google/common/base/Predicate" {
                    if name == "apply" && descriptor == "(Ljava/lang/Object;)Z" { return Ok(Value::Bool(true)); }
                }
                if matches!(class.as_str(), "java/util/concurrent/locks/ReentrantReadWriteLock" | "java/util/concurrent/locks/ReadWriteLock") {
                    if matches!(name, "writeLock" | "readLock") {
                        return Ok(Value::Object(Rc::new(RefCell::new(Object {
                            class: "java/util/concurrent/locks/Lock".into(),
                            fields: BTreeMap::new(),
                        }))));
                    }
                }
                if class == "java/util/concurrent/locks/Lock" {
                    match (name, descriptor) {
                        ("lock", "()V") | ("unlock", "()V") => return Ok(Value::Null),
                        ("tryLock", "()Z") => return Ok(Value::Bool(true)),
                        _ => {}
                    }
                }
            }
            if let Value::Map(_) = target {
                if name == "inverse" && descriptor == "()Lcom/google/common/collect/BiMap;" {
                    return Ok(Value::Map(Rc::new(RefCell::new(BTreeMap::new()))));
                }
            }
            if let Value::Array(items) = target {
                if name == "clone" && descriptor == "()Ljava/lang/Object;" {
                    return Ok(Value::Array(Rc::new(RefCell::new(items.borrow().clone()))));
                }
            }
            if let Some(result) = self.call_special(target, owner, name, descriptor, args.clone(), depth)? {
                return Ok(result);
            }
        }
        let search_class = match &receiver {
            Some(Value::Object(object)) => object.borrow().class.clone(),
            Some(Value::Block(class)) => class.clone(),
            Some(_) => owner.to_string(),
            None => owner.to_string(),
        };
        let Some((class, method)) = self.find_method(&search_class, name, descriptor)? else {
            if matches!(owner, "java/lang/Object" | "java/lang/StringBuilder" | "java/lang/String" | "java/lang/Boolean" | "java/lang/Integer" | "java/util/Collection" | "java/util/Random" | "java/io/PrintStream" | "org/apache/logging/log4j/Logger" | "java/lang/Class") {
                return self.call_java(owner, receiver, name, descriptor, args);
            }
            return Err(format!(
                "method not found: {search_class}.{name}{descriptor} (owner {owner})"
            ));
        };
        if method.code.is_none() {
            if let Some(result) = self.call_special(receiver.as_ref().unwrap_or(&Value::Null), owner, name, descriptor, args.clone(), depth)? {
                return Ok(result);
            }
            let receiver_class = match &receiver { Some(Value::Object(o)) => o.borrow().class.clone(), Some(other) => format!("{other:?}"), None => "None".into() };
            return Err(format!("native method not modelled: {search_class}.{name}{descriptor} receiver={receiver_class}"));
        }
        self.exec_method(class, &method, receiver, args, depth + 1)
    }

    fn call_special(
        &mut self,
        target: &Value,
        owner: &str,
        name: &str,
        descriptor: &str,
        args: Vec<Value>,
        depth: usize,
    ) -> Result<Option<Value>, String> {
        if let Value::State(state) = target {
            return self.call_state(state, name, descriptor, args).map(Some);
        }
        if let Value::Object(object) = target {
            if object.borrow().class == "nf" && name == "<init>" && descriptor == "(Ljava/lang/String;)V" {
                let raw = args.first().cloned().and_then(|value| value.as_string()).unwrap_or_default();
                let (domain, path) = match raw.split_once(':') {
                    Some((domain, path)) => (if domain.is_empty() { "minecraft" } else { domain }, path),
                    None => ("minecraft", raw.as_str()),
                };
                let mut borrowed = object.borrow_mut();
                borrowed.fields.insert("nf.a".to_string(), Value::Str(domain.to_string()));
                borrowed.fields.insert("nf.b".to_string(), Value::Str(path.to_string()));
                borrowed.fields.insert("field".to_string(), Value::Str(format!("{domain}:{path}")));
                return Ok(Some(Value::Null));
            }
            if object.borrow().class == "akp" && matches!(descriptor, "(Laow;Laip;F)V" | "(Lain;Laip;F)V" | "(Laip;Laip;F)V") {
                self.capture_smelting(descriptor, &args)?;
                return Ok(Some(Value::Null));
            }
            if object.borrow().class == "aip" {
                match (name, descriptor) {
                    ("b", "()Z") => return Ok(Some(Value::Bool(Vm::field_i32(target, "count") <= 0))),
                    ("c", "()Lain;") => return Ok(Some(Vm::field_of(target, "first"))),
                    ("j", "()I") => return Ok(Some(Value::Int(Vm::field_i32(target, "meta")))),
                    _ => {}
                }
            }
            if object.borrow().class == "amy" {
                match (name, descriptor) {
                    ("o", "(Let;)Lawt;") => {
                        return Ok(Some(Value::State(Rc::new(StateObj {
                            block: "aom".to_string(),
                            values: BTreeMap::new(),
                            block_object: None,
                        }))));
                    }
                    ("d", "(Let;)Z") => return Ok(Some(Value::Bool(true))),
                    ("r", "(Let;)Lavj;") => {
                        let closed = self.get_static("awb$a", "a", "Lawb$a;")?;
                        return Ok(Some(Value::Object(Rc::new(RefCell::new(Object {
                            class: "awb".to_string(),
                            fields: BTreeMap::from([("awb.i".to_string(), closed)]),
                        })))));
                    }
                    ("b", "(Let;)Lanh;") => return Ok(Some(Value::Null)),
                    ("b", "(Let;I)I") => return Ok(Some(Value::Int(0))),
                    ("a", "(Let;Lfa;)I") => return Ok(Some(Value::Int(0))),
                    ("N", "()Lamz;") => return Ok(Some(Value::Null)),
                    _ => {}
                }
            }
        }
        if let Value::Container(container) = target {
            return self.call_container(container, name, descriptor).map(Some);
        }
        if let Value::Block(_) = target {
            if owner == "aow" && name == "t" && descriptor == "()Lawt;" {
                return Err("block getDefaultState reached without object".into());
            }
        }
        if let Value::Bool(flag) = target {
            match (name, descriptor) {
                ("booleanValue", "()Z") => return Ok(Some(Value::Bool(*flag))),
                ("equals", "(Ljava/lang/Object;)Z") => {
                    let right = match args.first() {
                        Some(Value::Bool(other)) => *other,
                        Some(Value::Object(object)) => matches!(object.borrow().fields.get("value"), Some(Value::Bool(true))) && *flag,
                        _ => false,
                    };
                    return Ok(Some(Value::Bool(*flag == right)));
                }
                _ => {}
            }
        }
        if let Value::Int(number) = target {
            if name == "intValue" && descriptor == "()I" {
                return Ok(Some(Value::Int(*number)));
            }
        }
        if let Value::Float(number) = target {
            if matches!(name, "floatValue" | "doubleValue") {
                return Ok(Some(Value::Float(*number)));
            }
        }
        if let Value::Double(number) = target {
            if name == "doubleValue" {
                return Ok(Some(Value::Double(*number)));
            }
        }
        if let Value::Map(map) = target {
            match (name, descriptor) {
                ("put", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;") => {
                    let key = map_lookup_key(args.first());
                    let value = args.get(1).cloned().unwrap_or(Value::Null);
                    let previous = map.borrow_mut().insert(key, value);
                    return Ok(Some(previous.unwrap_or(Value::Null)));
                }
                ("get", "(Ljava/lang/Object;)Ljava/lang/Object;") => {
                    let key = map_lookup_key(args.first());
                    return Ok(Some(map.borrow().get(&key).cloned().unwrap_or(Value::Null)));
                }
                ("get", "(Ljava/lang/Object;)Ljava/util/Collection;") => {
                    let key = map_lookup_key(args.first());
                    if let Some(existing) = map.borrow().get(&key).cloned() { return Ok(Some(existing)); }
                    let created = Value::Array(Rc::new(RefCell::new(Vec::new())));
                    map.borrow_mut().insert(key, created.clone());
                    return Ok(Some(created));
                }
                ("put", "(Ljava/lang/Object;Ljava/lang/Object;)Z") => {
                    let key = map_lookup_key(args.first());
                    let value = args.get(1).cloned().unwrap_or(Value::Null);
                    let existing = map.borrow().get(&key).cloned();
                    match existing {
                        Some(Value::Array(items)) => { items.borrow_mut().push(value); }
                        Some(Value::Object(obj)) => { obj.borrow_mut().fields.insert("__multimap_added".into(), value); }
                        _ => { map.borrow_mut().insert(key, Value::Array(Rc::new(RefCell::new(vec![value])))); }
                    }
                    return Ok(Some(Value::Bool(true)));
                }
                ("containsKey", "(Ljava/lang/Object;)Z") => {
                    let key = map_lookup_key(args.first());
                    return Ok(Some(Value::Bool(map.borrow().contains_key(&key))));
                }
                ("size", "()I") => {
                    return Ok(Some(Value::Int(map.borrow().len() as i32)));
                }
                ("values", "()Ljava/util/Collection;") => {
                    let values: Vec<Value> = map.borrow().values().cloned().collect();
                    return Ok(Some(Value::Array(Rc::new(RefCell::new(values)))));
                }
                ("keySet", "()Ljava/util/Set;") => {
                    let values: Vec<Value> = map.borrow().keys().map(|key| Value::Str(key.clone())).collect();
                    return Ok(Some(Value::Array(Rc::new(RefCell::new(values)))));
                }
                _ => {}
            }
        }
        if let Value::Str(text) = target {
            match (name, descriptor) {
                ("toLowerCase", "(Ljava/util/Locale;)Ljava/lang/String;")
                | ("toLowerCase", "()Ljava/lang/String;") => {
                    return Ok(Some(Value::Str(text.to_lowercase())));
                }
                ("toUpperCase", "(Ljava/util/Locale;)Ljava/lang/String;")
                | ("toUpperCase", "()Ljava/lang/String;") => {
                    return Ok(Some(Value::Str(text.to_uppercase())));
                }
                ("isEmpty", "()Z") => return Ok(Some(Value::Bool(text.is_empty()))),
                ("substring", "(II)Ljava/lang/String;") => {
                    let start = args.first().and_then(Value::as_int).unwrap_or(0).max(0) as usize;
                    let end = args.get(1).and_then(Value::as_int).unwrap_or(text.len() as i32).max(0) as usize;
                    let chars: Vec<char> = text.chars().collect();
                    let slice: String = chars
                        .get(start..end.min(chars.len()))
                        .map(|part| part.iter().collect())
                        .unwrap_or_default();
                    return Ok(Some(Value::Str(slice)));
                }
                ("substring", "(I)Ljava/lang/String;") => {
                    let start = args.first().and_then(Value::as_int).unwrap_or(0).max(0) as usize;
                    let chars: Vec<char> = text.chars().collect();
                    let slice: String = chars
                        .get(start.min(chars.len())..)
                        .map(|part| part.iter().collect())
                        .unwrap_or_default();
                    return Ok(Some(Value::Str(slice)));
                }
                ("charAt", "(I)C") => {
                    let index = args.first().and_then(Value::as_int).unwrap_or(0).max(0) as usize;
                    let value = text.chars().nth(index).map(|ch| ch as i32).unwrap_or(0);
                    return Ok(Some(Value::Int(value)));
                }
                ("trim", "()Ljava/lang/String;") => return Ok(Some(Value::Str(text.trim().to_string()))),
                ("indexOf", "(I)I") => {
                    let needle = args.first().and_then(Value::as_int).unwrap_or(0) as u8 as char;
                    let position = text
                        .char_indices()
                        .position(|(_, ch)| ch == needle)
                        .map(|index| index as i32)
                        .unwrap_or(-1);
                    return Ok(Some(Value::Int(position)));
                }
                ("indexOf", "(Ljava/lang/String;)I") => {
                    let needle = match args.first() { Some(Value::Str(value)) => value.clone(), _ => String::new() };
                    return Ok(Some(Value::Int(text.find(&needle).map(|i| i as i32).unwrap_or(-1))));
                }
                ("equalsIgnoreCase", "(Ljava/lang/String;)Z") => {
                    let right = match args.first() { Some(Value::Str(value)) => value, _ => "" };
                    return Ok(Some(Value::Bool(text.eq_ignore_ascii_case(right))));
                }
                ("startsWith", "(Ljava/lang/String;)Z") => {
                    let prefix = match args.first() { Some(Value::Str(value)) => value.as_str(), _ => "" };
                    return Ok(Some(Value::Bool(text.starts_with(prefix))));
                }
                ("endsWith", "(Ljava/lang/String;)Z") => {
                    let suffix = match args.first() { Some(Value::Str(value)) => value.as_str(), _ => "" };
                    return Ok(Some(Value::Bool(text.ends_with(suffix))));
                }
                ("replaceAll", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;") => {
                    let pattern = match args.first() {
                        Some(Value::Str(value)) => value.clone(),
                        _ => String::new(),
                    };
                    let replacement = match args.get(1) {
                        Some(Value::Str(value)) => value.clone(),
                        _ => String::new(),
                    };
                    let replaced = replace_simple_pattern(&text, &pattern, &replacement);
                    return Ok(Some(Value::Str(replaced)));
                }
                ("equals", "(Ljava/lang/Object;)Z") => {
                    let equal = match args.first() {
                        Some(Value::Str(other)) => text == other,
                        Some(Value::Object(object)) => {
                            matches!(object.borrow().fields.get("value"), Some(Value::Str(other)) if other == text)
                        }
                        _ => false,
                    };
                    return Ok(Some(Value::Bool(equal)));
                }
                ("length", "()I") => return Ok(Some(Value::Int(text.chars().count() as i32))),
                _ => {}
            }
        }
        if let Value::Object(object) = target {
            let class = object.borrow().class.clone();
            if class == "nf" && name == "toString" && descriptor == "()Ljava/lang/String;" {
                let borrowed = object.borrow();
                if let Some(Value::Str(field)) = borrowed.fields.get("field") {
                    return Ok(Some(Value::Str(field.clone())));
                }
                let domain = match borrowed.fields.get("nf.a").or_else(|| borrowed.fields.get("a")) { Some(Value::Str(s)) => s.clone(), _ => "minecraft".into() };
                let path = match borrowed.fields.get("nf.b").or_else(|| borrowed.fields.get("b")) { Some(Value::Str(s)) => s.clone(), _ => String::new() };
                return Ok(Some(Value::Str(format!("{domain}:{path}"))));
            }
            if class == "com/google/gson/GsonBuilder" {
                return Ok(Some(target.clone()));
            }
            if class == "com/google/gson/Gson" {
                return match name {
                    "toJson" => Ok(Some(Value::Str("{}".to_string()))),
                    _ => Ok(Some(Value::Null)),
                };
            }
            if matches!(class.as_str(), "fh" | "ey") {
                let (keys, values, ids) = {
                    let mut borrowed = object.borrow_mut();
                    let keys = match borrowed.fields.get("keys") {
                        Some(Value::Array(array)) => array.clone(),
                        _ => { let a = Rc::new(RefCell::new(Vec::new())); borrowed.fields.insert("keys".into(), Value::Array(a.clone())); a }
                    };
                    let values = match borrowed.fields.get("values") {
                        Some(Value::Array(array)) => array.clone(),
                        _ => { let a = Rc::new(RefCell::new(Vec::new())); borrowed.fields.insert("values".into(), Value::Array(a.clone())); a }
                    };
                    let ids = match borrowed.fields.get("ids") {
                        Some(Value::Array(array)) => array.clone(),
                        _ => { let a = Rc::new(RefCell::new(Vec::new())); borrowed.fields.insert("ids".into(), Value::Array(a.clone())); a }
                    };
                    (keys, values, ids)
                };
                let find_value = |key: &Value| -> Option<Value> {
                    let wanted = map_lookup_key(Some(key));
                    let keys_ref = keys.borrow();
                    let values_ref = values.borrow();
                    for (index, stored) in keys_ref.iter().enumerate() {
                        if map_lookup_key(Some(stored)) == wanted {
                            return values_ref.get(index).cloned();
                        }
                    }
                    None
                };
                match (name, descriptor) {
                    ("a", "()V") => return Ok(Some(Value::Null)),
                    ("a", "(ILjava/lang/Object;Ljava/lang/Object;)V") => {
                        let id = args.first().and_then(Value::as_int).unwrap_or(0);
                        let key = args.get(1).cloned().unwrap_or(Value::Null);
                        let value = args.get(2).cloned().unwrap_or(Value::Null);
                        attach_registry_key(&value, &key, Some(id));
                        ids.borrow_mut().push(Value::Int(id));
                        keys.borrow_mut().push(key);
                        values.borrow_mut().push(value);
                        return Ok(Some(Value::Null));
                    }
                    ("a", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;") => {
                        let key = args.first().cloned().unwrap_or(Value::Null);
                        let value = args.get(1).cloned().unwrap_or(Value::Null);
                        let previous = find_value(&key).unwrap_or(Value::Null);
                        let new_id = keys.borrow().len() as i32; attach_registry_key(&value, &key, Some(new_id)); ids.borrow_mut().push(Value::Int(new_id));
                        keys.borrow_mut().push(key);
                        values.borrow_mut().push(value);
                        return Ok(Some(previous));
                    }
                    ("a", "(I)Ljava/lang/Object;") => {
                        let wanted = args.first().and_then(Value::as_int).unwrap_or(-1);
                        let ids_ref = ids.borrow();
                        let values_ref = values.borrow();
                        for (index, id) in ids_ref.iter().enumerate() {
                            if id.as_int() == Some(wanted) {
                                return Ok(Some(values_ref.get(index).cloned().unwrap_or(Value::Null)));
                            }
                        }
                        return Ok(Some(Value::Null));
                    }
                    ("a", "(Ljava/lang/Object;)I") => {
                        let key = args.first().cloned().unwrap_or(Value::Null);
                        let wanted = map_lookup_key(Some(&key));
                        let keys_ref = keys.borrow();
                        let ids_ref = ids.borrow();
                        for (index, stored) in keys_ref.iter().enumerate() {
                            if map_lookup_key(Some(stored)) == wanted {
                                return Ok(Some(ids_ref.get(index).cloned().unwrap_or(Value::Int(index as i32))));
                            }
                        }
                        return Ok(Some(Value::Int(-1)));
                    }
                    ("b", "(Ljava/lang/Object;)Ljava/lang/Object;") | ("c", "(Ljava/lang/Object;)Ljava/lang/Object;") => {
                        let key = args.first().cloned().unwrap_or(Value::Null);
                        return Ok(Some(find_value(&key).unwrap_or(Value::Null)));
                    }
                    ("d", "(Ljava/lang/Object;)Z") => {
                        let key = args.first().cloned().unwrap_or(Value::Null);
                        return Ok(Some(Value::Bool(find_value(&key).is_some())));
                    }
                    ("b", "()Ljava/util/Map;") => {
                        let mut map = BTreeMap::new();
                        for (key, value) in keys.borrow().iter().zip(values.borrow().iter()) {
                            map.insert(map_lookup_key(Some(key)), value.clone());
                        }
                        return Ok(Some(Value::Map(Rc::new(RefCell::new(map)))));
                    }
                    ("iterator", "()Ljava/util/Iterator;") => {
                        let items: Vec<Value> = values.borrow().clone();
                        let iterator = Value::Object(Rc::new(RefCell::new(Object {
                            class: "fake/Iterator".to_string(),
                            fields: BTreeMap::from([
                                ("items".to_string(), Value::Array(Rc::new(RefCell::new(items)))),
                                ("index".to_string(), Value::Int(0)),
                            ]),
                        })));
                        return Ok(Some(iterator));
                    }
                    _ => return Err(format!("fh registry method not modelled: {name}{descriptor}")),
                }
            }
            if matches!(class.as_str(), "it/unimi/dsi/fastutil/ints/Int2ObjectOpenHashMap" | "it/unimi/dsi/fastutil/ints/Int2ObjectLinkedOpenHashMap" | "it/unimi/dsi/fastutil/ints/Int2ObjectMap") {
                let map = {
                    let mut borrowed = object.borrow_mut();
                    if let Some(existing) = borrowed.fields.get("map") { existing.clone() } else {
                        let created = Value::Map(Rc::new(RefCell::new(BTreeMap::new())));
                        borrowed.fields.insert("map".to_string(), created.clone());
                        created
                    }
                };
                let key = args.first().map(|v| match v { Value::Int(n) => format!("int:{n}"), other => map_lookup_key(Some(other)) });
                match (name, descriptor) {
                    ("put", "(ILjava/lang/Object;)Ljava/lang/Object;") => {
                        if let (Some(key), Some(value)) = (key, args.get(1).cloned()) {
                            if let Value::Map(map_ref) = &map { return Ok(Some(map_ref.borrow_mut().insert(key, value).unwrap_or(Value::Null))); }
                        }
                        return Ok(Some(Value::Null));
                    }
                    ("get", "(I)Ljava/lang/Object;") => {
                        if let (Some(key), Value::Map(map_ref)) = (key, &map) { return Ok(Some(map_ref.borrow().get(&key).cloned().unwrap_or(Value::Null))); }
                        return Ok(Some(Value::Null));
                    }
                    ("containsKey", "(I)Z") => {
                        if let (Some(key), Value::Map(map_ref)) = (key, &map) { return Ok(Some(Value::Bool(map_ref.borrow().contains_key(&key)))); }
                        return Ok(Some(Value::Bool(false)));
                    }
                    ("remove", "(I)Ljava/lang/Object;") => {
                        if let (Some(key), Value::Map(map_ref)) = (key, &map) { return Ok(Some(map_ref.borrow_mut().remove(&key).unwrap_or(Value::Null))); }
                        return Ok(Some(Value::Null));
                    }
                    ("size", "()I") => { if let Value::Map(map_ref) = &map { return Ok(Some(Value::Int(map_ref.borrow().len() as i32))); } return Ok(Some(Value::Int(0))); }
                    ("isEmpty", "()Z") => { if let Value::Map(map_ref) = &map { return Ok(Some(Value::Bool(map_ref.borrow().is_empty()))); } return Ok(Some(Value::Bool(true))); }
                    ("clear", "()V") => { if let Value::Map(map_ref) = &map { map_ref.borrow_mut().clear(); } return Ok(Some(Value::Null)); }
                    _ => {
                        if name == "defaultReturnValue" || name == "defaultReturnValue" { return Ok(Some(Value::Null)); }
                    }
                }
            }
            if matches!(class.as_str(), "java/util/IdentityHashMap" | "java/util/HashMap" | "java/util/LinkedHashMap" | "java/util/TreeMap") {
                let map = {
                    let mut borrowed = object.borrow_mut();
                    if let Some(existing) = borrowed.fields.get("map") {
                        existing.clone()
                    } else {
                        let created = Value::Map(Rc::new(RefCell::new(BTreeMap::new())));
                        borrowed.fields.insert("map".to_string(), created.clone());
                        created
                    }
                };
                return self.call_special(&map, "java/util/Map", name, descriptor, args, depth);
            }
            if class == "fake/Iterator" {
                match (name, descriptor) {
                    ("hasNext", "()Z") => {
                        let borrowed = object.borrow();
                        let index = borrowed.fields.get("index").and_then(Value::as_int).unwrap_or(0) as usize;
                        let length = match borrowed.fields.get("items") {
                            Some(Value::Array(items)) => items.borrow().len(),
                            _ => 0,
                        };
                        return Ok(Some(Value::Bool(index < length)));
                    }
                    ("next", "()Ljava/lang/Object;") => {
                        let mut borrowed = object.borrow_mut();
                        let index = borrowed.fields.get("index").and_then(Value::as_int).unwrap_or(0) as usize;
                        let item = match borrowed.fields.get("items") {
                            Some(Value::Array(items)) => items.borrow().get(index).cloned(),
                            _ => None,
                        };
                        borrowed.fields.insert("index".to_string(), Value::Int(index as i32 + 1));
                        return Ok(Some(item.unwrap_or(Value::Null)));
                    }
                    ("remove", "()V") => {
                        let mut borrowed = object.borrow_mut();
                        let index = borrowed.fields.get("index").and_then(Value::as_int).unwrap_or(0);
                        if index > 0 {
                            if let Some(Value::Array(items)) = borrowed.fields.get("items") {
                                let mut items = items.borrow_mut();
                                let at = (index as usize - 1).min(items.len().saturating_sub(1));
                                if at < items.len() {
                                    items.remove(at);
                                }
                            }
                            borrowed.fields.insert("index".to_string(), Value::Int(index - 1));
                        }
                        return Ok(Some(Value::Null));
                    }
                    _ => {}
                }
            }
            if class == "fake/Registry" {
                match (name, descriptor) {
                    ("a", "()V") => return Ok(Some(Value::Null)),
                    ("c", "(Ljava/lang/Object;)Ljava/lang/Object;") => return Ok(Some(Value::Null)),
                    ("iterator", "()Ljava/util/Iterator;") => {
                        return Ok(Some(Value::Array(Rc::new(RefCell::new(Vec::new())))))
                    }
                    _ => return Err(format!("fake registry method not modelled: {name}{descriptor}")),
                }
            }
            if class == "fake/IdMap" {
                match (name, descriptor) {
                    ("a", "(Ljava/lang/Object;I)V") => return Ok(Some(Value::Null)),
                    _ => return Err(format!("fake id map method not modelled: {name}{descriptor}")),
                }
            }
            if class == "java/lang/StringBuilder" {
                if name == "<init>" {
                    let initial = match args.first() {
                        Some(Value::Str(text)) => text.clone(),
                        Some(Value::Int(value)) if descriptor == "(C)V" => {
                            char::from_u32(*value as u32).map(|ch| ch.to_string()).unwrap_or_default()
                        }
                        Some(Value::Int(value)) => value.to_string(),
                        _ => String::new(),
                    };
                    if !initial.is_empty() {
                        object
                            .borrow_mut()
                            .fields
                            .insert("text".to_string(), Value::Str(initial));
                    }
                    return Ok(Some(Value::Null));
                }
                if name == "length" && descriptor == "()I" {
                    let length = match object.borrow().fields.get("text") {
                        Some(Value::Str(text)) => text.chars().count() as i32,
                        _ => 0,
                    };
                    return Ok(Some(Value::Int(length)));
                }
                if name == "append" {
                    let addition = match args.first() {
                        Some(Value::Str(text)) => text.clone(),
                        Some(Value::Class(name)) => name.clone(),
                        Some(Value::Int(value)) if descriptor == "(C)Ljava/lang/StringBuilder;" => {
                            char::from_u32(*value as u32).map(|ch| ch.to_string()).unwrap_or_default()
                        }
                        Some(Value::Int(value)) => value.to_string(),
                        Some(Value::Bool(value)) => if *value { "true".into() } else { "false".into() },
                        Some(Value::Null) => "null".into(),
                        Some(other) => format!("{other:?}"),
                        None => String::new(),
                    };
                    let previous = match object.borrow().fields.get("text").cloned() {
                        Some(Value::Str(text)) => text,
                        Some(Value::Null) | None => String::new(),
                        Some(other) => format!("{other:?}"),
                    };
                    let combined = format!("{previous}{addition}");
                    object
                        .borrow_mut()
                        .fields
                        .insert("text".to_string(), Value::Str(combined));
                    return Ok(Some(Value::Object(object.clone())));
                }
                if name == "toString" && descriptor == "()Ljava/lang/String;" {
                    let text = match object.borrow().fields.get("text").cloned() {
                        Some(Value::Str(text)) => Value::Str(text),
                        _ => Value::Str(String::new()),
                    };
                    return Ok(Some(text));
                }
            }
            if matches!(class.as_str(), "java/lang/Byte" | "java/lang/Short" | "java/lang/Long") {
                match (name, descriptor) {
                    ("byteValue", "()B") | ("shortValue", "()S") | ("intValue", "()I") => {
                        let value = match object.borrow().fields.get("value").cloned() {
                            Some(Value::Int(value)) => value,
                            Some(Value::Long(value)) => value as i32,
                            _ => 0,
                        };
                        return Ok(Some(Value::Int(value)));
                    }
                    ("longValue", "()J") => {
                        let value = match object.borrow().fields.get("value").cloned() {
                            Some(Value::Int(value)) => value as i64,
                            Some(Value::Long(value)) => value,
                            _ => 0,
                        };
                        return Ok(Some(Value::Long(value)));
                    }
                    _ => {}
                }
            }
            if class == "java/lang/Boolean" {
                match (name, descriptor) {
                    ("booleanValue", "()Z") => {
                        let value = match object.borrow().fields.get("value").cloned() {
                            Some(Value::Bool(value)) => value,
                            _ => false,
                        };
                        return Ok(Some(Value::Bool(value)));
                    }
                    ("equals", "(Ljava/lang/Object;)Z") => {
                        let left = match object.borrow().fields.get("value").cloned() {
                            Some(Value::Bool(value)) => value,
                            _ => false,
                        };
                        let right = match args.first() {
                            Some(Value::Bool(value)) => *value,
                            Some(Value::Object(other)) => matches!(other.borrow().fields.get("value"), Some(Value::Bool(true))),
                            _ => false,
                        };
                        return Ok(Some(Value::Bool(left == right)));
                    }
                    _ => {}
                }
            }
            if class == "java/lang/Integer" {
                match (name, descriptor) {
                    ("intValue", "()I") => {
                        let value = match object.borrow().fields.get("value").cloned() {
                            Some(Value::Int(value)) => value,
                            Some(Value::Str(text)) => text.parse::<i32>().unwrap_or(0),
                            _ => 0,
                        };
                        return Ok(Some(Value::Int(value)));
                    }
                    ("equals", "(Ljava/lang/Object;)Z") => {
                        let left = match object.borrow().fields.get("value").cloned() {
                            Some(Value::Int(value)) => value,
                            _ => 0,
                        };
                        let equal = match args.first() {
                            Some(Value::Int(value)) => *value == left,
                            Some(Value::Object(other)) => matches!(other.borrow().fields.get("value"), Some(Value::Int(value)) if *value == left),
                            _ => false,
                        };
                        return Ok(Some(Value::Bool(equal)));
                    }
                    _ => {}
                }
            }
            if class == "java/lang/String" {
                match (name, descriptor) {
                    ("equals", "(Ljava/lang/Object;)Z") => {
                        let left = object.borrow().fields.get("value").cloned();
                        let equal = match (left, args.first()) {
                            (Some(Value::Str(a)), Some(Value::Str(b))) => a == *b,
                            _ => false,
                        };
                        return Ok(Some(Value::Bool(equal)));
                    }
                    ("length", "()I") => {
                        let length = match object.borrow().fields.get("value").cloned() {
                            Some(Value::Str(text)) => text.chars().count() as i32,
                            _ => 0,
                        };
                        return Ok(Some(Value::Int(length)));
                    }
                    _ => {}
                }
            }
            let is_enum_object = {
                let borrowed = object.borrow();
                borrowed.fields.contains_key("ordinal") || borrowed.fields.contains_key("name")
            };
            if class == "java/lang/Enum" || is_enum_object || self.find_method(&class, name, descriptor)?.is_some() {
                if name == "ordinal" && descriptor == "()I" {
                    let ordinal = match object.borrow().fields.get("ordinal").cloned() {
                        Some(Value::Int(value)) => value,
                        _ => 0,
                    };
                    return Ok(Some(Value::Int(ordinal)));
                }
                if name == "name" && descriptor == "()Ljava/lang/String;" {
                    let text = match object.borrow().fields.get("name").cloned() {
                        Some(Value::Str(text)) => text,
                        _ => String::new(),
                    };
                    return Ok(Some(Value::Str(text)));
                }
                if name == "toString" && descriptor == "()Ljava/lang/String;" {
                    if let Some((class_rc, method)) = self.find_method(&class, "toString", descriptor)? {
                        if class_rc.name != "java/lang/Enum" && method.code.is_some() {
                            return self.exec_method(class_rc, &method, Some(target.clone()), args, depth + 1).map(Some);
                        }
                    }
                    let text = match object.borrow().fields.get("name").cloned() {
                        Some(Value::Str(text)) => text,
                        _ => String::new(),
                    };
                    return Ok(Some(Value::Str(text)));
                }
            }
            if name == "equals" && descriptor == "(Ljava/lang/Object;)Z" {
                let equal = match args.first() {
                    Some(Value::Object(other)) => Rc::ptr_eq(object, other),
                    Some(Value::Str(right)) => matches!(object.borrow().fields.get("value"), Some(Value::Str(left)) if left == right),
                    Some(Value::Null) => false,
                    _ => false,
                };
                return Ok(Some(Value::Bool(equal)));
            }
        }
        if let Value::Array(array) = target {
            match (name, descriptor) {
                ("iterator", "()Ljava/util/Iterator;") => {
                    return Ok(Some(Value::Object(Rc::new(RefCell::new(Object {
                        class: "fake/Iterator".to_string(),
                        fields: BTreeMap::from([
                            ("items".to_string(), Value::Array(array.clone())),
                            ("index".to_string(), Value::Int(0)),
                        ]),
                    })))));
                }
                ("isEmpty", "()Z") => {
                    let length = array.borrow().len();
                    return Ok(Some(Value::Bool(length == 0)));
                }
                ("size", "()I") => {
                    let length = array.borrow().len();
                    return Ok(Some(Value::Int(length as i32)));
                }
                ("get", "(I)Ljava/lang/Object;") => {
                    let index = args.first().and_then(Value::as_int).unwrap_or(0).max(0) as usize;
                    return Ok(Some(array.borrow().get(index).cloned().unwrap_or(Value::Null)));
                }
                ("set", "(ILjava/lang/Object;)Ljava/lang/Object;") => {
                    let index = args.first().and_then(Value::as_int).unwrap_or(0).max(0) as usize;
                    let value = args.get(1).cloned().unwrap_or(Value::Null);
                    let mut borrowed = array.borrow_mut();
                    if index < borrowed.len() {
                        let previous = std::mem::replace(&mut borrowed[index], value);
                        return Ok(Some(previous));
                    }
                    borrowed.push(value);
                    return Ok(Some(Value::Null));
                }
                ("add", "(ILjava/lang/Object;)V") => {
                    let index = args.first().and_then(Value::as_int).unwrap_or(0).max(0) as usize;
                    let value = args.get(1).cloned().unwrap_or(Value::Null);
                    let mut borrowed = array.borrow_mut();
                    let at = index.min(borrowed.len());
                    borrowed.insert(at, value);
                    return Ok(Some(Value::Null));
                }
                ("hasNext", "()Z") => return Ok(Some(Value::Bool(false))),
                ("next", "()Ljava/lang/Object;") => return Ok(Some(Value::Null)),
                ("clear", "()V") => {
                    array.borrow_mut().clear();
                    return Ok(Some(Value::Null));
                }
                ("add", "(Ljava/lang/Object;)Z") => {
                    let value = args.first().cloned().unwrap_or(Value::Null);
                    array.borrow_mut().push(value);
                    return Ok(Some(Value::Bool(true)));
                }
                ("contains", "(Ljava/lang/Object;)Z") => {
                    let needle = args.first().cloned().unwrap_or(Value::Null);
                    let found = array.borrow().iter().any(|item| match (item, &needle) {
                        (Value::Object(left), Value::Object(right)) => Rc::ptr_eq(left, right),
                        (Value::Block(left), Value::Block(right)) => left == right,
                        (Value::Block(left), Value::Object(right)) => *left == right.borrow().class,
                        (Value::Object(left), Value::Block(right)) => left.borrow().class == *right,
                        (Value::Str(left), Value::Str(right)) => left == right,
                        (Value::Int(left), Value::Int(right)) => left == right,
                        (Value::Bool(left), Value::Bool(right)) => left == right,
                        _ => false,
                    });
                    return Ok(Some(Value::Bool(found)));
                }
                ("toArray", "([Ljava/lang/Object;)[Ljava/lang/Object;") => {
                    let destination = match args.first() {
                        Some(Value::Array(destination)) => destination.clone(),
                        _ => Rc::new(RefCell::new(Vec::new())),
                    };
                    let values = array.borrow().clone();
                    let mut slots = destination.borrow_mut();
                    if slots.len() < values.len() {
                        slots.resize(values.len(), Value::Null);
                    }
                    for (index, value) in values.into_iter().enumerate() {
                        slots[index] = value;
                    }
                    drop(slots);
                    return Ok(Some(Value::Array(destination)));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    fn call_java(
        &mut self,
        owner: &str,
        receiver: Option<Value>,
        name: &str,
        descriptor: &str,
        args: Vec<Value>,
    ) -> Result<Value, String> {
        if owner == "java/lang/Class" {
            let class_name = match receiver.as_ref() {
                Some(Value::Class(name)) => Some(name.clone()),
                Some(Value::Object(object)) => object.borrow().fields.get("name").and_then(Value::as_string),
                _ => None,
            };
            return match name {
                "getResource" | "getResourceAsStream" | "getClassLoader" | "getComponentType" => Ok(Value::Null),
                "getName" => Ok(Value::Str(class_name.unwrap_or_default().replace('/', "."))),
                "getCanonicalName" | "getSimpleName" => {
                    let raw = class_name.unwrap_or_default();
                    let simple = raw.rsplit('/').next().unwrap_or(&raw).to_string();
                    Ok(Value::Str(if name == "getSimpleName" { simple } else { raw.replace('/', ".") }))
                }
                "getSuperclass" => {
                    let Some(raw) = class_name else { return Ok(Value::Null) };
                    if raw == "java/lang/Object" { return Ok(Value::Null); }
                    if raw.contains('/') {
                        return Ok(if raw == "java/lang/Object" { Value::Null } else { Value::Class("java/lang/Object".into()) });
                    }
                    match self.classes.load(&raw) {
                        Ok(class) => Ok(if class.super_name.is_empty() { Value::Null } else { Value::Class(class.super_name.clone()) }),
                        Err(_) => Ok(Value::Null),
                    }
                }
                "isInterface" => Ok(Value::Bool(false)),
                "getConstructor" | "getDeclaredConstructor" => Ok(Value::Object(Rc::new(RefCell::new(Object {
                    class: "java/lang/reflect/Constructor".into(),
                    fields: BTreeMap::new(),
                })))),
                _ => Err(format!("unmodelled Class method {name}{descriptor}")),
            };
        }
        if owner == "org/apache/logging/log4j/Logger" {
            return match name {
                "isDebugEnabled" | "isTraceEnabled" | "isInfoEnabled" => Ok(Value::Bool(false)),
                _ => Ok(Value::Null),
            };
        }
        if owner == "java/io/PrintStream" && matches!(name, "println" | "print" | "flush") {
            return Ok(Value::Null);
        }
        if owner == "java/util/Random" {
            const MULTIPLIER: u64 = 0x5DEECE66D;
            const ADDEND: u64 = 0xB;
            const MASK: u64 = (1u64 << 48) - 1;
            let mut state = match receiver.as_ref() {
                Some(Value::Object(object)) => match object.borrow().fields.get("random.seed") {
                    Some(Value::Long(seed)) => (*seed as u64) & MASK,
                    Some(Value::Int(seed)) => (*seed as u64) & MASK,
                    _ => 0,
                },
                _ => 0,
            };
            let mut advance = |bits: u32| -> i32 {
                state = state.wrapping_mul(MULTIPLIER).wrapping_add(ADDEND) & MASK;
                (state >> (48 - bits)) as i32
            };
            let is_seed = name == "setSeed";
            let result = match (name, descriptor) {
                ("nextDouble", "()D") => {
                    let high = advance(26) as i64;
                    let low = advance(27) as i64;
                    Ok(Value::Double(((high << 27) + low) as f64 / ((1u64 << 53) as f64)))
                }
                ("nextFloat", "()F") => Ok(Value::Float(advance(24) as f32 / ((1u32 << 24) as f32))),
                ("nextInt", "()I") => Ok(Value::Int(advance(32))),
                ("nextInt", "(I)I") => {
                    let bound = args.first().and_then(Value::as_int).unwrap_or(1);
                    if bound <= 0 {
                        Err("Random.nextInt bound must be positive".to_string())
                    } else if bound & (bound - 1) == 0 {
                        Ok(Value::Int(((bound as i64).wrapping_mul(advance(31) as i64) >> 31) as i32))
                    } else {
                        loop {
                            let bits = advance(31);
                            let val = bits % bound;
                            if bits - val + (bound - 1) >= 0 {
                                break Ok(Value::Int(val));
                            }
                        }
                    }
                }
                ("nextLong", "()J") => {
                    let high = advance(32) as i64;
                    let low = advance(32) as i64;
                    Ok(Value::Long((high << 32).wrapping_add(low)))
                }
                ("nextBoolean", "()Z") => Ok(Value::Bool(advance(1) != 0)),
                ("setSeed", "(J)V") => {
                    let seed = match args.first() {
                        Some(Value::Long(value)) => *value,
                        Some(Value::Int(value)) => *value as i64,
                        _ => 0,
                    };
                    state = ((seed as u64) ^ MULTIPLIER) & MASK;
                    Ok(Value::Null)
                }
                _ => Err(format!("unmodelled Random method {name}{descriptor}")),
            };
            if let Some(Value::Object(object)) = receiver.as_ref() {
                if !is_seed || name == "setSeed" {
                    object.borrow_mut().fields.insert("random.seed".to_string(), Value::Long(state as i64));
                }
            }
            return result;
        }
        if owner == "java/lang/Object" || (name == "toString" && descriptor == "()Ljava/lang/String;") {
            match (name, descriptor) {
                ("<init>", "()V") => return Ok(Value::Null),
                ("toString", "()Ljava/lang/String;") => {
                    let text = match receiver.as_ref() {
                        Some(Value::Str(text)) => text.clone(),
                        Some(Value::Object(object)) => {
                            let borrowed = object.borrow();
                            match borrowed.fields.get("value") {
                                Some(Value::Str(text)) => text.clone(),
                                Some(Value::Int(number)) => number.to_string(),
                                Some(Value::Bool(flag)) => flag.to_string(),
                                _ => borrowed.class.clone(),
                            }
                        }
                        Some(Value::Class(name)) => name.replace('/', "."),
                        Some(Value::Int(number)) => number.to_string(),
                        Some(Value::Long(number)) => number.to_string(),
                        Some(Value::Bool(flag)) => flag.to_string(),
                        _ => String::new(),
                    };
                    return Ok(Value::Str(text));
                }
                ("getClass", "()Ljava/lang/Class;") => {
                    let class = match receiver.as_ref() {
                        Some(Value::Object(object)) => object.borrow().class.clone(),
                        Some(Value::Str(_)) => "java/lang/String".to_string(),
                        Some(Value::Int(_)) => "java/lang/Integer".to_string(),
                        _ => "java/lang/Object".to_string(),
                    };
                    return Ok(Value::Class(class));
                }
                ("equals", "(Ljava/lang/Object;)Z") => {
                    let equal = match (receiver.as_ref(), args.first()) {
                        (Some(Value::Object(a)), Some(Value::Object(b))) => Rc::ptr_eq(a, b),
                        (Some(Value::Str(a)), Some(Value::Str(b))) => a == b,
                        (Some(Value::Int(a)), Some(Value::Int(b))) => a == b,
                        (Some(Value::Class(a)), Some(Value::Class(b))) => a == b,
                        (Some(Value::Null), Some(Value::Null)) => true,
                        _ => false,
                    };
                    return Ok(Value::Bool(equal));
                }
                ("hashCode", "()I") => {
                    let hash = match receiver.as_ref() {
                        Some(Value::Object(object)) => Rc::as_ptr(object) as usize as i32,
                        Some(Value::Str(text)) => text.bytes().fold(0i32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as i32)),
                        Some(Value::Int(number)) => *number,
                        _ => 0,
                    };
                    return Ok(Value::Int(hash));
                }
                ("notify", "()V") | ("notifyAll", "()V") => return Ok(Value::Null),
                _ => {}
            }
        }
        match (owner, name, descriptor) {
            ("java/lang/Object", "<init>", "()V") => Ok(Value::Null),
            _ => Err(format!("unmodelled Java method {owner}.{name}{descriptor} with {args:?}")),
        }
    }

    fn call_state(
        &mut self,
        state: &StateObj,
        name: &str,
        descriptor: &str,
        args: Vec<Value>,
    ) -> Result<Value, String> {
        match (name, descriptor) {
            ("a", "()Lbcz;")
            | ("b", "()Z")
            | ("c", "()I")
            | ("d", "()I")
            | ("e", "()Z")
            | ("f", "()Z")
            | ("g", "()Z")
            | ("h", "()Z")
            | ("i", "()Latj;")
            | ("j", "()F")
            | ("k", "()Z")
            | ("l", "()Z")
            | ("m", "()Z")
            | ("n", "()Z")
            | ("o", "()Lbdc;")
            | ("p", "()Z")
            | ("q", "()Z")
            | ("r", "()Z") => {
                let (block_method, block_desc) = match (name, descriptor) {
                    ("a", "()Lbcz;") => ("q", "(Lawt;)Lbcz;"),
                    ("b", "()Z") => ("l", "(Lawt;)Z"),
                    ("c", "()I") => ("m", "(Lawt;)I"),
                    ("d", "()I") => ("o", "(Lawt;)I"),
                    ("e", "()Z") => ("n", "(Lawt;)Z"),
                    ("f", "()Z") => ("p", "(Lawt;)Z"),
                    ("g", "()Z") => ("c", "(Lawt;)Z"),
                    ("h", "()Z") => ("a_", "(Lawt;)Z"),
                    ("i", "()Latj;") => ("a", "(Lawt;)Latj;"),
                    ("j", "()F") => ("f", "(Lawt;)F"),
                    ("k", "()Z") => ("r", "(Lawt;)Z"),
                    ("l", "()Z") => ("s", "(Lawt;)Z"),
                    ("m", "()Z") => ("g", "(Lawt;)Z"),
                    ("n", "()Z") => ("v", "(Lawt;)Z"),
                    ("o", "()Lbdc;") => ("h", "(Lawt;)Lbdc;"),
                    ("p", "()Z") => ("b", "(Lawt;)Z"),
                    ("q", "()Z") => ("k", "(Lawt;)Z"),
                    ("r", "()Z") => ("t", "(Lawt;)Z"),
                    _ => unreachable!(),
                };
                let block_class = state.block.clone();
                let block_value = state
                    .block_object
                    .clone()
                    .unwrap_or_else(|| Value::Block(block_class.clone()));
                return self.call_method(
                    &block_class,
                    Some(block_value),
                    block_method,
                    block_desc,
                    vec![Value::State(Rc::new(state.clone()))],
                    0,
                );
            }
            ("a", "(Lamy;Let;)Lbda;")
            | ("a", "(Lamy;Let;Lfa;)I")
            | ("b", "(Lamy;Let;)I")
            | ("b", "(Lamy;Let;Lfa;)I")
            | ("c", "(Lamy;Let;Lfa;)Z")
            | ("d", "(Lamy;Let;Lfa;)Lawr;") => {
                let block_class = state.block.clone();
                let block_value = state
                    .block_object
                    .clone()
                    .unwrap_or_else(|| Value::Block(block_class.clone()));
                let state_value = Value::State(Rc::new(state.clone()));
                let world = args.first().cloned().unwrap_or_else(dummy_block_world);
                let pos = args.get(1).cloned().unwrap_or_else(dummy_block_pos);
                let extra = args.get(2).cloned().unwrap_or(Value::Null);
                let (method, method_desc, call_args) = match (name, descriptor) {
                    ("a", "(Lamy;Let;)Lbda;") => ("c", "(Lawt;Lamy;Let;)Lbda;", vec![state_value, world, pos]),
                    ("a", "(Lamy;Let;Lfa;)I") => ("b", "(Lawt;Lamy;Let;Lfa;)I", vec![state_value, world, pos, extra]),
                    ("b", "(Lamy;Let;)I") => ("e", "(Lawt;Lamy;Let;)I", vec![state_value, world, pos]),
                    ("b", "(Lamy;Let;Lfa;)I") => ("c", "(Lawt;Lamy;Let;Lfa;)I", vec![state_value, world, pos, extra]),
                    ("c", "(Lamy;Let;Lfa;)Z") => ("a", "(Lawt;Lamy;Let;Lfa;)Z", vec![state_value, world, pos, extra]),
                    ("d", "(Lamy;Let;Lfa;)Lawr;") => ("a", "(Lamy;Lawt;Let;Lfa;)Lawr;", vec![world, state_value, pos, extra]),
                    _ => unreachable!(),
                };
                return self.call_method(&block_class, Some(block_value), method, method_desc, call_args, 0);
            }
            ("c", "(Lamy;Let;)Lawt;")
            | ("d", "(Lamy;Let;)Lbhb;")
            | ("e", "(Lamy;Let;)Lbhb;")
            | ("f", "(Lamy;Let;)Lbhe;") => {
                let block_class = state.block.clone();
                let block_value = state
                    .block_object
                    .clone()
                    .unwrap_or_else(|| Value::Block(block_class.clone()));
                let world = args.first().cloned().unwrap_or_else(dummy_block_world);
                let pos = args.get(1).cloned().unwrap_or_else(dummy_block_pos);
                let (method, method_desc) = match (name, descriptor) {
                    ("c", "(Lamy;Let;)Lawt;") => ("d", "(Lawt;Lamy;Let;)Lawt;"),
                    ("d", "(Lamy;Let;)Lbhb;") => ("a", "(Lawt;Lamy;Let;)Lbhb;"),
                    ("e", "(Lamy;Let;)Lbhb;") => ("b", "(Lawt;Lamy;Let;)Lbhb;"),
                    ("f", "(Lamy;Let;)Lbhe;") => ("f", "(Lawt;Lamy;Let;)Lbhe;"),
                    _ => unreachable!(),
                };
                return self.call_method(
                    &block_class,
                    Some(block_value),
                    method,
                    method_desc,
                    vec![Value::State(Rc::new(state.clone())), world, pos],
                    0,
                );
            }
            ("a", "(Laxj;Ljava/lang/Comparable;)Lawt;") => {
                let reference = match args.first() {
                    Some(Value::Property(reference)) => reference.clone(),
                    other => return Err(format!("withProperty property expected, got {other:?}")),
                };
                let property = self.property(&reference)?.clone();
                let value = match args.get(1) {
                    Some(value) => self.value_to_property_string(&property, value)?,
                    None => return Err("withProperty value missing".into()),
                };
                if !property.allowed.is_empty() && !property.allowed.contains(&value) {
                    return Err(format!(
                        "withProperty: {:?} is not allowed for {}.{} ({:?})",
                        value, property.owner, property.field, property.allowed
                    ));
                }
                let mut values = state.values.clone();
                values.insert(property.name.clone(), value);
                Ok(Value::State(Rc::new(StateObj {
                    block: state.block.clone(),
                    values,
                    block_object: state.block_object.clone(),
                })))
            }
            ("c", "(Laxj;)Ljava/lang/Comparable;") => {
                let reference = match args.first() {
                    Some(Value::Property(reference)) => reference.clone(),
                    other => return Err(format!("getValue property expected, got {other:?}")),
                };
                let property = self.property(&reference)?.clone();
                let value = state
                    .values
                    .get(&property.name)
                    .cloned()
                    .ok_or_else(|| format!("getValue: no value for {}", property.name))?;
                self.property_string_to_value(&property, &value)
            }
            ("u", "()Laow;") => Ok(state
                .block_object
                .clone()
                .unwrap_or_else(|| Value::Block(state.block.clone()))),
            ("s", "()Ljava/util/Collection;") => {
                let values: Vec<Value> = state
                    .values
                    .keys()
                    .map(|name| Value::Str(name.clone()))
                    .collect();
                Ok(Value::Array(Rc::new(RefCell::new(values))))
            }
            ("toString", "()Ljava/lang/String;") => {
                let parts: Vec<String> = state
                    .values
                    .iter()
                    .map(|(name, value)| format!("{name}={value}"))
                    .collect();
                Ok(Value::Str(format!("{}[{}]", state.block, parts.join(","))))
            }
            other => Err(format!("unmodelled block state method {other:?}")),
        }
    }

    fn call_container(
        &mut self,
        container: &Rc<RefCell<Container>>,
        name: &str,
        descriptor: &str,
    ) -> Result<Value, String> {
        match (name, descriptor) {
            ("b", "()Lawt;") => {
                let base = container
                    .borrow()
                    .base
                    .clone()
                    .ok_or_else(|| "container has no base state".to_string())?;
                Ok(Value::State(Rc::new(base)))
            }
            ("c", "()Laow;") => Ok(Value::Block(container.borrow().block.clone())),
            other => Err(format!("unmodelled block state container method {other:?}")),
        }
    }

    fn value_to_property_string(
        &mut self,
        property: &LegacyProperty,
        value: &Value,
    ) -> Result<String, String> {
        match &property.kind {
            PropertyKind::Bool => match value {
                Value::Bool(flag) => Ok(if *flag { "true".into() } else { "false".into() }),
                Value::Int(number) => Ok(if *number != 0 { "true".into() } else { "false".into() }),
                Value::Object(object) if object.borrow().class == "java/lang/Boolean" => {
                    match object.borrow().fields.get("value").cloned() {
                        Some(Value::Bool(flag)) => Ok(if flag { "true".into() } else { "false".into() }),
                        _ => Err("bad Boolean object".into()),
                    }
                }
                other => Err(format!("expected bool for {}, got {other:?}", property.name)),
            },
            PropertyKind::Integer { .. } => match value {
                Value::Int(number) => Ok(number.to_string()),
                Value::Object(object) => match object.borrow().fields.get("value").cloned() {
                    Some(Value::Int(number)) => Ok(number.to_string()),
                    _ => Err(format!("expected integer for {}, got {value:?}", property.name)),
                },
                other => Err(format!("expected integer for {}, got {other:?}", property.name)),
            },
            PropertyKind::Enum { .. } => self.enum_string(value),
        }
    }

    fn property_string_to_value(
        &mut self,
        property: &LegacyProperty,
        text: &str,
    ) -> Result<Value, String> {
        match &property.kind {
            PropertyKind::Bool => match text {
                "true" => Ok(Value::Bool(true)),
                "false" => Ok(Value::Bool(false)),
                other => Err(format!("bad bool value {other}")),
            },
            PropertyKind::Integer { .. } => {
                let number = text
                    .parse::<i32>()
                    .map_err(|error| format!("bad integer value {text}: {error}"))?;
                Ok(Value::Int(number))
            }
            PropertyKind::Enum { enum_class } => {
                let constants = self.enum_constants(enum_class)?;
                for (_, value) in constants {
                    if self.enum_string(&value)? == text {
                        return Ok(value);
                    }
                }
                Err(format!("unknown enum value {text} for {enum_class}"))
            }
        }
    }

    fn base_state(&mut self, block_class: &str, block_object: Option<Value>, props: &[PropRef]) -> Result<StateObj, String> {
        let mut values = BTreeMap::new();
        for reference in props {
            let property = self.property(reference)?;
            let first = property
                .allowed
                .first()
                .cloned()
                .ok_or_else(|| format!("property {} has no allowed values", property.name))?;
            values.insert(property.name.clone(), first);
        }
        Ok(StateObj {
            block: block_class.to_string(),
            values,
            block_object,
        })
    }

    fn exec_method(
        &mut self,
        class: Rc<ClassFile>,
        method: &Member,
        receiver: Option<Value>,
        args: Vec<Value>,
        depth: usize,
    ) -> Result<Value, String> {
        if depth > CALL_DEPTH_LIMIT {
            return Err(format!("call depth limit in {}.{}", class.name, method.name));
        }
        let Some(code) = method.code.as_ref() else {
            return Err(format!("method has no code: {}.{}", class.name, method.name));
        };
        let ops = decode_ops(&code.bytes)
            .map_err(|error| format!("decode {}.{}{}: {error}", class.name, method.name, method.descriptor))?;
        let mut offset_to_pc = HashMap::new();
        for (pc, op) in ops.iter().enumerate() {
            offset_to_pc.insert(op.offset, pc);
        }
        let mut locals: Vec<Value> = vec![Value::Unknown; code.max_locals as usize];
        let mut slot = 0usize;
        if let Some(value) = receiver {
            if locals.is_empty() {
                locals.push(value);
            } else {
                locals[0] = value;
            }
            slot = 1;
        }
        let end = method
            .descriptor
            .find(')')
            .ok_or_else(|| format!("bad descriptor {}", method.descriptor))?;
        for (parameter, value) in descriptor_types(&method.descriptor[..end])
            .into_iter()
            .zip(args.into_iter())
        {
            if slot >= locals.len() {
                locals.resize(slot + 1, Value::Unknown);
            }
            locals[slot] = value;
            slot += if parameter == "J" || parameter == "D" { 2 } else { 1 };
        }
        let mut stack: Vec<Value> = Vec::new();
        let mut pc = 0usize;
        let mut steps = 0usize;
        while pc < ops.len() {
            steps += 1;
            if steps > STEP_LIMIT {
                return Err(format!("step limit in {}.{}{}", class.name, method.name, method.descriptor));
            }
            let op = &ops[pc];
            pc += 1;
            let pop = |stack: &mut Vec<Value>| -> Value { stack.pop().unwrap_or(Value::Unknown) };
            let jump = |target: Option<usize>, offset_map: &HashMap<usize, usize>| -> Result<usize, String> {
                let offset = target.ok_or_else(|| "branch without target".to_string())?;
                offset_map
                    .get(&offset)
                    .cloned()
                    .ok_or_else(|| format!("branch target {offset} not at instruction boundary"))
            };
            match op.code {
                0x00 => {}
                0x01 => stack.push(Value::Null),
                0x02 => stack.push(Value::Int(-1)),
                0x03..=0x08 => stack.push(Value::Int(op.code as i32 - 0x03)),
                0x09 => stack.push(Value::Long(0)),
                0x0a => stack.push(Value::Long(1)),
                0x0b..=0x0d => stack.push(Value::Float((op.code - 0x0b) as f32)),
                0x0e => stack.push(Value::Double(0.0)),
                0x0f => stack.push(Value::Double(1.0)),
                0x10 | 0x11 => stack.push(Value::Int(op.immediate.unwrap_or(0))),
                0x12..=0x14 => {
                    let index = op.index.unwrap_or(0);
                    let value = match class.constants.get(index) {
                        Some(Constant::Integer(number)) => Value::Int(*number),
                        Some(Constant::Float(number)) => Value::Float(*number),
                        Some(Constant::Long(number)) => Value::Long(*number),
                        Some(Constant::Double(number)) => Value::Double(*number),
                        Some(Constant::String(_)) => Value::Str(string_constant(&class.constants, index).unwrap_or_default()),
                        Some(Constant::Class(_)) => Value::Class(class_name(&class.constants, index)),
                        Some(other) => return Err(format!("ldc constant not modelled: {other:?}")),
                        None => return Err("ldc index out of range".into()),
                    };
                    stack.push(value);
                }
                0x15..=0x19 => {
                    let index = op.index.unwrap_or(0);
                    stack.push(locals.get(index).cloned().unwrap_or(Value::Unknown));
                }
                0x1a..=0x2d => {
                    let base = match op.code {
                        0x1a..=0x1d => 0x1a,
                        0x1e..=0x21 => 0x1e,
                        0x22..=0x25 => 0x22,
                        0x26..=0x29 => 0x26,
                        _ => 0x2a,
                    };
                    let index = (op.code - base) as usize;
                    stack.push(locals.get(index).cloned().unwrap_or(Value::Unknown));
                }
                0x2e..=0x35 => {
                    let index = pop(&mut stack).as_int().unwrap_or(0);
                    let array = pop(&mut stack);
                    if index < 0 {
                        return Err(format!("array load negative index opcode 0x{:02x}", op.code));
                    }
                    let mut value = match array {
                        Value::Array(items) => items.borrow().get(index as usize).cloned().unwrap_or(Value::Null),
                        _ => Value::Unknown,
                    };
                    if op.code == 0x34 {
                        if let Value::Int(raw) = value {
                            value = Value::Int(((raw as u16) as i16) as i32);
                        }
                    } else if op.code == 0x33 {
                        if let Value::Int(raw) = value {
                            value = Value::Int(((raw as u8) as i8) as i32);
                        }
                    }
                    stack.push(value);
                }
                0x36..=0x3a => {
                    let index = op.index.unwrap_or(0);
                    let value = pop(&mut stack);
                    if index < locals.len() {
                        locals[index] = value;
                    }
                }
                0x3b..=0x4e => {
                    let (base, index_base) = match op.code {
                        0x3b..=0x3e => (0x3b, 0),
                        0x3f..=0x42 => (0x3f, 0),
                        0x43..=0x46 => (0x43, 0),
                        0x47..=0x4a => (0x47, 0),
                        _ => (0x4b, 0),
                    };
                    let index = (op.code - base) as usize + index_base;
                    let value = pop(&mut stack);
                    if index < locals.len() {
                        locals[index] = value;
                    }
                }
                0x4f..=0x56 => {
                    let value = pop(&mut stack);
                    let index = pop(&mut stack).as_int().unwrap_or(-1);
                    let array = pop(&mut stack);
                    if index < 0 {
                        return Err(format!("array store negative index opcode 0x{:02x}", op.code));
                    }
                    let stored = if op.code == 0x54 {
                        match value {
                            Value::Int(raw) => Value::Int(((raw as u8) as i8) as i32),
                            other => other,
                        }
                    } else if op.code == 0x55 {
                        match value {
                            Value::Int(raw) => Value::Int((raw as u16) as i32),
                            other => other,
                        }
                    } else {
                        value
                    };
                    if let Value::Array(items) = array {
                        let mut items = items.borrow_mut();
                        if (index as usize) < items.len() {
                            items[index as usize] = stored;
                        }
                    }
                }
                0x57 => {
                    pop(&mut stack);
                }
                0x58 => {
                    pop(&mut stack);
                    pop(&mut stack);
                }
                0x59 => {
                    let value = stack.last().cloned().unwrap_or(Value::Unknown);
                    stack.push(value);
                }
                0x5a => {
                    let a = pop(&mut stack);
                    let b = pop(&mut stack);
                    stack.push(a.clone());
                    stack.push(b);
                    stack.push(a);
                }
                0x5c => {
                    let a = pop(&mut stack);
                    let b = pop(&mut stack);
                    stack.push(b.clone());
                    stack.push(a.clone());
                    stack.push(b);
                    stack.push(a);
                }
                0x60 | 0x61 | 0x62 | 0x63 | 0x64 | 0x65 | 0x66 | 0x67 | 0x68 | 0x69 | 0x6a | 0x6b | 0x6c | 0x6d | 0x6e | 0x6f | 0x70 | 0x71 | 0x72 | 0x73 | 0x78 | 0x79 | 0x7a | 0x7b | 0x7c | 0x7d | 0x7e | 0x7f | 0x80 | 0x81 | 0x82 | 0x83 => {
                    let b = pop(&mut stack);
                    let a = pop(&mut stack);
                    let result = match op.code {
                        0x60 => Value::Int(a.as_int().unwrap_or(0).wrapping_add(b.as_int().unwrap_or(0))),
                        0x64 => Value::Int(a.as_int().unwrap_or(0).wrapping_sub(b.as_int().unwrap_or(0))),
                        0x68 => Value::Int(a.as_int().unwrap_or(0).wrapping_mul(b.as_int().unwrap_or(0))),
                        0x6c => {
                            let divisor = b.as_int().unwrap_or(1);
                            if divisor == 0 {
                                return Err("integer division by zero".into());
                            }
                            Value::Int(a.as_int().unwrap_or(0).wrapping_div(divisor))
                        }
                        0x70 => {
                            let divisor = b.as_int().unwrap_or(1);
                            if divisor == 0 {
                                return Err("integer remainder by zero".into());
                            }
                            Value::Int(a.as_int().unwrap_or(0).wrapping_rem(divisor))
                        }
                        0x78 => Value::Int(a.as_int().unwrap_or(0).wrapping_shl(b.as_int().unwrap_or(0) as u32)),
                        0x7a => Value::Int(a.as_int().unwrap_or(0).wrapping_shr(b.as_int().unwrap_or(0) as u32)),
                        0x7c => Value::Int(((a.as_int().unwrap_or(0) as u32).wrapping_shr(b.as_int().unwrap_or(0) as u32)) as i32),
                        0x7e => Value::Int(a.as_int().unwrap_or(0) & b.as_int().unwrap_or(0)),
                        0x80 => Value::Int(a.as_int().unwrap_or(0) | b.as_int().unwrap_or(0)),
                        0x82 => Value::Int(a.as_int().unwrap_or(0) ^ b.as_int().unwrap_or(0)),
                        0x62 => Value::Float(match a { Value::Float(value) => value, Value::Int(value) => value as f32, _ => 0.0 } + match b { Value::Float(value) => value, Value::Int(value) => value as f32, _ => 0.0 }),
                        0x66 => Value::Float(match a { Value::Float(value) => value, Value::Int(value) => value as f32, _ => 0.0 } - match b { Value::Float(value) => value, Value::Int(value) => value as f32, _ => 0.0 }),
                        0x6a => Value::Float(match a { Value::Float(value) => value, Value::Int(value) => value as f32, _ => 0.0 } * match b { Value::Float(value) => value, Value::Int(value) => value as f32, _ => 0.0 }),
                        0x6e => Value::Float(match a { Value::Float(value) => value, Value::Int(value) => value as f32, _ => 0.0 } / match b { Value::Float(value) => value, Value::Int(value) => value as f32, _ => 1.0 }),
                        0x63 => Value::Double(match a { Value::Double(value) => value, Value::Float(value) => value as f64, Value::Int(value) => value as f64, _ => 0.0 } + match b { Value::Double(value) => value, Value::Float(value) => value as f64, Value::Int(value) => value as f64, _ => 0.0 }),
                        0x67 => Value::Double(match a { Value::Double(value) => value, Value::Float(value) => value as f64, Value::Int(value) => value as f64, _ => 0.0 } - match b { Value::Double(value) => value, Value::Float(value) => value as f64, Value::Int(value) => value as f64, _ => 0.0 }),
                        0x6b => Value::Double(match a { Value::Double(value) => value, Value::Float(value) => value as f64, Value::Int(value) => value as f64, _ => 0.0 } * match b { Value::Double(value) => value, Value::Float(value) => value as f64, Value::Int(value) => value as f64, _ => 0.0 }),
                        0x6f => Value::Double(match a { Value::Double(value) => value, Value::Float(value) => value as f64, Value::Int(value) => value as f64, _ => 0.0 } / match b { Value::Double(value) => value, Value::Float(value) => value as f64, Value::Int(value) => value as f64, _ => 1.0 }),
                        0x61 | 0x65 | 0x69 | 0x6d | 0x71 | 0x79 | 0x7b | 0x7d | 0x7f | 0x81 | 0x83 => Value::Int(0),
                        _ => Value::Unknown,
                    };
                    stack.push(result);
                }
                0x74 => {
                    let value = pop(&mut stack).as_int().unwrap_or(0);
                    stack.push(Value::Int(value.wrapping_neg()));
                }
                0x84 => {
                    let index = op.index.unwrap_or(0);
                    let delta = op.immediate.unwrap_or(0);
                    let value = locals.get(index).and_then(Value::as_int).unwrap_or(0);
                    if index < locals.len() {
                        locals[index] = Value::Int(value.wrapping_add(delta));
                    }
                }
                0x85 => {
                    let value = pop(&mut stack).as_int().unwrap_or(0);
                    stack.push(Value::Long(value as i64));
                }
                0x86 => {
                    let value = pop(&mut stack).as_int().unwrap_or(0);
                    stack.push(Value::Float(value as f32));
                }
                0x87 => {
                    let value = pop(&mut stack).as_int().unwrap_or(0);
                    stack.push(Value::Double(value as f64));
                }
                0x88 => {
                    let value = match pop(&mut stack) {
                        Value::Long(number) => number as i32,
                        other => other.as_int().unwrap_or(0),
                    };
                    stack.push(Value::Int(value));
                }
                0x89 => {
                    let value = match pop(&mut stack) {
                        Value::Long(number) => number as f32,
                        other => other.as_int().unwrap_or(0) as f32,
                    };
                    stack.push(Value::Float(value));
                }
                0x8a => {
                    let value = match pop(&mut stack) {
                        Value::Long(number) => number as f64,
                        other => other.as_int().unwrap_or(0) as f64,
                    };
                    stack.push(Value::Double(value));
                }
                0x8b => {
                    let value = pop(&mut stack);
                    let number = match value {
                        Value::Float(v) => v,
                        Value::Double(v) => v as f32,
                        Value::Long(v) => v as f32,
                        Value::Int(v) => v as f32,
                        _ => 0.0,
                    };
                    stack.push(Value::Int(number as i32));
                }
                0x8c => {
                    let value = pop(&mut stack);
                    let number = match value {
                        Value::Float(v) => v,
                        Value::Double(v) => v as f32,
                        Value::Long(v) => v as f32,
                        Value::Int(v) => v as f32,
                        _ => 0.0,
                    };
                    stack.push(Value::Long(number as i64));
                }
                0x8d => {
                    let value = pop(&mut stack);
                    let number = match value {
                        Value::Float(v) => v as f64,
                        Value::Double(v) => v,
                        Value::Long(v) => v as f64,
                        Value::Int(v) => v as f64,
                        _ => 0.0,
                    };
                    stack.push(Value::Double(number));
                }
                0x8e => {
                    let value = pop(&mut stack);
                    let number = match value {
                        Value::Double(v) => v,
                        Value::Float(v) => v as f64,
                        Value::Long(v) => v as f64,
                        Value::Int(v) => v as f64,
                        _ => 0.0,
                    };
                    stack.push(Value::Int(number as i32));
                }
                0x8f => {
                    let value = pop(&mut stack);
                    let number = match value {
                        Value::Double(v) => v,
                        Value::Float(v) => v as f64,
                        Value::Long(v) => v as f64,
                        Value::Int(v) => v as f64,
                        _ => 0.0,
                    };
                    stack.push(Value::Long(number as i64));
                }
                0x90 => {
                    let value = pop(&mut stack);
                    let number = match value {
                        Value::Double(v) => v,
                        Value::Float(v) => v as f64,
                        Value::Long(v) => v as f64,
                        Value::Int(v) => v as f64,
                        _ => 0.0,
                    };
                    stack.push(Value::Float(number as f32));
                }
                0x91 => {
                    let value = pop(&mut stack).as_int().unwrap_or(0);
                    stack.push(Value::Int(((value as u8) as i8) as i32));
                }
                0x92 => {
                    let value = pop(&mut stack).as_int().unwrap_or(0);
                    stack.push(Value::Int(((value as u16) as i16) as i32));
                }
                0x94..=0x98 => {
                    let right = pop(&mut stack);
                    let left = pop(&mut stack);
                    let order = if op.code == 0x94 {
                        let a = match left { Value::Long(value) => value, Value::Int(value) => value as i64, _ => 0 };
                        let b = match right { Value::Long(value) => value, Value::Int(value) => value as i64, _ => 0 };
                        a.cmp(&b)
                    } else if op.code == 0x95 || op.code == 0x96 {
                        let a = match left { Value::Float(value) => value, Value::Double(value) => value as f32, Value::Int(value) => value as f32, _ => 0.0 };
                        let b = match right { Value::Float(value) => value, Value::Double(value) => value as f32, Value::Int(value) => value as f32, _ => 0.0 };
                        if a.is_nan() || b.is_nan() {
                            if op.code == 0x95 { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater }
                        } else {
                            a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
                        }
                    } else {
                        let a = match left { Value::Double(value) => value, Value::Float(value) => value as f64, Value::Int(value) => value as f64, _ => 0.0 };
                        let b = match right { Value::Double(value) => value, Value::Float(value) => value as f64, Value::Int(value) => value as f64, _ => 0.0 };
                        if a.is_nan() || b.is_nan() {
                            if op.code == 0x97 { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater }
                        } else {
                            a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
                        }
                    };
                    let result = match order {
                        std::cmp::Ordering::Less => -1,
                        std::cmp::Ordering::Equal => 0,
                        std::cmp::Ordering::Greater => 1,
                    };
                    stack.push(Value::Int(result));
                }
                0x99..=0x9e => {
                    let value = pop(&mut stack).as_int().unwrap_or(0);
                    let taken = match op.code {
                        0x99 => value == 0,
                        0x9a => value != 0,
                        0x9b => value < 0,
                        0x9c => value >= 0,
                        0x9d => value > 0,
                        _ => value <= 0,
                    };
                    if taken {
                        pc = jump(op.target, &offset_to_pc)?;
                    }
                }
                0x9f..=0xa4 => {
                    let right = pop(&mut stack).as_int().unwrap_or(0);
                    let left = pop(&mut stack).as_int().unwrap_or(0);
                    let taken = match op.code {
                        0x9f => left == right,
                        0xa0 => left != right,
                        0xa1 => left < right,
                        0xa2 => left >= right,
                        0xa3 => left > right,
                        _ => left <= right,
                    };
                    if taken {
                        pc = jump(op.target, &offset_to_pc)?;
                    }
                }
                0xa5 | 0xa6 => {
                    let right = pop(&mut stack);
                    let left = pop(&mut stack);
                    let same = match (&left, &right) {
                        (Value::Null, Value::Null) => true,
                        (Value::Object(a), Value::Object(b)) => Rc::ptr_eq(a, b),
                        (Value::State(a), Value::State(b)) => Rc::ptr_eq(a, b),
                        (Value::Bool(a), Value::Bool(b)) => a == b,
                        (Value::Int(a), Value::Int(b)) => a == b,
                        (Value::Str(a), Value::Str(b)) => a == b,
                        (Value::Class(a), Value::Class(b)) => a == b,
                        _ => false,
                    };
                    let taken = if op.code == 0xa5 { same } else { !same };
                    if taken {
                        pc = jump(op.target, &offset_to_pc)?;
                    }
                }
                0xa7 => {
                    pc = jump(op.target, &offset_to_pc)?;
                }
                0xaa | 0xab => {
                    let key = pop(&mut stack).as_int().unwrap_or(0);
                    let switch = op.switch.as_ref().ok_or_else(|| "switch table missing".to_string())?;
                    let target = switch
                        .cases
                        .iter()
                        .find(|(value, _)| *value == key)
                        .map(|(_, target)| *target)
                        .unwrap_or(switch.default);
                    pc = jump(Some(target), &offset_to_pc)?;
                }
                0xac..=0xb0 => {
                    return Ok(pop(&mut stack));
                }
                0xb1 => return Ok(Value::Null),
                0xb2 => {
                    let index = op.index.unwrap_or(0);
                    let (owner, name, descriptor) = field_ref(&class.constants, index)
                        .ok_or_else(|| "getstatic bad ref".to_string())?;
                    let value = self.get_static(&owner, &name, &descriptor)?;
                    stack.push(value);
                }
                0xb3 => {
                    let index = op.index.unwrap_or(0);
                    let (owner, name, _descriptor) = field_ref(&class.constants, index)
                        .ok_or_else(|| "putstatic bad ref".to_string())?;
                    let value = pop(&mut stack);
                    self.set_static(&owner, &name, value);
                }
                0xb4 => {
                    let index = op.index.unwrap_or(0);
                    let (owner, name, descriptor) = field_ref(&class.constants, index)
                        .ok_or_else(|| "getfield bad ref".to_string())?;
                    let receiver = pop(&mut stack);
                    let default = match descriptor.chars().next() {
                        Some('I' | 'Z' | 'B' | 'C' | 'S') => Value::Int(0),
                        Some('J') => Value::Long(0),
                        Some('F') => Value::Float(0.0),
                        Some('D') => Value::Double(0.0),
                        _ => Value::Null,
                    };
                    let declaring = self.resolve_field_owner(&owner, &name, &descriptor);
                    let key = format!("{declaring}.{name}");
                    let value = match receiver {
                        Value::Object(object) => {
                            let borrowed = object.borrow();
                            borrowed.fields.get(&key).or_else(|| borrowed.fields.get(&name)).cloned().unwrap_or(default)
                        }
                        _ => Value::Null,
                    };
                    stack.push(value);
                }
                0xb5 => {
                    let index = op.index.unwrap_or(0);
                    let (owner, name, descriptor) = field_ref(&class.constants, index)
                        .ok_or_else(|| "putfield bad ref".to_string())?;
                    let value = pop(&mut stack);
                    let receiver = pop(&mut stack);
                    if let Value::Object(object) = receiver {
                        let declaring = self.resolve_field_owner(&owner, &name, &descriptor);
                        object.borrow_mut().fields.insert(format!("{declaring}.{name}"), value);
                    } else {
                        return Err(format!("putfield .{name} on non-object"));
                    }
                }
                0xb6 | 0xb9 => {
                    let index = op.index.unwrap_or(0);
                    let (owner, name, descriptor) = method_ref(&class.constants, index)
                        .ok_or_else(|| "invokevirtual bad ref".to_string())?;
                    let args = self.pop_args(&descriptor, &mut stack)?;
                    let receiver = pop(&mut stack);
                    let result = self.call_method(&owner, Some(receiver), &name, &descriptor, args, depth + 1)
                        .map_err(|e| format!("{}.{} -> {e}", class.name, method.name))?;
                    if !descriptor.ends_with(")V") {
                        stack.push(result);
                    }
                }
                0xb7 => {
                    let index = op.index.unwrap_or(0);
                    let (owner, name, descriptor) = method_ref(&class.constants, index)
                        .ok_or_else(|| "invokespecial bad ref".to_string())?;
                    let args = self.pop_args(&descriptor, &mut stack)?;
                    let receiver = pop(&mut stack);
                    if name == "<init>" {
                        self.construct(&owner, &descriptor, receiver, args, depth + 1)?;
                    } else {
                        let result = if matches!(&receiver, Value::Object(_)) {
                            if let Some((target_class, method)) = self.find_method(&owner, &name, &descriptor)? {
                                if method.code.is_some() {
                                    self.exec_method(target_class, &method, Some(receiver.clone()), args.clone(), depth + 1)?
                                } else {
                                    self.call_special(&receiver, &owner, &name, &descriptor, args.clone(), depth + 1)?
                                        .unwrap_or(Value::Null)
                                }
                            } else {
                                self.call_method(&owner, Some(receiver.clone()), &name, &descriptor, args.clone(), depth + 1)?
                            }
                        } else {
                            self.call_method(&owner, Some(receiver.clone()), &name, &descriptor, args.clone(), depth + 1)?
                        };
                        if !descriptor.ends_with(")V") {
                            stack.push(result);
                        }
                    }
                }
                0xb8 => {
                    let index = op.index.unwrap_or(0);
                    let (owner, name, descriptor) = method_ref(&class.constants, index)
                        .ok_or_else(|| "invokestatic bad ref".to_string())?;
                    let args = self.pop_args(&descriptor, &mut stack)?;
                    let result = self.call_static(&owner, &name, &descriptor, args, depth + 1)
                        .map_err(|e| format!("{}.{} -> {e}", class.name, method.name))?;
                    if !descriptor.ends_with(")V") {
                        stack.push(result);
                    }
                }
                0xba => {
                    return Err(format!("invokedynamic not modelled in {}.{}", class.name, method.name));
                }
                0xbb => {
                    let index = op.index.unwrap_or(0);
                    let name = class_name(&class.constants, index);
                    let value = if name == "awu" {
                        Value::Container(Rc::new(RefCell::new(Container::default())))
                    } else {
                        Value::Object(Rc::new(RefCell::new(Object {
                            class: name,
                            fields: BTreeMap::new(),
                        })))
                    };
                    stack.push(value);
                }
                0xbc | 0xbd => {
                    let count = pop(&mut stack).as_int().unwrap_or(0).max(0) as usize;
                    stack.push(Value::Array(Rc::new(RefCell::new(vec![Value::Null; count]))));
                }
                0xbe => {
                    let array = pop(&mut stack);
                    let length = match array {
                        Value::Array(items) => items.borrow().len() as i32,
                        _ => 0,
                    };
                    stack.push(Value::Int(length));
                }
                0xbf => {
                    let error = pop(&mut stack);
                    return Err(format!("bytecode threw {error:?} in {}.{}", class.name, method.name));
                }
                0xc0 => {}
                0xc1 => {
                    let value = pop(&mut stack);
                    let index = op.index.unwrap_or(0);
                    let wanted = class_name(&class.constants, index);
                    let matched = match &value {
                        Value::Object(object) => {
                            let actual = object.borrow().class.clone();
                            self.class_is_a(&actual, &wanted)?
                        }
                        Value::Null => false,
                        _ => false,
                    };
                    stack.push(Value::Bool(matched));
                }
                0xc2 | 0xc3 => {
                    pop(&mut stack);
                }
                0xc5 => {
                    let dims = op.immediate.unwrap_or(1).max(1) as usize;
                    let mut counts = Vec::with_capacity(dims);
                    for _ in 0..dims {
                        counts.push(pop(&mut stack).as_int().unwrap_or(0).max(0) as usize);
                    }
                    counts.reverse();
                    fn build_multianew(counts: &[usize]) -> Value {
                        if counts.is_empty() {
                            return Value::Null;
                        }
                        let mut items = Vec::with_capacity(counts[0]);
                        for _ in 0..counts[0] {
                            items.push(build_multianew(&counts[1..]));
                        }
                        Value::Array(Rc::new(RefCell::new(items)))
                    }
                    stack.push(build_multianew(&counts));
                }
                0xc6 => {
                    let value = pop(&mut stack);
                    if matches!(value, Value::Null) {
                        pc = jump(op.target, &offset_to_pc)?;
                    }
                }
                0xc7 => {
                    let value = pop(&mut stack);
                    if !matches!(value, Value::Null) {
                        pc = jump(op.target, &offset_to_pc)?;
                    }
                }
                other => return Err(format!("unmodelled opcode 0x{other:02x} in {}.{}", class.name, method.name)),
            }
        }
        Err(format!("fell off end of {}.{}", class.name, method.name))
    }

    fn construct(
        &mut self,
        owner: &str,
        descriptor: &str,
        receiver: Value,
        args: Vec<Value>,
        depth: usize,
    ) -> Result<(), String> {
        if args.len() > CALL_DEPTH_LIMIT {
            return Err("too many constructor arguments".into());
        }
        if owner == "java/lang/Object" {
            return Ok(());
        }
        if owner == "java/util/Random" {
            if let Value::Object(object) = &receiver {
                let seed = match args.first() {
                    Some(Value::Long(value)) => *value,
                    Some(Value::Int(value)) => *value as i64,
                    _ => 0,
                };
                let internal = ((seed as u64) ^ 0x5DEECE66D) & ((1u64 << 48) - 1);
                object.borrow_mut().fields.insert("random.seed".to_string(), Value::Long(internal as i64));
            }
            return Ok(());
        }
        if owner == "java/lang/Enum" {
            if let Value::Object(object) = &receiver {
                let mut borrowed = object.borrow_mut();
                let fields = &mut borrowed.fields;
                if let Some(Value::Str(name)) = args.first() {
                    fields.insert("name".to_string(), Value::Str(name.clone()));
                    fields.insert("java/lang/Enum.name".to_string(), Value::Str(name.clone()));
                }
                if let Some(value) = args.get(1).and_then(Value::as_int) {
                    fields.insert("ordinal".to_string(), Value::Int(value));
                    fields.insert("java/lang/Enum.ordinal".to_string(), Value::Int(value));
                }
            }
            return Ok(());
        }
        if owner == "awu" {
            let (block, block_object) = match args.first() {
                Some(Value::Object(object)) => (object.borrow().class.clone(), Some(args[0].clone())),
                Some(Value::Block(block)) => (block.clone(), None),
                _ => return Err("BlockStateContainer constructor block missing".into()),
            };
            let items = match args.get(1) {
                Some(Value::Array(items)) => items.clone(),
                _ => return Err("BlockStateContainer constructor properties missing".into()),
            };
            let mut references = Vec::new();
            for item in items.borrow().iter() {
                match item {
                    Value::Property(reference) => references.push(reference.clone()),
                    other => return Err(format!("container property expected, got {other:?}")),
                }
            }
            let base = self.base_state(&block, block_object.clone(), &references)?;
            if let Value::Container(container) = receiver {
                let mut container = container.borrow_mut();
                container.block = block;
                container.block_object = block_object;
                container.props = references;
                container.base = Some(base);
            }
            return Ok(());
        }
        if owner == "aip" {
            if let Value::Object(object) = &receiver {
                let mut borrowed = object.borrow_mut();
                let raw_first = args.first().cloned().unwrap_or(Value::Null);
                let first = if descriptor.starts_with("(Laow;") {
                    let block_name = match &raw_first {
                        Value::Object(target) => self.registered_blocks.iter()
                            .find(|(_, _, candidate)| matches!(candidate, Value::Object(o) if Rc::ptr_eq(o, target)))
                            .map(|(_, name, _)| name.clone()),
                        _ => None,
                    };
                    block_name.and_then(|name| self.captured_items.iter()
                        .find(|(_, item_name, _)| item_name == &name)
                        .map(|(_, _, item)| item.clone()))
                        .unwrap_or(Value::Null)
                } else {
                    raw_first
                };
                let (count, meta) = match descriptor {
                    "(Lain;I)V" | "(Laow;I)V" => (args.get(1).and_then(Value::as_int).unwrap_or(1), 0),
                    "(Lain;II)V" | "(Laow;II)V" => (
                        args.get(1).and_then(Value::as_int).unwrap_or(1),
                        args.get(2).and_then(Value::as_int).unwrap_or(0),
                    ),
                    "(Lain;IIZ)V" | "(Laow;IIZ)V" => (
                        args.get(1).and_then(Value::as_int).unwrap_or(1),
                        args.get(2).and_then(Value::as_int).unwrap_or(0),
                    ),
                    _ => (1, 0),
                };
                borrowed.fields.insert("aip.first".to_string(), first);
                borrowed.fields.insert("aip.count".to_string(), Value::Int(count));
                borrowed.fields.insert("aip.meta".to_string(), Value::Int(meta));
            }
            return Ok(());
        }
        let Some((class, method)) = self.find_method(owner, "<init>", descriptor)? else {
            return Ok(());
        };
        if method.code.is_none() {
            return Ok(());
        }
        self.exec_method(class, &method, Some(receiver), args, depth)?;
        Ok(())
    }

    fn capture_smelting(&mut self, descriptor: &str, args: &[Value]) -> Result<(), String> {
        let input = args.first().cloned().unwrap_or(Value::Null);
        let output = args.get(1).cloned().unwrap_or(Value::Null);
        let experience = match args.get(2) {
            Some(Value::Float(v)) => *v,
            Some(Value::Double(v)) => *v as f32,
            Some(Value::Int(v)) => *v as f32,
            _ => 0.0,
        };
        let input_info = match descriptor {
            "(Laow;Laip;F)V" => {
                let name = match &input {
                    Value::Object(target) => self.registered_blocks.iter()
                        .find(|(_, _, block)| matches!(block, Value::Object(o) if Rc::ptr_eq(o, target)))
                        .map(|(_, name, _)| name.clone()),
                    _ => None,
                }.ok_or_else(|| "FurnaceRecipes.addSmeltingRecipeForBlock: unknown block".to_string())?;
                // addSmeltingRecipeForBlock wraps the block in an ItemStack with
                // metadata 32767 (the wildcard ItemStack uses for block/item overloads).
                (name, 32767)
            }
            "(Lain;Laip;F)V" => {
                let name = match &input {
                    Value::Object(target) => self.captured_items.iter()
                        .find(|(_, _, item)| matches!(item, Value::Object(o) if Rc::ptr_eq(o, target)))
                        .map(|(_, name, _)| name.clone()),
                    _ => None,
                }.ok_or_else(|| "FurnaceRecipes.addSmelting: unknown input item".to_string())?;
                (name, 32767)
            }
            _ => self.stack_item_identity(&input)?.ok_or_else(|| "FurnaceRecipes.addSmelting: unknown input stack".to_string())?,
        };
        let (out_name, out_meta, out_count) = self.stack_item_identity(&output)?
            .map(|(name, meta)| (name, meta, self.stack_count(&output)))
            .ok_or_else(|| "FurnaceRecipes.addSmelting: unknown output stack".to_string())?;
        self.captured_smelting.push((input_info.0, input_info.1, out_name, out_meta, out_count, experience));
        Ok(())
    }

    fn stack_count(&self, stack: &Value) -> i32 {
        match stack {
            Value::Object(object) => object.borrow().fields.get("aip.count").and_then(Value::as_int).unwrap_or(1),
            _ => 1,
        }
    }

    fn stack_item_identity(&self, stack: &Value) -> Result<Option<(String, i32)>, String> {
        let Value::Object(object) = stack else { return Ok(None); };
        let borrowed = object.borrow();
        if borrowed.class != "aip" {
            return Ok(None);
        }
        let first = borrowed.fields.get("aip.first").cloned().unwrap_or(Value::Null);
        let meta = borrowed.fields.get("aip.meta").and_then(Value::as_int).unwrap_or(0);
        let name = match &first {
            Value::Object(target) => self.captured_items.iter()
                .find(|(_, _, item)| matches!(item, Value::Object(o) if Rc::ptr_eq(o, target)))
                .map(|(_, name, _)| name.clone())
                .or_else(|| self.registered_blocks.iter()
                    .find(|(_, _, block)| matches!(block, Value::Object(o) if Rc::ptr_eq(o, target)))
                    .map(|(_, name, _)| name.clone())),
            _ => None,
        };
        Ok(name.map(|name| (name, meta)))
    }

    fn call_static(
        &mut self,
        owner: &str,
        name: &str,
        descriptor: &str,
        args: Vec<Value>,
        depth: usize,
    ) -> Result<Value, String> {
        if owner == "java/util/UUID" && name == "randomUUID" && descriptor == "()Ljava/util/UUID;" {
            return Ok(Value::Object(Rc::new(RefCell::new(Object {
                class: "java/util/UUID".into(),
                fields: BTreeMap::from([("value".to_string(), Value::Str("00000000-0000-0000-0000-000000000000".into()))]),
            }))));
        }
        if owner == "java/util/Collections" {
            match (name, descriptor) {
                ("emptyList", "()Ljava/util/List;") => return Ok(Value::Array(Rc::new(RefCell::new(Vec::new())))),
                ("emptySet", "()Ljava/util/Set;") => return Ok(Value::Array(Rc::new(RefCell::new(Vec::new())))),
                ("emptyMap", "()Ljava/util/Map;") => return Ok(Value::Map(Rc::new(RefCell::new(BTreeMap::new())))),
                ("unmodifiableList", "(Ljava/util/List;)Ljava/util/List;")
                | ("unmodifiableSet", "(Ljava/util/Set;)Ljava/util/Set;")
                | ("unmodifiableMap", "(Ljava/util/Map;)Ljava/util/Map;") => return Ok(args.first().cloned().unwrap_or(Value::Null)),
                _ => {}
            }
        }
        if owner == "java/util/Objects" && name == "requireNonNull"
            && matches!(descriptor, "(Ljava/lang/Object;)Ljava/lang/Object;" | "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/Object;")
        {
            return Ok(args.first().cloned().unwrap_or(Value::Null));
        }
        if owner == "aki" && name == "a" && descriptor == "(Laip;Lakg;)Laip;" {
            let stack = args.first().cloned().unwrap_or(Value::Null);
            let potion = args.get(1).cloned().unwrap_or(Value::Null);
            if let Value::Object(object) = &stack {
                let name = match &potion {
                    Value::Object(p) => p.borrow().fields.get("__registry_key").and_then(|value| match value { Value::Str(text) => Some(text.as_str()), _ => None }).map(str::to_string),
                    _ => None,
                };
                object.borrow_mut().fields.insert("aip.potion".to_string(), Value::Str(name.unwrap_or_else(|| "minecraft:empty".into())));
            }
            return Ok(stack);
        }
        if owner == "ahy" && name == "a" && descriptor == "(Laln;)Laip;" {
            let data = args.first().cloned().unwrap_or(Value::Null);
            let (enchantment, level) = match &data {
                Value::Object(object) => {
                    let borrowed = object.borrow();
                    let ench = borrowed.fields.get("aln.b").or_else(|| borrowed.fields.get("b")).cloned().unwrap_or(Value::Null);
                    let lvl = borrowed.fields.get("aln.c").or_else(|| borrowed.fields.get("c")).and_then(Value::as_int).unwrap_or(1);
                    (ench, lvl)
                }
                _ => (Value::Null, 1),
            };
            let (enchantment_name, enchantment_id) = match &enchantment {
                Value::Object(e) => {
                    let borrowed = e.borrow();
                    (borrowed.fields.get("__registry_key").and_then(|value| match value { Value::Str(text) => Some(text.clone()), _ => None }).unwrap_or_default(),
                     borrowed.fields.get("__registry_id").and_then(Value::as_int).unwrap_or(0))
                }
                _ => (String::new(), 0),
            };
            let item = self.captured_items.iter().find(|(_, name, _)| name == "enchanted_book").map(|(_, _, item)| item.clone()).unwrap_or(Value::Null);
            let stack = Value::Object(Rc::new(RefCell::new(Object {
                class: "aip".to_string(),
                fields: BTreeMap::from([
                    ("aip.first".to_string(), item),
                    ("aip.count".to_string(), Value::Int(1)),
                    ("aip.meta".to_string(), Value::Int(0)),
                    ("aip.enchantment".to_string(), Value::Str(enchantment_name)),
                    ("aip.enchantment_id".to_string(), Value::Int(enchantment_id)),
                    ("aip.level".to_string(), Value::Int(level)),
                ]),
            })));
            return Ok(stack);
        }
        if owner == "akp"
            && name == "a"
            && matches!(descriptor, "(Laow;Laip;F)V" | "(Lain;Laip;F)V" | "(Laip;Laip;F)V")
        {
            self.capture_smelting(descriptor, &args)?;
            return Ok(Value::Null);
        }
        if owner == "aow" && name == "a" && descriptor == "(Laow;)I" {
            if let Some(Value::Object(target)) = args.first() {
                if let Some((id, _, _)) = self.registered_blocks.iter().find(|(_, _, block)| {
                    matches!(block, Value::Object(object) if Rc::ptr_eq(object, target))
                }) {
                    return Ok(Value::Int(i32::from(*id)));
                }
            }
            return Err("Block.getIdFromBlock: unknown block object".into());
        }
        if owner == "vi" && name == "a" && descriptor == "(ILjava/lang/String;Ljava/lang/Class;Ljava/lang/String;)V" {
            let id = args.first().and_then(Value::as_int).unwrap_or(-1);
            let entity_name = args.get(1).cloned().and_then(|value| value.as_string()).unwrap_or_default();
            let class_name = match args.get(2) {
                Some(Value::Class(name)) => name.clone(),
                Some(Value::Object(object)) => {
                    let borrowed = object.borrow();
                    match borrowed.fields.get("name") { Some(Value::Str(text)) => text.clone(), _ => String::new() }
                }
                _ => String::new(),
            };
            let mcp_name = args.get(3).cloned().and_then(|value| value.as_string()).unwrap_or_default();
            if id < 0 || entity_name.is_empty() || class_name.is_empty() {
                return Err(format!("EntityList.addSpawnInfo invalid arguments: id={id}, name={entity_name:?}, class={class_name:?}"));
            }
            self.captured_entities.push((id, entity_name, class_name, mcp_name));
            return Ok(Value::Null);
        }
        if owner == "vi" && name == "a" && descriptor == "(Ljava/lang/String;II)Lvi$a;" {
            let entity_name = args.first().cloned().and_then(|value| value.as_string()).unwrap_or_default();
            let primary = args.get(1).and_then(Value::as_int).unwrap_or(-1);
            let secondary = args.get(2).and_then(Value::as_int).unwrap_or(-1);
            self.captured_spawn_eggs.push((entity_name.clone(), primary, secondary));
            let resource_id = if entity_name.contains(':') { entity_name.to_lowercase() } else { format!("minecraft:{}", entity_name.to_lowercase()) };
            let key = Value::Object(Rc::new(RefCell::new(Object {
                class: "nf".to_string(),
                fields: BTreeMap::from([
                    ("nf.a".to_string(), Value::Str("minecraft".into())),
                    ("nf.b".to_string(), Value::Str(resource_id.split_once(':').map(|(_, p)| p).unwrap_or(&resource_id).to_string())),
                    ("field".to_string(), Value::Str(resource_id.clone())),
                ]),
            })));
            let egg = Value::Object(Rc::new(RefCell::new(Object {
                class: "vi$a".to_string(),
                fields: BTreeMap::from([
                    ("vi$a.a".to_string(), key.clone()),
                    ("vi$a.b".to_string(), Value::Int(primary)),
                    ("vi$a.c".to_string(), Value::Int(secondary)),
                ]),
            })));
            let map = match self.statics.get(&("vi".to_string(), "c".to_string())) {
                Some(Value::Map(map)) => map.clone(),
                _ => {
                    let map = Rc::new(RefCell::new(BTreeMap::new()));
                    self.statics.insert(("vi".to_string(), "c".to_string()), Value::Map(map.clone()));
                    map
                }
            };
            let seq = self.captured_spawn_eggs.len();
            map.borrow_mut().insert(format!("{seq:08}:{}", map_lookup_key(Some(&key))), egg);
            return Ok(Value::Null);
        }
        if owner == "ajv" && name == "a" && descriptor == "(Laip;Lnf;)V" {
            let stack = args.first().cloned().unwrap_or(Value::Null);
            let location = args.get(1).cloned().unwrap_or(Value::Null);
            let name = match &location {
                Value::Object(nf) => nf.borrow().fields.get("field").and_then(|value| match value { Value::Str(text) => Some(text.as_str()), _ => None }).map(str::to_string).or_else(|| {
                    let b = nf.borrow();
                    let d = match b.fields.get("nf.a").or_else(|| b.fields.get("a")) { Some(Value::Str(s)) => s.clone(), _ => "minecraft".into() };
                    let p = match b.fields.get("nf.b").or_else(|| b.fields.get("b")) { Some(Value::Str(s)) => s.clone(), _ => String::new() };
                    Some(format!("{d}:{p}"))
                }),
                _ => None,
            };
            if let Value::Object(object) = &stack {
                object.borrow_mut().fields.insert("aip.entity".to_string(), Value::Str(name.unwrap_or_default()));
            }
            return Ok(Value::Null);
        }
        if owner == "air" && name == "a" && descriptor == "(Ljava/lang/String;)Lain;" {
            let wanted = match args.first() {
                Some(Value::Str(text)) => text.clone(),
                _ => return Err("Items.getByName: name expected".into()),
            };
            let found = self
                .captured_items
                .iter()
                .find(|(_, item_name, _)| item_name == &wanted)
                .map(|(_, _, item)| item.clone())
                .unwrap_or(Value::Null);
            return Ok(found);
        }
        if owner == "aox" && name == "a" && descriptor == "(Ljava/lang/String;)Laow;" {
            let wanted = match args.first() {
                Some(Value::Str(text)) => text.clone(),
                _ => return Err("Blocks.getBlockFromName: name expected".into()),
            };
            let found = self
                .registered_blocks
                .iter()
                .find(|(_, block_name, _)| block_name == &wanted)
                .map(|(_, _, block)| block.clone())
                .ok_or_else(|| format!("Blocks.getBlockFromName: unknown block {wanted}"))?;
            return Ok(found);
        }
        if owner == "ni" && name == "a" && descriptor == "()Z" {
            return Ok(Value::Bool(true));
        }
        if owner == "qf" && name == "a" && descriptor == "(Ljava/lang/String;)Lqe;" {
            let key = match args.first() { Some(Value::Str(v)) => v.clone(), _ => String::new() };
            return Ok(Value::Object(Rc::new(RefCell::new(Object {
                class: "qe".into(),
                fields: BTreeMap::from([("field".to_string(), Value::Str(key))]),
            }))));
        }
        if owner == "java/util/UUID" && name == "fromString" && descriptor == "(Ljava/lang/String;)Ljava/util/UUID;" {
            let text = match args.first() { Some(Value::Str(v)) => v.clone(), _ => String::new() };
            return Ok(Value::Object(Rc::new(RefCell::new(Object {
                class: "java/util/UUID".into(),
                fields: BTreeMap::from([("value".to_string(), Value::Str(text))]),
            }))));
        }
        if owner == "com/google/common/collect/HashBiMap" && name == "create" && descriptor == "()Lcom/google/common/collect/HashBiMap;" {
            return Ok(Value::Map(Rc::new(RefCell::new(BTreeMap::new()))));
        }
        if matches!(owner, "com/google/common/collect/ImmutableList" | "com/google/common/collect/ImmutableSet")
            && (name == "copyOf" || name == "of")
        {
            let mut items = Vec::new();
            for arg in args {
                match arg {
                    Value::Array(array) => items.extend(array.borrow().iter().cloned()),
                    other => items.push(other),
                }
            }
            return Ok(Value::Array(Rc::new(RefCell::new(items))));
        }
        if owner == "ain" && name == "a" && descriptor == "(Laow;)Lain;" {
            let block = args.first().cloned().unwrap_or(Value::Null);
            let block_name = match &block {
                Value::Object(target) => self.registered_blocks.iter()
                    .find(|(_, _, candidate)| matches!(candidate, Value::Object(o) if Rc::ptr_eq(o, target)))
                    .map(|(_, name, _)| name.clone()),
                _ => None,
            };
            let found = block_name.and_then(|name| self.captured_items.iter()
                .find(|(_, item_name, _)| item_name == &name)
                .map(|(_, _, item)| item.clone()))
                .unwrap_or(Value::Null);
            return Ok(found);
        }
        if owner == "ain" && name == "a" && descriptor == "(Laow;Lain;)V" {
            let block = args.first().cloned().unwrap_or(Value::Null);
            let item = args.get(1).cloned().unwrap_or(Value::Null);
            let (id, block_name) = match &block {
                Value::Object(target) => self
                    .registered_blocks
                    .iter()
                    .find(|(_, _, candidate)| matches!(candidate, Value::Object(o) if Rc::ptr_eq(o, target)))
                    .map(|(id, name, _)| (*id, name.clone()))
                    .ok_or("Item.registerBlockItem: unknown block")?,
                _ => return Err("Item.registerBlockItem: block expected".into()),
            };
            self.captured_items.push((id, block_name, item));
            return Ok(Value::Null);
        }
        if owner == "ain" && name == "a" && (descriptor == "(ILjava/lang/String;Lain;)V" || descriptor == "(ILnf;Lain;)V") {
            let id = args.first().and_then(Value::as_int).unwrap_or(-1);
            if !(0..=65535).contains(&id) {
                return Err(format!("Item.registerItem id out of range: {id}"));
            }
            let name = match args.get(1) {
                Some(Value::Str(text)) => text.clone(),
                Some(Value::Object(object)) if object.borrow().class == "nf" => match object.borrow().fields.get("field").cloned() {
                    Some(Value::Str(text)) => text.clone(),
                    _ => return Err("Item.registerItem: nf without name".into()),
                },
                other => return Err(format!("Item.registerItem: unexpected name {other:?}")),
            };
            let item = args.get(2).cloned().unwrap_or(Value::Null);
            self.captured_items.push((id as u16, name, item));
            return Ok(Value::Null);
        }
        if owner == "aow"
            && name == "a"
            && (descriptor == "(ILjava/lang/String;Laow;)V" || descriptor == "(ILnf;Laow;)V")
        {
            let id = args.first().and_then(Value::as_int).unwrap_or(-1);
            if !(0..=255).contains(&id) {
                return Err(format!("registerBlock id out of range: {id}"));
            }
            let block_name = match args.get(1) {
                Some(Value::Str(text)) => text.clone(),
                Some(Value::Object(object)) if object.borrow().class == "nf" => "air".to_string(),
                other => return Err(format!("registerBlock name unexpected: {other:?}")),
            };
            let block = args
                .get(2)
                .cloned()
                .ok_or_else(|| "registerBlock block missing".to_string())?;
            self.registered_blocks.push((id as u16, block_name, block));
            return Ok(Value::Null);
        }
        if matches!(owner, "com/google/common/collect/HashMultimap" | "com/google/common/collect/ArrayListMultimap" | "com/google/common/collect/LinkedHashMultimap" | "com/google/common/collect/TreeMultimap") && name == "create" {
            return Ok(Value::Map(Rc::new(RefCell::new(BTreeMap::new()))));
        }
        if owner == "com/google/common/collect/Sets"
            && matches!(name, "newHashSet" | "newLinkedHashSet" | "newTreeSet" | "newIdentityHashSet" | "newConcurrentHashSet")
            && (descriptor.starts_with("()Ljava/util/") || descriptor.starts_with("([Ljava/lang/Object;)Ljava/util/") || descriptor.starts_with("(Ljava/lang/Iterable;)Ljava/util/"))
        {
            let values = match args.first() {
                Some(Value::Array(items)) => items.borrow().clone(),
                _ => Vec::new(),
            };
            return Ok(Value::Array(Rc::new(RefCell::new(values))));
        }
        if owner == "com/google/common/collect/Sets"
            && name == "newHashSet"
            && descriptor.contains("Ljava/lang/Iterable;")
        {
            return Ok(Value::Array(Rc::new(RefCell::new(Vec::new()))));
        }
        if matches!(owner, "axf" | "axi" | "axh" | "axg") && name == "a" {
            return self.create_dynamic_property(owner, descriptor, &args);
        }
        if owner == "org/apache/commons/io/IOUtils" {
            match name {
                "readLines" => return Ok(Value::Array(Rc::new(RefCell::new(Vec::new())))),
                "closeQuietly" | "copy" | "toString" => return Ok(Value::Null),
                _ => {}
            }
        }
        if owner == "org/apache/commons/lang3/ObjectUtils"
            && matches!(name, "equal" | "equals" | "notEqual") && descriptor == "(Ljava/lang/Object;Ljava/lang/Object;)Z"
        {
            let left = map_lookup_key(args.first());
            let right = map_lookup_key(args.get(1));
            let equal = left == right;
            return Ok(Value::Bool(if name == "notEqual" { !equal } else { equal }));
        }
        if owner == "org/apache/commons/lang3/Validate"
            && matches!(name, "notNull" | "notEmpty" | "notBlank")
        {
            return Ok(args.first().cloned().unwrap_or(Value::Null));
        }
        if owner == "org/apache/commons/lang3/StringUtils"
            && name == "isEmpty"
            && descriptor == "(Ljava/lang/CharSequence;)Z"
        {
            let empty = match args.first() {
                Some(Value::Str(text)) => text.is_empty(),
                Some(Value::Null) | None => true,
                _ => false,
            };
            return Ok(Value::Bool(empty));
        }
        if matches!(owner, "java/lang/Byte" | "java/lang/Short" | "java/lang/Long") && name == "valueOf" {
            let expected = match owner {
                "java/lang/Byte" => "(B)Ljava/lang/Byte;",
                "java/lang/Short" => "(S)Ljava/lang/Short;",
                _ => "(J)Ljava/lang/Long;",
            };
            if descriptor == expected {
                let number = match args.first() {
                    Some(Value::Long(value)) => *value,
                    Some(Value::Int(value)) => *value as i64,
                    _ => 0,
                };
                let value = if owner == "java/lang/Byte" { Value::Int(number as i8 as i32) } else if owner == "java/lang/Short" { Value::Int(number as i16 as i32) } else { Value::Long(number) };
                return Ok(Value::Object(Rc::new(RefCell::new(Object {
                    class: owner.to_string(),
                    fields: BTreeMap::from([("value".to_string(), value)]),
                }))));
            }
        }
        if owner == "java/lang/Boolean" && name == "valueOf" && descriptor == "(Z)Ljava/lang/Boolean;" {
            let flag = args.first().and_then(Value::as_bool).unwrap_or(false);
            let object = Value::Object(Rc::new(RefCell::new(Object {
                class: "java/lang/Boolean".into(),
                fields: BTreeMap::from([("value".to_string(), Value::Bool(flag))]),
            })));
            return Ok(object);
        }
        if owner == "java/lang/Integer" && name == "valueOf" && descriptor == "(I)Ljava/lang/Integer;" {
            let number = args.first().and_then(Value::as_int).unwrap_or(0);
            let object = Value::Object(Rc::new(RefCell::new(Object {
                class: "java/lang/Integer".into(),
                fields: BTreeMap::from([("value".to_string(), Value::Int(number))]),
            })));
            return Ok(object);
        }
        if owner == "java/util/regex/Pattern" && name == "compile" {
            return Ok(Value::Object(Rc::new(RefCell::new(Object {
                class: "java/util/regex/Pattern".to_string(),
                fields: BTreeMap::new(),
            }))));
        }
        if owner == "com/google/common/base/Splitter" {
            if name == "on" {
                return Ok(Value::Object(Rc::new(RefCell::new(Object { class: "com/google/common/base/Splitter".into(), fields: BTreeMap::new() }))));
            }
        }
        if owner == "com/google/common/collect/Iterables" && name == "toArray" {
            let items = match args.first() { Some(Value::Array(items)) => items.borrow().clone(), _ => Vec::new() };
            return Ok(Value::Array(Rc::new(RefCell::new(items))));
        }
        if owner == "com/google/common/base/Predicates" && matches!(name, "and" | "or" | "not" | "alwaysTrue" | "alwaysFalse" | "isNull" | "notNull" | "equalTo" | "in") {
            return Ok(Value::Object(Rc::new(RefCell::new(Object {
                class: "com/google/common/base/Predicate".into(),
                fields: BTreeMap::new(),
            }))));
        }
        if owner == "com/google/common/base/Optional" {
            match name {
                "absent" | "of" | "ofNullable" | "fromNullable" => {
                    let present = name != "absent" && !args.first().map(|v| matches!(v, Value::Null)).unwrap_or(true);
                    let value = if present { args.first().cloned().unwrap_or(Value::Null) } else { Value::Null };
                    return Ok(Value::Object(Rc::new(RefCell::new(Object {
                        class: "com/google/common/base/Optional".into(),
                        fields: BTreeMap::from([("present".to_string(), Value::Bool(present)), ("value".to_string(), value)]),
                    }))));
                }
                _ => {}
            }
        }
        if owner == "com/google/common/collect/Maps"
            && (name == "newHashMap" || name == "newLinkedHashMap" || name == "newTreeMap" || name == "newIdentityHashMap" || name == "newEnumMap")
        {
            return Ok(Value::Map(Rc::new(RefCell::new(BTreeMap::new()))));
        }
        if owner == "com/google/common/collect/Lists"
            && ((name == "newArrayListWithExpectedSize" && descriptor == "(I)Ljava/util/ArrayList;")
                || (name == "newArrayList" && descriptor == "()Ljava/util/ArrayList;"))
        {
            return Ok(Value::Array(Rc::new(RefCell::new(Vec::new()))));
        }
        if owner == "com/google/common/collect/Lists"
            && name == "newArrayList"
            && descriptor == "([Ljava/lang/Object;)Ljava/util/ArrayList;"
        {
            let values = match args.first() {
                Some(Value::Array(items)) => items.borrow().clone(),
                _ => Vec::new(),
            };
            return Ok(Value::Array(Rc::new(RefCell::new(values))));
        }
        if owner == "com/google/common/collect/Collections2"
            && name == "filter"
            && descriptor
                == "(Ljava/util/Collection;Lcom/google/common/base/Predicate;)Ljava/util/Collection;"
        {
            let source = match args.first() {
                Some(Value::Array(items)) => items.borrow().clone(),
                other => return Err(format!("Collections2.filter: collection expected, got {other:?}")),
            };
            let predicate = args.get(1).cloned().unwrap_or(Value::Null);
            let predicate_class = match &predicate {
                Value::Object(object) => object.borrow().class.clone(),
                other => return Err(format!("Collections2.filter: predicate expected, got {other:?}")),
            };
            let mut kept = Vec::new();
            for value in source {
                if self.predicate_accepts(predicate.clone(), &predicate_class, &value)? {
                    kept.push(value);
                }
            }
            return Ok(Value::Array(Rc::new(RefCell::new(kept))));
        }
        if owner == "java/lang/Double" && name == "longBitsToDouble" && descriptor == "(J)D" {
            let bits = match args.first() {
                Some(Value::Long(v)) => *v as u64,
                Some(Value::Int(v)) => *v as u64,
                _ => 0,
            };
            return Ok(Value::Double(f64::from_bits(bits)));
        }
        if owner.starts_with("org/apache/commons/lang3/Validate.") || owner.starts_with("org/apache/commons/lang3/Validate") && owner == "org/apache/commons/lang3/Validate" {
            return Ok(Value::Null);
        }
        if owner == "com/google/common/base/Preconditions" {
            return Ok(args.first().cloned().unwrap_or(Value::Null));
        }
        if owner == "java/lang/System" && matches!(name, "setOut" | "setErr" | "setIn") {
            return Ok(Value::Null);
        }
        if owner == "java/lang/System" && matches!(name, "currentTimeMillis" | "nanoTime") {
            return Ok(Value::Long(0));
        }
        if owner == "java/lang/System" && name == "identityHashCode" {
            return Ok(Value::Int(1));
        }
        if owner == "com/google/common/base/Predicates" && name == "notNull" && descriptor == "()Lcom/google/common/base/Predicate;" {
            return Ok(Value::Object(Rc::new(RefCell::new(Object {
                class: "fake/Predicate".to_string(),
                fields: BTreeMap::from([("predicate".to_string(), Value::Str("notNull".to_string()))]),
            }))));
        }
        if owner == "com/google/common/collect/Iterators" && name == "filter" && descriptor.starts_with("(Ljava/util/Iterator;Lcom/google/common/base/Predicate;)") {
            if let Some(Value::Object(iterator)) = args.first() {
                let borrowed = iterator.borrow();
                if borrowed.class == "fake/Iterator" {
                    let index = borrowed.fields.get("index").and_then(Value::as_int).unwrap_or(0).max(0) as usize;
                    let mut items = match borrowed.fields.get("items") {
                        Some(Value::Array(array)) => array.borrow().clone(),
                        _ => Vec::new(),
                    };
                    if index <= items.len() { items = items[index..].to_vec(); }
                    items.retain(|item| !matches!(item, Value::Null));
                    return Ok(Value::Object(Rc::new(RefCell::new(Object {
                        class: "fake/Iterator".to_string(),
                        fields: BTreeMap::from([
                            ("items".to_string(), Value::Array(Rc::new(RefCell::new(items)))),
                            ("index".to_string(), Value::Int(0)),
                        ]),
                    }))));
                }
            }
            return Ok(args.first().cloned().unwrap_or(Value::Null));
        }
        if owner == "com/google/common/collect/Iterators" && name == "forArray" && descriptor == "([Ljava/lang/Object;)Lcom/google/common/collect/UnmodifiableIterator;" {
            let items = match args.first() {
                Some(Value::Array(array)) => array.borrow().clone(),
                Some(other) => vec![other.clone()],
                None => Vec::new(),
            };
            return Ok(Value::Object(Rc::new(RefCell::new(Object {
                class: "fake/Iterator".to_string(),
                fields: BTreeMap::from([
                    ("items".to_string(), Value::Array(Rc::new(RefCell::new(items)))),
                    ("index".to_string(), Value::Int(0)),
                ]),
            }))));
        }
        if owner == "java/util/Arrays" && matches!(name, "copyOf" | "copyOfRange") {
            let source = match args.first() { Some(Value::Array(items)) => items.borrow().clone(), _ => Vec::new() };
            if name == "copyOf" {
                let length = args.get(1).and_then(Value::as_int).unwrap_or(source.len() as i32).max(0) as usize;
                let mut out = vec![Value::Null; length];
                for (index, item) in source.into_iter().take(length).enumerate() { out[index] = item; }
                return Ok(Value::Array(Rc::new(RefCell::new(out))));
            } else {
                let start = args.get(1).and_then(Value::as_int).unwrap_or(0).max(0) as usize;
                let end = args.get(2).and_then(Value::as_int).unwrap_or(source.len() as i32).max(0) as usize;
                let slice: Vec<Value> = source.into_iter().skip(start).take(end.saturating_sub(start)).collect();
                return Ok(Value::Array(Rc::new(RefCell::new(slice))));
            }
        }
        if owner == "java/util/Arrays" && name == "fill" && descriptor.starts_with('(') {
            if let Some(Value::Array(items)) = args.first() {
                let value = args.get(1).cloned().unwrap_or(Value::Null);
                for slot in items.borrow_mut().iter_mut() { *slot = value.clone(); }
            }
            return Ok(Value::Null);
        }
        if owner == "java/util/Arrays" && name == "asList" && descriptor == "([Ljava/lang/Object;)Ljava/util/List;" {
            let items = match args.first() {
                Some(Value::Array(array)) => array.borrow().clone(),
                Some(other) => vec![other.clone()],
                None => Vec::new(),
            };
            return Ok(Value::Array(Rc::new(RefCell::new(items))));
        }
        if owner == "org/apache/logging/log4j/LogManager" && name == "getLogger" {
            return Ok(self.placeholder("org/apache/logging/log4j/Logger", "logger"));
        }
        if matches!(owner, "java/lang/Float" | "java/lang/Double") && matches!(name, "isInfinite" | "isNaN") {
            let value = match args.first() {
                Some(Value::Float(v)) => *v as f64,
                Some(Value::Double(v)) => *v,
                Some(Value::Int(v)) => *v as f64,
                _ => 0.0,
            };
            return Ok(Value::Bool(if name == "isInfinite" { value.is_infinite() } else { value.is_nan() }));
        }
        if owner == "java/lang/Float" && name == "valueOf" && descriptor == "(F)Ljava/lang/Float;" {
            let value = match args.first() {
                Some(Value::Float(v)) => *v,
                Some(Value::Double(v)) => *v as f32,
                Some(Value::Int(v)) => *v as f32,
                _ => 0.0,
            };
            return Ok(Value::Float(value));
        }
        if owner == "java/lang/Double" && name == "valueOf" && descriptor == "(D)Ljava/lang/Double;" {
            let value = match args.first() {
                Some(Value::Float(v)) => *v as f64,
                Some(Value::Double(v)) => *v,
                Some(Value::Int(v)) => *v as f64,
                _ => 0.0,
            };
            return Ok(Value::Double(value));
        }
        if owner == "java/lang/Float" && name == "intBitsToFloat" && descriptor == "(I)F" {
            let bits = args.first().and_then(Value::as_int).unwrap_or(0) as u32;
            return Ok(Value::Float(f32::from_bits(bits)));
        }
        if owner == "java/lang/Math" {
            let numbers: Vec<f64> = args
                .iter()
                .map(|value| match value {
                    Value::Double(number) => *number,
                    Value::Float(number) => *number as f64,
                    Value::Long(number) => *number as f64,
                    Value::Int(number) => *number as f64,
                    _ => 0.0,
                })
                .collect();
            match (name, descriptor) {
                ("min", "(DD)D") => {
                    return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).min(numbers.get(1).copied().unwrap_or(0.0))));
                }
                ("max", "(DD)D") => {
                    return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).max(numbers.get(1).copied().unwrap_or(0.0))));
                }
                ("min", "(FF)F") => {
                    return Ok(Value::Float((numbers.first().copied().unwrap_or(0.0) as f32).min(numbers.get(1).copied().unwrap_or(0.0) as f32)));
                }
                ("max", "(FF)F") => {
                    return Ok(Value::Float((numbers.first().copied().unwrap_or(0.0) as f32).max(numbers.get(1).copied().unwrap_or(0.0) as f32)));
                }
                ("min", "(II)I") | ("max", "(II)I") | ("min", "(JJ)J") | ("max", "(JJ)J") => {
                    let left = args.first().and_then(Value::as_int).unwrap_or(0);
                    let right = args.get(1).and_then(Value::as_int).unwrap_or(0);
                    let result = if name == "min" { left.min(right) } else { left.max(right) };
                    if descriptor.ends_with(")J") {
                        return Ok(Value::Long(result as i64));
                    }
                    return Ok(Value::Int(result));
                }
                ("abs", "(D)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).abs())),
                ("floor", "(D)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).floor())),
                ("ceil", "(D)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).ceil())),
                ("sqrt", "(D)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).sqrt())),
                ("sin", "(D)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).sin())),
                ("cos", "(D)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).cos())),
                ("tan", "(D)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).tan())),
                ("asin", "(D)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).asin())),
                ("acos", "(D)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).acos())),
                ("atan", "(D)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).atan())),
                ("atan2", "(DD)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).atan2(numbers.get(1).copied().unwrap_or(0.0)))),
                ("pow", "(DD)D") => return Ok(Value::Double(numbers.first().copied().unwrap_or(0.0).powf(numbers.get(1).copied().unwrap_or(0.0)))),
                ("round", "(D)J") => return Ok(Value::Long(numbers.first().copied().unwrap_or(0.0).round() as i64)),
                ("round", "(F)I") => return Ok(Value::Int((numbers.first().copied().unwrap_or(0.0) as f32).round() as i32)),
                ("abs", "(I)I") => return Ok(Value::Int(args.first().and_then(Value::as_int).unwrap_or(0).abs())),
                ("random", "()D") => return Ok(Value::Double(0.5)),
                _ => {}
            }
        }
        if owner == "java/lang/String" && name == "valueOf" {
            let text = match args.first() {
                Some(Value::Str(text)) => text.clone(),
                Some(Value::Int(number)) => number.to_string(),
                Some(Value::Bool(flag)) => if *flag { "true".into() } else { "false".into() },
                _ => String::new(),
            };
            return Ok(Value::Str(text));
        }
        self.ensure_initialized(owner)
            .map_err(|error| format!("calling {owner}.{name}{descriptor}: {error}"))?;
        let Some((class, method)) = self.find_method(owner, name, descriptor)? else {
            return Err(format!("static method not found: {owner}.{name}{descriptor}"));
        };
        if method.code.is_none() {
            return Err(format!("native static method not modelled: {owner}.{name}{descriptor}"));
        }
        self.exec_method(class, &method, None, args, depth + 1)
    }
}

impl Vm {
    fn create_dynamic_property(
        &mut self,
        factory: &str,
        descriptor: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        let name = match args.first() {
            Some(Value::Str(text)) => text.clone(),
            other => return Err(format!("property factory {factory}{descriptor}: name expected, got {other:?}")),
        };
        let (kind, allowed) = match factory {
            "axf" if descriptor == "(Ljava/lang/String;)Laxf;" => {
                (PropertyKind::Bool, vec!["true".to_string(), "false".to_string()])
            }
            "axi" if descriptor == "(Ljava/lang/String;II)Laxi;" => {
                let min = args.get(1).and_then(Value::as_int).unwrap_or(0);
                let max = args.get(2).and_then(Value::as_int).unwrap_or(0);
                let mut values = Vec::new();
                for value in min..=max {
                    values.push(value.to_string());
                }
                (PropertyKind::Integer { min, max }, values)
            }
            "axh" if descriptor == "(Ljava/lang/String;Ljava/lang/Class;)Laxh;" => {
                let enum_class = match args.get(1) {
                    Some(Value::Class(class)) => class.clone(),
                    other => return Err(format!("property factory axh: enum class expected, got {other:?}")),
                };
                let mut values = Vec::new();
                for (_, value) in self.enum_constants(&enum_class)? {
                    values.push(self.enum_string(&value)?);
                }
                (PropertyKind::Enum { enum_class }, values)
            }
            "axh"
                if descriptor
                    == "(Ljava/lang/String;Ljava/lang/Class;Lcom/google/common/base/Predicate;)Laxh;" =>
            {
                let enum_class = match args.get(1) {
                    Some(Value::Class(class)) => class.clone(),
                    other => return Err(format!("property factory axh: enum class expected, got {other:?}")),
                };
                let predicate = args.get(2).cloned().unwrap_or(Value::Null);
                let predicate_class = match &predicate {
                    Value::Object(object) => object.borrow().class.clone(),
                    other => return Err(format!("property factory axh: predicate expected, got {other:?}")),
                };
                let mut values = Vec::new();
                for (_, value) in self.enum_constants(&enum_class)? {
                    let property_value = self.enum_string(&value)?;
                    if self.predicate_accepts(predicate.clone(), &predicate_class, &value)? {
                        values.push(property_value);
                    }
                }
                (PropertyKind::Enum { enum_class }, values)
            }
            "axh" if descriptor == "(Ljava/lang/String;Ljava/lang/Class;[Ljava/lang/Enum;)Laxh;" => {
                let enum_class = match args.get(1) {
                    Some(Value::Class(class)) => class.clone(),
                    other => return Err(format!("property factory axh: enum class expected, got {other:?}")),
                };
                let mut values = Vec::new();
                match args.get(2) {
                    Some(Value::Array(items)) => {
                        for item in items.borrow().iter() {
                            values.push(self.enum_string(item)?);
                        }
                    }
                    other => return Err(format!("property factory axh: enum array expected, got {other:?}")),
                }
                (PropertyKind::Enum { enum_class }, values)
            }
            "axg" if descriptor == "(Ljava/lang/String;)Laxg;" => {
                let enum_class = "fa".to_string();
                let mut values = Vec::new();
                for (_, value) in self.enum_constants(&enum_class)? {
                    values.push(self.enum_string(&value)?);
                }
                (PropertyKind::Enum { enum_class }, values)
            }
            "axg"
                if descriptor
                    == "(Ljava/lang/String;Lcom/google/common/base/Predicate;)Laxg;" =>
            {
                let enum_class = "fa".to_string();
                let predicate = args.get(1).cloned().unwrap_or(Value::Null);
                let predicate_class = match &predicate {
                    Value::Object(object) => object.borrow().class.clone(),
                    other => return Err(format!("property factory axg: predicate expected, got {other:?}")),
                };
                let mut values = Vec::new();
                for (_, value) in self.enum_constants(&enum_class)? {
                    let property_value = self.enum_string(&value)?;
                    if self.predicate_accepts(predicate.clone(), &predicate_class, &value)? {
                        values.push(property_value);
                    }
                }
                (PropertyKind::Enum { enum_class }, values)
            }
            _ => return Err(format!("dynamic property factory not modelled: {factory}{descriptor}")),
        };
        let sequence = self.dynamic_next;
        self.dynamic_next += 1;
        let key = ("@dynamic".to_string(), sequence.to_string());
        self.props.insert(
            key.clone(),
            LegacyProperty {
                owner: key.0.clone(),
                field: key.1.clone(),
                name,
                kind,
                allowed,
            },
        );
        Ok(Value::Property(PropRef { owner: key.0, field: key.1 }))
    }

    fn predicate_accepts(
        &mut self,
        predicate: Value,
        predicate_class: &str,
        candidate: &Value,
    ) -> Result<bool, String> {
        let result = self.call_method(
            predicate_class,
            Some(predicate),
            "apply",
            "(Ljava/lang/Object;)Z",
            vec![candidate.clone()],
            0,
        )?;
        result
            .as_bool()
            .ok_or_else(|| format!("predicate {predicate_class}.apply returned {result:?}"))
    }

    fn resolve_properties(&mut self, specs: &[PropSpec]) -> Result<Vec<LegacyProperty>, String> {
        let mut resolved = Vec::with_capacity(specs.len());
        for spec in specs {
            let allowed = match &spec.kind_spec {
                KindSpec::Bool => vec!["true".to_string(), "false".to_string()],
                KindSpec::Integer { min, max } => {
                    let mut values = Vec::new();
                    for value in *min..=*max {
                        values.push(value.to_string());
                    }
                    values
                }
                KindSpec::Enum { enum_class, filter } => {
                    let constants = self.enum_constants(enum_class).map_err(|error| {
                        format!("{}.{}: enum {enum_class}: {error}", spec.owner, spec.field)
                    })?;
                    let mut candidates = Vec::with_capacity(constants.len());
                    for (field, value) in constants {
                        let name = self.enum_string(&value)?;
                        candidates.push((field, value, name));
                    }
                    match filter {
                        EnumFilter::All => candidates
                            .into_iter()
                            .map(|(_, _, name)| name)
                            .collect::<Vec<_>>(),
                        EnumFilter::Explicit(fields) => {
                            let mut values = Vec::new();
                            for (owner, field) in fields {
                                let value = self.get_static(
                                    owner,
                                    field,
                                    &format!("L{enum_class};"),
                                )?;
                                values.push(self.enum_string(&value)?);
                            }
                            values
                        }
                        EnumFilter::PredicateNew(predicate_class) => {
                            let object = Value::Object(Rc::new(RefCell::new(Object {
                                class: predicate_class.clone(),
                                fields: BTreeMap::new(),
                            })));
                            if self.find_method(predicate_class, "<init>", "()V")?.is_some() {
                                self.call_method(
                                    predicate_class,
                                    Some(object.clone()),
                                    "<init>",
                                    "()V",
                                    Vec::new(),
                                    0,
                                )?;
                            }
                            let mut values = Vec::new();
                            for (_, value, name) in candidates {
                                if self.predicate_accepts(object.clone(), predicate_class, &value)? {
                                    values.push(name);
                                }
                            }
                            values
                        }
                        EnumFilter::PredicateStatic(owner, field, descriptor) => {
                            let predicate = self.get_static(owner, field, descriptor)?;
                            let predicate_class = match &predicate {
                                Value::Object(object) => object.borrow().class.clone(),
                                other => {
                                    return Err(format!(
                                        "predicate static field {owner}.{field} is not an object: {other:?}"
                                    ))
                                }
                            };
                            let mut values = Vec::new();
                            for (_, value, name) in candidates {
                                if self.predicate_accepts(
                                    predicate.clone(),
                                    &predicate_class,
                                    &value,
                                )? {
                                    values.push(name);
                                }
                            }
                            values
                        }
                    }
                }
            };
            if allowed.is_empty() {
                return Err(format!("{}.{}: property has no allowed values", spec.owner, spec.field));
            }
            let property = LegacyProperty {
                owner: spec.owner.clone(),
                field: spec.field.clone(),
                name: spec.name.clone(),
                kind: match &spec.kind_spec {
                    KindSpec::Bool => PropertyKind::Bool,
                    KindSpec::Integer { min, max } => PropertyKind::Integer { min: *min, max: *max },
                    KindSpec::Enum { enum_class, .. } => PropertyKind::Enum {
                        enum_class: enum_class.clone(),
                    },
                },
                allowed,
            };
            self.props.insert(
                (property.owner.clone(), property.field.clone()),
                property.clone(),
            );
            resolved.push(property);
        }
        Ok(resolved)
    }

    fn resolve_field_owner(&mut self, owner: &str, name: &str, descriptor: &str) -> String {
        let mut current = owner.to_string();
        let mut seen = std::collections::BTreeSet::new();
        while !current.is_empty() && seen.insert(current.clone()) {
            let Ok(class) = self.classes.load(&current) else { break; };
            if class.fields.iter().any(|field| field.name == name && field.descriptor == descriptor) {
                return current;
            }
            current = class.super_name.clone();
        }
        owner.to_string()
    }

    fn field_of(block: &Value, name: &str) -> Value {
        match block {
            Value::Object(object) => {
                let borrowed = object.borrow();
                if let Some(value) = borrowed.fields.get(&format!("aow.{name}")) {
                    return value.clone();
                }
                if let Some(value) = borrowed.fields.get(name) {
                    return value.clone();
                }
                for (key, value) in &borrowed.fields {
                    if key.split_once('.').map(|(_, field)| field) == Some(name) {
                        return value.clone();
                    }
                }
                Value::Null
            }
            _ => Value::Null,
        }
    }

    fn field_f32(block: &Value, name: &str) -> f32 {
        match Self::field_of(block, name) {
            Value::Float(value) => value,
            Value::Double(value) => value as f32,
            Value::Int(value) => value as f32,
            _ => 0.0,
        }
    }

    fn field_i32(block: &Value, name: &str) -> i32 {
        Self::field_of(block, name).as_int().unwrap_or(0)
    }

    fn field_bool(block: &Value, name: &str) -> bool {
        Self::field_of(block, name).as_bool().unwrap_or(false)
    }

    fn class_is_a(&mut self, class_name: &str, ancestor: &str) -> Result<bool, String> {
        let mut current = class_name.to_string();
        let mut seen = HashSet::new();
        while !current.is_empty() && !seen.contains(&current) {
            if current == ancestor {
                return Ok(true);
            }
            if current == "java/lang/Object" {
                return Ok(false);
            }
            seen.insert(current.clone());
            let class = self.classes.load(&current)?;
            current = class.super_name.clone();
        }
        Ok(false)
    }

    fn block_bounding_box(&mut self, block: &Value, class_name: &str, state: &Value, collision: bool) -> Result<Value, String> {
        let (name, label) = if collision { ("a", "getCollisionBoundingBox") } else { ("b", "getBoundingBox") };
        self.call_method(
            class_name,
            Some(block.clone()),
            name,
            "(Lawt;Lamy;Let;)Lbhb;",
            vec![state.clone(), dummy_block_world(), dummy_block_pos()],
            0,
        )
        .map_err(|error| format!("{label}: {error}"))
    }

    fn aabb_numbers(value: &Value) -> Option<[f64; 6]> {
        let object = match value {
            Value::Object(object) if object.borrow().class == "bhb" => object,
            _ => return None,
        };
        let borrowed = object.borrow();
        let mut numbers = [0.0f64; 6];
        for (index, field) in ["a", "b", "c", "d", "e", "f"].iter().enumerate() {
            let value = borrowed
                .fields
                .get(&format!("bhb.{field}"))
                .or_else(|| borrowed.fields.get(*field))?;
            numbers[index] = match value {
                Value::Double(number) => *number,
                Value::Float(number) => *number as f64,
                Value::Int(number) => *number as f64,
                _ => return None,
            };
        }
        Some(numbers)
    }

    fn aabb_to_json(value: &Value) -> Result<Json, String> {
        match value {
            Value::Null => Ok(Json::Null),
            _ => {
                let numbers = Self::aabb_numbers(value)
                    .ok_or_else(|| format!("invalid AxisAlignedBB value: {value:?}"))?;
                Ok(Json::Array(numbers.iter().map(|number| json!(number)).collect()))
            }
        }
    }

    fn value_enum_name(&mut self, value: &Value) -> Result<String, String> {
        if let Value::Object(object) = value {
            if let Some(Value::Str(name)) = object.borrow().fields.get("name") {
                return Ok(name.clone());
            }
        }
        let class_name = match value {
            Value::Object(object) => object.borrow().class.clone(),
            other => return Err(format!("enum value expected, got {other:?}")),
        };
        let result = self.call_method(
            &class_name,
            Some(value.clone()),
            "name",
            "()Ljava/lang/String;",
            Vec::new(),
            0,
        )?;
        result
            .as_string()
            .ok_or_else(|| format!("{class_name}.name() did not return a string"))
    }

    fn enum_values(&mut self, enum_class: &str, descriptor: &str) -> Result<Vec<(String, Value)>, String> {
        let values = self.call_static(enum_class, "values", descriptor, Vec::new(), 0)?;
        let items = match values {
            Value::Array(items) => items,
            other => return Err(format!("{enum_class}.values() returned {other:?}")),
        };
        let mut out = Vec::new();
        for value in items.borrow().iter() {
            let name = self.value_enum_name(value)?;
            out.push((name, value.clone()));
        }
        Ok(out)
    }

    fn vec3d_json(value: &Value) -> Result<Json, String> {
        let object = match value {
            Value::Object(object) if object.borrow().class == "bhe" => object,
            other => return Err(format!("Vec3d expected, got {other:?}")),
        };
        let borrowed = object.borrow();
        let mut numbers = [0.0f64; 3];
        for (index, field) in ["b", "c", "d"].iter().enumerate() {
            let value = borrowed
                .fields
                .get(&format!("bhe.{field}"))
                .or_else(|| borrowed.fields.get(*field))
                .ok_or_else(|| format!("Vec3d field {field} missing"))?;
            numbers[index] = match value {
                Value::Double(number) => *number,
                Value::Float(number) => *number as f64,
                Value::Int(number) => *number as f64,
                _ => return Err(format!("Vec3d field {field} is not numeric: {value:?}")),
            };
        }
        Ok(Json::Array(numbers.iter().map(|number| json!(number)).collect()))
    }

    fn default_state_of(block: &Value) -> Result<Value, String> {
        match Self::field_of(block, "c") {
            value @ Value::State(_) => Ok(value),
            other => Err(format!("block default state missing: {other:?}")),
        }
    }

    fn block_state_from_meta(&mut self, block: &Value, class_name: &str, meta: i32) -> Result<Value, String> {
        self.call_method(
            class_name,
            Some(block.clone()),
            "a",
            "(I)Lawt;",
            vec![Value::Int(meta)],
            0,
        )
    }

    fn block_state_meta(&mut self, block: &Value, class_name: &str, state: &Value) -> Result<i32, String> {
        let result = self.call_method(
            class_name,
            Some(block.clone()),
            "e",
            "(Lawt;)I",
            vec![state.clone()],
            0,
        )?;
        result
            .as_int()
            .ok_or_else(|| format!("getMetaFromState returned {result:?}"))
    }

    fn block_state_light_value(&mut self, block: &Value, class_name: &str, state: &Value) -> Result<i32, String> {
        let result = self.call_method(
            class_name,
            Some(block.clone()),
            "o",
            "(Lawt;)I",
            vec![state.clone()],
            0,
        )?;
        result
            .as_int()
            .ok_or_else(|| format!("getLightValue returned {result:?}"))
    }

    fn block_state_light_opacity(&mut self, block: &Value, class_name: &str, state: &Value) -> Result<i32, String> {
        let result = self.call_method(
            class_name,
            Some(block.clone()),
            "m",
            "(Lawt;)I",
            vec![state.clone()],
            0,
        )?;
        result
            .as_int()
            .ok_or_else(|| format!("getLightOpacity returned {result:?}"))
    }

    fn run_register_blocks(&mut self) -> Result<(), String> {
        let class = self.classes.load("aow")?;
        let method = class
            .methods
            .iter()
            .find(|method| method.name == "w" && method.descriptor == "()V")
            .cloned()
            .ok_or_else(|| "Block.registerBlocks (aow.w()V) not found".to_string())?;
        self.exec_method(class, &method, None, Vec::new(), 0)?;
        let air = self.get_static("bcz", "a", "Lbcz;")?;
        let blocks: Vec<(String, Value)> = self
            .registered_blocks
            .iter()
            .map(|(_, _, block)| match block {
                Value::Object(object) => (object.borrow().class.clone(), block.clone()),
                _ => (String::new(), block.clone()),
            })
            .collect();
        for (class_name, block) in blocks {
            let material = Self::field_of(&block, "x");
            let is_air = match (&material, &air) {
                (Value::Object(left), Value::Object(right)) => Rc::ptr_eq(left, right),
                _ => false,
            };
            let use_neighbor = if is_air {
                false
            } else {
                self.class_is_a(&class_name, "aud")?
                    || self.class_is_a(&class_name, "arf")?
                    || class_name == "aqn"
                    || class_name == "arc"
                    || Self::field_bool(&block, "n")
                    || Self::field_i32(&block, "m") == 0
            };
            if let Value::Object(object) = &block {
                object
                    .borrow_mut()
                    .fields
                    .insert("p".to_string(), Value::Bool(use_neighbor));
            }
        }
        Ok(())
    }

    fn run_register_items(&mut self) -> Result<(), String> {
        self.captured_items.clear();
        let class = self.classes.load("ain")?;
        let method = class
            .methods
            .iter()
            .find(|method| method.name == "t" && method.descriptor == "()V")
            .cloned()
            .ok_or_else(|| "Item.registerItems (ain.t()V) not found".to_string())?;
        self.exec_method(class, &method, None, Vec::new(), 0)?;
        Ok(())
    }

    fn item_getter_i32(&mut self, item: &Value, class_name: &str, name: &str, field_name: &str) -> Result<i32, String> {
        let value = self
            .call_method(class_name, Some(item.clone()), name, "()I", Vec::new(), 0)
            .map_err(|error| format!("{class_name}.{name}()I: {error}"))?;
        if let Some(number) = value.as_int() {
            return Ok(number);
        }
        let field = Self::declared_field(item, "ain", field_name)?;
        field.as_int().ok_or_else(|| format!("{class_name}.{name}()I returned {value:?}"))
    }

    fn item_getter_bool(&mut self, item: &Value, class_name: &str, name: &str, field_name: &str) -> Result<bool, String> {
        let value = self
            .call_method(class_name, Some(item.clone()), name, "()Z", Vec::new(), 0)
            .map_err(|error| format!("{class_name}.{name}()Z: {error}"))?;
        if let Some(flag) = value.as_bool() {
            return Ok(flag);
        }
        let field = Self::declared_field(item, "ain", field_name)?;
        field.as_bool().ok_or_else(|| format!("{class_name}.{name}()Z returned {value:?}"))
    }

    fn item_method_bool(&mut self, item: &Value, class_name: &str, name: &str) -> Result<bool, String> {
        let value = self
            .call_method(class_name, Some(item.clone()), name, "()Z", Vec::new(), 0)
            .map_err(|error| format!("{class_name}.{name}()Z: {error}"))?;
        value
            .as_bool()
            .ok_or_else(|| format!("{class_name}.{name}()Z returned {value:?}"))
    }

    fn item_getter_string(&mut self, item: &Value, class_name: &str, name: &str) -> Result<String, String> {
        let value = self
            .call_method(class_name, Some(item.clone()), name, "()Ljava/lang/String;", Vec::new(), 0)
            .map_err(|error| format!("{class_name}.{name}()String: {error}"))?;
        value
            .as_string()
            .ok_or_else(|| format!("{class_name}.{name}()String returned {value:?}"))
    }

    fn creative_tab_label(field: &str) -> String {
        match field {
            "b" => "buildingBlocks",
            "c" => "decorations",
            "d" => "redstone",
            "e" => "transportation",
            "f" | "l" => "misc",
            "g" => "search",
            "h" => "food",
            "i" => "tools",
            "j" => "combat",
            "k" => "brewing",
            "m" => "hotbar",
            "n" => "inventory",
            other => other,
        }
        .to_string()
    }

    fn item_creative_tab(&mut self, item: &Value, class_name: &str) -> Result<Option<String>, String> {
        let value = self
            .call_method(class_name, Some(item.clone()), "b", "()Lahp;", Vec::new(), 0)
            .map_err(|error| format!("{class_name}.getCreativeTab: {error}"))?;
        match value {
            Value::Null => Ok(None),
            Value::Object(object) => {
                let borrowed = object.borrow();
                if let Some(Value::Str(name)) = borrowed.fields.get("field") {
                    return Ok(Some(Self::creative_tab_label(name)));
                }
                for key in ["ahp.p", "p", "ahp.b", "b"] {
                    if let Some(Value::Str(name)) = borrowed.fields.get(key) {
                        let label = match name.as_str() {
                            "itemGroup.buildingBlocks" => "buildingBlocks",
                            "itemGroup.decorations" => "decorations",
                            "itemGroup.redstone" => "redstone",
                            "itemGroup.transportation" => "transportation",
                            "itemGroup.hotbar" => "hotbar",
                            "itemGroup.search" => "search",
                            "itemGroup.misc" => "misc",
                            "itemGroup.food" => "food",
                            "itemGroup.tools" => "tools",
                            "itemGroup.combat" => "combat",
                            "itemGroup.brewing" => "brewing",
                            "itemGroup.inventory" => "inventory",
                            other => Self::creative_tab_label(other).leak(),
                        };
                        return Ok(Some(label.to_string()));
                    }
                }
                for key in ["ahp.a", "a"] {
                    if let Some(Value::Int(index)) = borrowed.fields.get(key) {
                        let field = match index {
                            0 => "b", 1 => "c", 2 => "d", 3 => "e", 4 => "m", 5 => "g",
                            6 => "f", 7 => "h", 8 => "i", 9 => "j", 10 => "k", 11 => "n", _ => "b",
                        };
                        return Ok(Some(Self::creative_tab_label(field)));
                    }
                }
                Ok(Some(format!("<{}>", borrowed.class)))
            }
            other => Err(format!("{class_name}.getCreativeTab returned {other:?}")),
        }
    }

    fn declared_field(item: &Value, owner: &str, name: &str) -> Result<Value, String> {
        match item {
            Value::Object(object) => {
                let borrowed = object.borrow();
                borrowed
                    .fields
                    .get(&format!("{owner}.{name}"))
                    .or_else(|| borrowed.fields.get(name))
                    .cloned()
                    .ok_or_else(|| format!("missing field {owner}.{name} on {}", borrowed.class))
            }
            other => Err(format!("item is not object: {other:?}")),
        }
    }

    fn block_container_for(&mut self, block: &Value, class_name: &str) -> Result<Rc<RefCell<Container>>, String> {
        let result = self.call_method(class_name, Some(block.clone()), "b", "()Lawu;", Vec::new(), 0)?;
        let Value::Container(container) = result else {
            return Err(format!("{class_name}.createBlockState returned {result:?}"));
        };
        Ok(container)
    }

    fn expand_container_states(&mut self, container: &Rc<RefCell<Container>>) -> Result<Vec<(BTreeMap<String, String>, Vec<(String, Vec<String>)>)>, String> {
        let (props, base_values) = {
            let borrowed = container.borrow();
            let base = borrowed.base.as_ref().ok_or_else(|| "container has no base state".to_string())?;
            (borrowed.props.clone(), base.values.clone())
        };
        let mut property_schema = BTreeMap::new();
        let mut property_order = Vec::new();
        for reference in props {
            let property = self.property(&reference)?.clone();
            if !property_schema.contains_key(&property.name) {
                property_order.push((property.name.clone(), property.allowed.clone()));
            }
            property_schema.insert(property.name.clone(), property.allowed.clone());
        }
        property_order.sort_by(|left, right| left.0.cmp(&right.0));
        let mut rows = vec![base_values];
        for (name, allowed) in &property_order {
            let mut next = Vec::with_capacity(rows.len() * allowed.len().max(1));
            for values in &rows {
                for value in allowed {
                    let mut extended = values.clone();
                    extended.insert(name.clone(), value.clone());
                    next.push(extended);
                }
            }
            rows = next;
        }
        Ok(rows.into_iter().map(|values| (values, property_order.clone())).collect())
    }

    fn block_property_refs(&mut self, block_class: &str) -> Result<Vec<PropRef>, String> {
        let block = Value::Object(Rc::new(RefCell::new(Object {
            class: block_class.to_string(),
            fields: BTreeMap::new(),
        })));
        let result = self.call_method(
            block_class,
            Some(block),
            "b",
            "()Lawu;",
            Vec::new(),
            0,
        )?;
        let Value::Container(container) = result else {
            return Err(format!("{block_class}.createBlockState returned {result:?}"));
        };
        let references = container.borrow().props.clone();
        Ok(references)
    }
}

#[derive(Debug, Clone)]
pub struct LegacyBlockProperties {
    pub id: u16,
    pub name: String,
    pub class: String,
    pub properties: BTreeMap<String, Vec<String>>,
    pub property_order: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LegacyPropertySchema {
    pub properties: Vec<LegacyProperty>,
    pub blocks: Vec<LegacyBlockProperties>,
}

pub fn export_property_schema(jar: &Path, registry: &LegacyRegistry) -> Result<LegacyPropertySchema, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    let properties = vm.resolve_properties(&specs)?;
    let mut blocks = Vec::with_capacity(registry.blocks.len());
    for block in &registry.blocks {
        let references = vm
            .block_property_refs(&block.class)
            .map_err(|error| format!("block {} ({}): {error}", block.name, block.class))?;
        let mut schema = BTreeMap::new();
        let mut order = Vec::new();
        for reference in references {
            let property = vm.property(&reference)?.clone();
            if !schema.contains_key(&property.name) {
                order.push(property.name.clone());
            }
            schema.insert(property.name.clone(), property.allowed.clone());
        }
        blocks.push(LegacyBlockProperties {
            id: block.id,
            name: block.name.clone(),
            class: block.class.clone(),
            properties: schema,
            property_order: order,
        });
    }
    Ok(LegacyPropertySchema { properties, blocks })
}

pub fn export_block_states(jar: &Path, registry: &LegacyRegistry) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    let mut blocks_json = Vec::with_capacity(registry.blocks.len());
    let mut total_states = 0usize;
    for entry in &registry.blocks {
        let Some(block) = vm
            .registered_blocks
            .iter()
            .find(|(id, name, _)| *id == entry.id && name == &entry.name)
            .map(|(_, _, block)| block.clone())
        else {
            return Err(format!("block {} ({}) missing from registration", entry.name, entry.id));
        };
        let class_name = match &block {
            Value::Object(object) => object.borrow().class.clone(),
            _ => return Err(format!("block {} is not an object", entry.name)),
        };
        let container = vm
            .block_container_for(&block, &class_name)
            .map_err(|error| format!("{}.createBlockState: {error}", entry.name))?;
        let default_state = Vm::default_state_of(&block)?;
        let default_values = match &default_state {
            Value::State(state) => state.values.clone(),
            _ => return Err(format!("{} default state invalid", entry.name)),
        };
        let default_meta = vm
            .block_state_meta(&block, &class_name, &default_state)
            .map_err(|error| format!("{}.getMetaFromState(default): {error}", entry.name))?;
        let default_state_id = i32::from(entry.id) + default_meta * 4096;
        let expanded = vm
            .expand_container_states(&container)
            .map_err(|error| format!("{} state expansion: {error}", entry.name))?;
        let property_order: Vec<(String, Vec<String>)> = expanded.first().map(|(_, order)| order.clone()).unwrap_or_default();
        let mut properties_json = Map::new();
        for (name, allowed) in &property_order {
            properties_json.insert(name.clone(), Json::Array(allowed.iter().map(|value| Json::String(value.clone())).collect()));
        }
        let mut states_json = Vec::with_capacity(expanded.len());
        for (values, _) in &expanded {
            let state_value = Value::State(Rc::new(StateObj {
                block: class_name.clone(),
                values: values.clone(),
                block_object: Some(block.clone()),
            }));
            let meta = vm
                .block_state_meta(&block, &class_name, &state_value)
                .map_err(|error| format!("{}.getMetaFromState({values:?}): {error}", entry.name))?;
            let light_value = vm
                .block_state_light_value(&block, &class_name, &state_value)
                .map_err(|error| format!("{}.getLightValue({values:?}): {error}", entry.name))?;
            let light_opacity = vm
                .block_state_light_opacity(&block, &class_name, &state_value)
                .map_err(|error| format!("{}.getLightOpacity({values:?}): {error}", entry.name))?;
            let state_id = i32::from(entry.id) + meta * 4096;
            let bounds = vm
                .block_bounding_box(&block, &class_name, &state_value, false)
                .map_err(|error| format!("{}.getBoundingBox({values:?}): {error}", entry.name))?;
            let collision_box = vm
                .block_bounding_box(&block, &class_name, &state_value, true)
                .map_err(|error| format!("{}.getCollisionBoundingBox({values:?}): {error}", entry.name))?;
            let bounds_json = Vm::aabb_to_json(&bounds)
                .map_err(|error| format!("{}.bounds({values:?}): {error}", entry.name))?;
            let collision_json = Vm::aabb_to_json(&collision_box)
                .map_err(|error| format!("{}.collisionBox({values:?}): {error}", entry.name))?;
            let mut state_properties = Map::new();
            for (name, value) in values {
                state_properties.insert(name.clone(), Json::String(value.clone()));
            }
            states_json.push(json!({
                "meta": meta,
                "stateId": state_id,
                "default": *values == default_values,
                "lightValue": light_value,
                "lightOpacity": light_opacity,
                "bounds": bounds_json,
                "collisionBox": collision_json,
                "properties": Json::Object(state_properties),
            }));
        }
        let mut meta_states_json = Vec::with_capacity(16);
        for meta in 0..16i32 {
            let state = match vm.block_state_from_meta(&block, &class_name, meta) {
                Ok(state) => state,
                Err(error) => {
                    meta_states_json.push(json!({
                        "meta": meta,
                        "error": format!("IllegalArgumentException: {error}"),
                    }));
                    continue;
                }
            };
            let meta_of = vm
                .block_state_meta(&block, &class_name, &state)
                .map_err(|error| format!("{}.getMetaFromState(getStateFromMeta({meta})): {error}", entry.name))?;
            meta_states_json.push(json!({
                "meta": meta,
                "metaOf": meta_of,
                "stateId": i32::from(entry.id) + meta_of * 4096,
            }));
        }
        let material = match Vm::field_of(&block, "x") {
            Value::Object(object) => object.borrow().class.clone(),
            _ => String::new(),
        };
        let sound = vm
            .call_method(&class_name, Some(block.clone()), "v", "()Laty;", Vec::new(), 0)
            .map_err(|error| format!("{}.getSoundType: {error}", entry.name))?;
        let sound_type = match &sound {
            Value::Object(object) => object.borrow().class.clone(),
            _ => String::new(),
        };
        let translation = vm
            .call_method(&class_name, Some(block.clone()), "a", "()Ljava/lang/String;", Vec::new(), 0)
            .map_err(|error| format!("{}.getTranslationKey: {error}", entry.name))?
            .as_string()
            .unwrap_or_default();
        total_states += states_json.len();
        blocks_json.push(json!({
            "id": entry.id,
            "name": entry.name,
            "class": class_name,
            "hardness": Vm::field_f32(&block, "q"),
            "resistance": Vm::field_f32(&block, "r"),
            "lightValue": Vm::field_i32(&block, "o"),
            "lightOpacity": Vm::field_i32(&block, "m"),
            "material": material,
            "soundType": sound_type,
            "fullBlock": Vm::field_bool(&block, "l"),
            "translucent": Vm::field_bool(&block, "n"),
            "hasTileEntity": Vm::field_bool(&block, "u"),
            "useNeighborBrightness": Vm::field_bool(&block, "p"),
            "needsRandomTick": Vm::field_bool(&block, "t"),
            "properties": Json::Object(properties_json),
            "defaultMeta": default_meta,
            "defaultStateId": default_state_id,
            "stateCount": states_json.len(),
            "translationKey": translation,
            "states": states_json,
            "metaStates": meta_states_json,
        }));
    }
    Ok(json!({
        "blocks": blocks_json.len(),
        "totalStates": total_states,
        "shapeStates": total_states,
        "data": blocks_json,
    }))
}

/// Export every vanilla `Material` constant and the material bound to each
/// block.
///
/// `block-behaviour.json` records only the returned class name (`bcz`). The
/// actual material determines liquidity, solidity, collision movement,
/// flammability, replaceability, grass blocking, tool requirements, piston
/// push reaction and map colour, so this table resolves both the 36 static
/// `Material` instances and each of the 254 blocks' material identity.
pub fn export_material_properties(jar: &Path, registry: &LegacyRegistry) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;

    let material_fields: [(&str, &str); 36] = [
        ("a", "air"), ("b", "grass"), ("c", "ground"), ("d", "wood"), ("e", "rock"),
        ("f", "iron"), ("g", "anvil"), ("h", "water"), ("i", "lava"), ("j", "leaves"),
        ("k", "plants"), ("l", "vine"), ("m", "sponge"), ("n", "cloth"), ("o", "fire"),
        ("p", "sand"), ("q", "circuits"), ("r", "carpet"), ("s", "glass"), ("t", "redstone_light"),
        ("u", "tnt"), ("v", "coral"), ("w", "ice"), ("x", "packed_ice"), ("y", "snow"),
        ("z", "crafted_snow"), ("A", "cactus"), ("B", "clay"), ("C", "gourd"), ("D", "dragon_egg"),
        ("E", "portal"), ("F", "cake"), ("G", "web"), ("H", "piston"), ("I", "barrier"),
        ("J", "structure_void"),
    ];
    let call_bool = |vm: &mut Vm, material: &Value, class_name: &str, name: &str| -> Result<bool, String> {
        Ok(vm
            .call_method(class_name, Some(material.clone()), name, "()Z", Vec::new(), 0)
            .map_err(|error| format!("Material.{name}: {error}"))?
            .as_bool()
            .unwrap_or(false))
    };
    let mut material_values: Vec<(String, Value)> = Vec::new();
    let mut materials = Map::new();
    let mut failures = Vec::new();
    for (field, key) in material_fields {
        let material = match vm.get_static("bcz", field, "Lbcz;") {
            Ok(value) => value,
            Err(error) => {
                failures.push(format!("Material.{field}: {error}"));
                continue;
            }
        };
        let class_name = match &material {
            Value::Object(object) => object.borrow().class.clone(),
            other => {
                failures.push(format!("Material.{field}: not object ({other:?})"));
                continue;
            }
        };
        let profile = (|| -> Result<Json, String> {
            let is_opaque = call_bool(&mut vm, &material, &class_name, "a")?;
            let is_solid = call_bool(&mut vm, &material, &class_name, "b")?;
            let blocks_movement = call_bool(&mut vm, &material, &class_name, "c")?;
            let is_liquid = call_bool(&mut vm, &material, &class_name, "d")?;
            let can_burn = call_bool(&mut vm, &material, &class_name, "h")?;
            let replaceable = call_bool(&mut vm, &material, &class_name, "j")?;
            let can_block_grass = call_bool(&mut vm, &material, &class_name, "k")?;
            let requires_no_tool = call_bool(&mut vm, &material, &class_name, "l")?;
            let push_value = vm.call_method(&class_name, Some(material.clone()), "m", "()Lbdc;", Vec::new(), 0)?;
            let push_reaction = vm.value_enum_name(&push_value)?;
            let map_color = Vm::field_of(&material, "N");
            if matches!(map_color, Value::Null) {
                return Err("material map color missing".into());
            }
            let map_color_value = Vm::field_i32(&map_color, "ac");
            let map_color_index = Vm::field_i32(&map_color, "ad");
            Ok(json!({
                "staticField": field,
                "isOpaque": is_opaque,
                "isSolid": is_solid,
                "blocksMovement": blocks_movement,
                "isLiquid": is_liquid,
                "canBurn": can_burn,
                "isReplaceable": replaceable,
                "canBlockGrass": can_block_grass,
                "requiresNoTool": requires_no_tool,
                "pushReaction": push_reaction,
                "mapColor": map_color_value,
                "mapColorIndex": map_color_index,
            }))
        })();
        match profile {
            Ok(profile) => {
                material_values.push((key.to_string(), material));
                materials.insert(key.to_string(), profile);
            }
            Err(error) => failures.push(format!("Material.{field} ({key}): {error}")),
        }
    }

    let mut blocks_json = Vec::with_capacity(registry.blocks.len());
    for entry in &registry.blocks {
        let Some(block) = vm
            .registered_blocks
            .iter()
            .find(|(id, name, _)| *id == entry.id && name == &entry.name)
            .map(|(_, _, block)| block.clone())
        else {
            failures.push(format!("block {} ({}) missing from registration", entry.name, entry.id));
            continue;
        };
        let material = Vm::field_of(&block, "x");
        let material_ptr = match &material {
            Value::Object(object) => Rc::as_ptr(object),
            _ => {
                failures.push(format!("block {} material is not an object", entry.name));
                continue;
            }
        };
        let Some(key) = material_values.iter().find_map(|(key, value)| match value {
            Value::Object(object) if Rc::as_ptr(object) == material_ptr => Some(key.clone()),
            _ => None,
        }) else {
            failures.push(format!("block {} material is not a known static Material", entry.name));
            continue;
        };
        blocks_json.push(json!({
            "id": entry.id,
            "name": entry.name,
            "material": key,
        }));
    }

    Ok(json!({
        "count": materials.len(),
        "blockCount": blocks_json.len(),
        "totalBlocks": registry.blocks.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "materials": Json::Object(materials),
        "data": blocks_json,
    }))
}

pub fn export_block_behaviour(jar: &Path, registry: &LegacyRegistry) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    let facings = vm.enum_values("fa", "()[Lfa;")?;
    let mut blocks_json = Vec::with_capacity(registry.blocks.len());
    let mut total_states = 0usize;
    for entry in &registry.blocks {
        let Some(block) = vm
            .registered_blocks
            .iter()
            .find(|(id, name, _)| *id == entry.id && name == &entry.name)
            .map(|(_, _, block)| block.clone())
        else {
            return Err(format!("block {} ({}) missing from registration", entry.name, entry.id));
        };
        let class_name = match &block {
            Value::Object(object) => object.borrow().class.clone(),
            _ => return Err(format!("block {} is not an object", entry.name)),
        };
        let container = vm
            .block_container_for(&block, &class_name)
            .map_err(|error| format!("{}.createBlockState: {error}", entry.name))?;
        let expanded = vm
            .expand_container_states(&container)
            .map_err(|error| format!("{} state expansion: {error}", entry.name))?;
        let render_layer = vm
            .call_method(&class_name, Some(block.clone()), "f", "()Lamm;", Vec::new(), 0)
            .map_err(|error| format!("{}.getRenderLayer: {error}", entry.name))
            .and_then(|value| vm.value_enum_name(&value))
            .map_err(|error| format!("{}.getRenderLayer enum: {error}", entry.name))?;
        let mut states_json = Vec::with_capacity(expanded.len());
        for (values, _) in &expanded {
            let state = StateObj {
                block: class_name.clone(),
                values: values.clone(),
                block_object: Some(block.clone()),
            };
            let meta = vm
                .block_state_meta(&block, &class_name, &Value::State(Rc::new(state.clone())))
                .map_err(|error| format!("{}.getMetaFromState({values:?}): {error}", entry.name))?;
            let state_id = i32::from(entry.id) + meta * 4096;
            let state_bool = |vm: &mut Vm, name: &str, descriptor: &str| -> Result<bool, String> {
                vm.call_state(&state, name, descriptor, Vec::new())?
                    .as_bool()
                    .ok_or_else(|| format!("{}.{name}{descriptor} did not return bool", entry.name))
            };
            let is_full_block = state_bool(&mut vm, "b", "()Z")?;
            let is_full_cube = state_bool(&mut vm, "g", "()Z")?;
            let is_opaque_cube = state_bool(&mut vm, "p", "()Z")?;
            let is_translucent = state_bool(&mut vm, "e", "()Z")?;
            let can_provide_power = state_bool(&mut vm, "m", "()Z")?;
            let has_comparator = state_bool(&mut vm, "n", "()Z")?;
            let is_block_normal_cube = state_bool(&mut vm, "k", "()Z")?;
            let is_normal_cube = state_bool(&mut vm, "l", "()Z")?;
            let causes_suffocation = state_bool(&mut vm, "r", "()Z")?;
            let light_opacity = vm
                .call_state(&state, "c", "()I", Vec::new())?
                .as_int()
                .ok_or_else(|| format!("{}.getLightOpacity did not return int", entry.name))?;
            let light_value = vm
                .call_state(&state, "d", "()I", Vec::new())?
                .as_int()
                .ok_or_else(|| format!("{}.getLightValue did not return int", entry.name))?;
            let ambient = vm
                .call_state(&state, "j", "()F", Vec::new())?;
            let ambient_occlusion_light_value = match ambient {
                Value::Float(number) => number as f64,
                Value::Double(number) => number,
                Value::Int(number) => number as f64,
                other => return Err(format!("{}.getAmbientOcclusionLightValue returned {other:?}", entry.name)),
            };
            let render_type_value = vm.call_state(&state, "i", "()Latj;", Vec::new())?;
            let render_type = vm
                .value_enum_name(&render_type_value)
                .map_err(|error| format!("{}.getRenderType enum: {error}", entry.name))?;
            let push_reaction_value = vm.call_state(&state, "o", "()Lbdc;", Vec::new())?;
            let push_reaction = vm
                .value_enum_name(&push_reaction_value)
                .map_err(|error| format!("{}.getPushReaction enum: {error}", entry.name))?;
            let offset = Vm::vec3d_json(
                &vm.call_state(
                    &state,
                    "f",
                    "(Lamy;Let;)Lbhe;",
                    vec![dummy_block_world(), dummy_block_pos()],
                )
                .map_err(|error| format!("{}.getOffset({values:?}): {error}", entry.name))?,
            )?;
            let mut face_shapes = Map::new();
            for (facing_name, facing_value) in &facings {
                let shape = vm
                    .call_method(
                        &class_name,
                        Some(block.clone()),
                        "a",
                        "(Lamy;Lawt;Let;Lfa;)Lawr;",
                        vec![
                            dummy_block_world(),
                            Value::State(Rc::new(state.clone())),
                            dummy_block_pos(),
                            facing_value.clone(),
                        ],
                        0,
                    )
                    .map_err(|error| format!("{}.getBlockFaceShape({facing_name}): {error}", entry.name))?;
                face_shapes.insert(
                    facing_name.to_lowercase(),
                    Json::String(
                        vm.value_enum_name(&shape)
                            .map_err(|error| format!("{}.getBlockFaceShape enum: {error}", entry.name))?,
                    ),
                );
            }
            states_json.push(json!({
                "meta": meta,
                "stateId": state_id,
                "isFullBlock": is_full_block,
                "isFullCube": is_full_cube,
                "isOpaqueCube": is_opaque_cube,
                "isTranslucent": is_translucent,
                "canProvidePower": can_provide_power,
                "hasComparatorInputOverride": has_comparator,
                "isBlockNormalCube": is_block_normal_cube,
                "isNormalCube": is_normal_cube,
                "causesSuffocation": causes_suffocation,
                "lightOpacity": light_opacity,
                "lightValue": light_value,
                "ambientOcclusionLightValue": ambient_occlusion_light_value,
                "renderType": render_type,
                "pushReaction": push_reaction,
                "offset": offset,
                "faceShapes": Json::Object(face_shapes),
            }));
        }
        total_states += states_json.len();
        blocks_json.push(json!({
            "id": entry.id,
            "name": entry.name,
            "class": class_name,
            "renderLayer": render_layer,
            "stateCount": states_json.len(),
            "states": states_json,
        }));
    }
    Ok(json!({
        "blocks": blocks_json.len(),
        "totalStates": total_states,
        "data": blocks_json,
    }))
}

/// Export `SoundType` constants and the sound type selected by every block.
///
/// In 1.12.2 `Block.getSoundType()` returns one of the 12 static `SoundType`
/// instances (`aty.a`..`aty.l`). Each instance carries a volume, a pitch and
/// five `SoundEvent` references (break, step, place, hit, fall). The block
/// behaviour export only recorded the returned class name, which is always
/// `"aty"`; this table captures the actual instance data so the native
/// runtime can play the same sounds as the Java client.
pub fn export_block_sounds(jar: &Path, registry: &LegacyRegistry) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;

    let sound_event_name = |sound: &Value, field: &str| -> Result<String, String> {
        let event = Vm::field_of(sound, field);
        if matches!(event, Value::Null) {
            return Err(format!("SoundType.{field} missing"));
        }
        // `SoundEvents.register(String)` is stubbed in the VM as a SoundEvent
        // carrying the registry key in a synthetic `field` slot. The real
        // client uses the same key under the `minecraft` namespace.
        if let Value::Object(object) = &event {
            if let Some(Value::Str(key)) = object.borrow().fields.get("field") {
                return Ok(if key.contains(':') {
                    key.clone()
                } else {
                    format!("minecraft:{key}")
                });
            }
        }
        let name = Vm::field_of(&event, "b");
        let key = map_lookup_key(Some(&name));
        key.strip_prefix("res:")
            .map(str::to_string)
            .ok_or_else(|| format!("SoundEvent name is not a resource location: {key}"))
    };
    let sound_key = |break_sound: &str| -> Result<String, String> {
        break_sound
            .strip_prefix("minecraft:block.")
            .and_then(|rest| rest.strip_suffix(".break"))
            .map(str::to_string)
            .ok_or_else(|| format!("unexpected SoundType break sound: {break_sound}"))
    };

    let mut sound_types = Map::new();
    for field in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"] {
        let sound = vm.get_static("aty", field, "Laty;")?;
        let volume = Vm::field_f32(&sound, "m") as f64;
        let pitch = Vm::field_f32(&sound, "n") as f64;
        let break_sound = sound_event_name(&sound, "o")?;
        let step_sound = sound_event_name(&sound, "p")?;
        let place_sound = sound_event_name(&sound, "q")?;
        let hit_sound = sound_event_name(&sound, "r")?;
        let fall_sound = sound_event_name(&sound, "s")?;
        let key = sound_key(&break_sound)?;
        sound_types.insert(
            key.clone(),
            json!({
                "staticField": field,
                "volume": volume,
                "pitch": pitch,
                "breakSound": break_sound,
                "stepSound": step_sound,
                "placeSound": place_sound,
                "hitSound": hit_sound,
                "fallSound": fall_sound,
            }),
        );
    }

    let mut blocks_json = Vec::with_capacity(registry.blocks.len());
    let mut failures = Vec::new();
    for entry in &registry.blocks {
        let Some(block) = vm
            .registered_blocks
            .iter()
            .find(|(id, name, _)| *id == entry.id && name == &entry.name)
            .map(|(_, _, block)| block.clone())
        else {
            failures.push(json!({"name": entry.name, "error": "missing from registration"}));
            continue;
        };
        let class_name = match &block {
            Value::Object(object) => object.borrow().class.clone(),
            _ => {
                failures.push(json!({"name": entry.name, "error": "not an object"}));
                continue;
            }
        };
        let sound = match vm.call_method(&class_name, Some(block), "v", "()Laty;", Vec::new(), 0) {
            Ok(sound) => sound,
            Err(error) => {
                failures.push(json!({"name": entry.name, "error": format!("getSoundType: {error}")}));
                continue;
            }
        };
        let break_sound = match sound_event_name(&sound, "o") {
            Ok(name) => name,
            Err(error) => {
                failures.push(json!({"name": entry.name, "error": error}));
                continue;
            }
        };
        let key = match sound_key(&break_sound) {
            Ok(key) => key,
            Err(error) => {
                failures.push(json!({"name": entry.name, "error": error}));
                continue;
            }
        };
        if !sound_types.contains_key(&key) {
            failures.push(json!({"name": entry.name, "error": format!("unknown sound type {key}")}));
            continue;
        }
        blocks_json.push(json!({
            "id": entry.id,
            "name": entry.name,
            "class": class_name,
            "soundType": key,
        }));
    }

    Ok(json!({
        "count": blocks_json.len(),
        "totalBlocks": registry.blocks.len(),
        "soundTypeCount": sound_types.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "soundTypes": Json::Object(sound_types),
        "data": blocks_json,
    }))
}

pub fn export_tool_rules(jar: &Path, registry: &LegacyRegistry) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;

    let mut tools: Vec<(i32, String, String, Value, Json)> = Vec::new();
    for (id, name, value) in vm.captured_items.clone() {
        let class_name = match &value {
            Value::Object(object) => object.borrow().class.clone(),
            _ => continue,
        };
        let is_tool = vm.class_is_a(&class_name, "ahq")?
            || class_name == "ajy"
            || class_name == "ajl";
        if !is_tool {
            continue;
        }
        let mut material_json = Json::Null;
        let mut material_value = None;
        if let Value::Object(object) = &value {
            for field in object.borrow().fields.values() {
                if let Value::Object(candidate) = field {
                    if candidate.borrow().class == "ain$a" {
                        material_value = Some(field.clone());
                        break;
                    }
                }
            }
        }
        if let Some(material) = material_value {
            let material_class = "ain$a";
            let read_int = |vm: &mut Vm, method: &str| -> Result<i32, String> {
                vm.call_method(material_class, Some(material.clone()), method, "()I", Vec::new(), 0)?
                    .as_int()
                    .ok_or_else(|| format!("{name}: tool material {method}()I did not return int"))
            };
            let read_float = |vm: &mut Vm, method: &str| -> Result<f64, String> {
                match vm.call_method(material_class, Some(material.clone()), method, "()F", Vec::new(), 0)? {
                    Value::Float(number) => Ok(number as f64),
                    Value::Double(number) => Ok(number),
                    other => Err(format!("{name}: tool material {method}()F returned {other:?}")),
                }
            };
            let material_name = vm.value_enum_name(&material)?;
            let max_uses = read_int(&mut vm, "a")?;
            let efficiency = read_float(&mut vm, "b")?;
            let attack_damage = read_float(&mut vm, "c")?;
            let harvest_level = read_int(&mut vm, "d")?;
            let enchantability = read_int(&mut vm, "e")?;
            material_json = json!({
                "name": material_name,
                "maxUses": max_uses,
                "efficiency": efficiency,
                "attackDamage": attack_damage,
                "harvestLevel": harvest_level,
                "enchantability": enchantability,
            });
        }
        tools.push((
            id as i32,
            name.clone(),
            class_name.clone(),
            value,
            json!({
                "id": id as i32,
                "name": name,
                "class": class_name,
                "material": material_json,
            }),
        ));
    }
    tools.sort_by_key(|(id, name, _, _, _)| (*id, name.clone()));
    let tools_json: Vec<Json> = tools.iter().map(|(_, _, _, _, meta)| meta.clone()).collect();

    let mut blocks_json = Vec::with_capacity(registry.blocks.len());
    for entry in &registry.blocks {
        let Some(block) = vm
            .registered_blocks
            .iter()
            .find(|(id, name, _)| *id == entry.id && name == &entry.name)
            .map(|(_, _, block)| block.clone())
        else {
            return Err(format!("block {} ({}) missing from registration", entry.name, entry.id));
        };
        let class_name = match &block {
            Value::Object(object) => object.borrow().class.clone(),
            _ => return Err(format!("block {} is not an object", entry.name)),
        };
        let default_state = Vm::default_state_of(&block)?;
        let mut rules = Map::new();
        for (_, tool_name, tool_class, tool_value, _) in &tools {
            let harvest = vm
                .call_method(
                    tool_class,
                    Some(tool_value.clone()),
                    "a",
                    "(Lawt;)Z",
                    vec![default_state.clone()],
                    0,
                )
                .map_err(|error| format!("{}.{tool_name}.canHarvestBlock: {error}", entry.name))?
                .as_bool()
                .ok_or_else(|| format!("{}.{tool_name}.canHarvestBlock did not return bool", entry.name))?;
            let speed = vm
                .call_method(
                    tool_class,
                    Some(tool_value.clone()),
                    "a",
                    "(Laip;Lawt;)F",
                    vec![Value::Null, default_state.clone()],
                    0,
                )
                .map_err(|error| format!("{}.{tool_name}.getDestroySpeed: {error}", entry.name))?;
            let speed = match speed {
                Value::Float(number) => number as f64,
                Value::Double(number) => number,
                Value::Int(number) => number as f64,
                other => return Err(format!("{}.{tool_name}.getDestroySpeed returned {other:?}", entry.name)),
            };
            rules.insert(tool_name.clone(), json!({"harvest": harvest, "speed": speed}));
        }
        blocks_json.push(json!({
            "id": entry.id as i32,
            "name": entry.name,
            "class": class_name,
            "tools": Json::Object(rules),
        }));
    }
    Ok(json!({
        "blocks": blocks_json.len(),
        "tools": tools_json.len(),
        "rules": blocks_json.len() * tools_json.len(),
        "toolData": tools_json,
        "data": blocks_json,
    }))
}

fn replace_simple_pattern(text: &str, pattern: &str, replacement: &str) -> String {
    if let Some(body) = pattern.strip_prefix("[^").and_then(|value| value.strip_suffix(']')) {
        let mut ranges: Vec<(char, char)> = Vec::new();
        let mut chars = body.chars().peekable();
        while let Some(ch) = chars.next() {
            if chars.peek() == Some(&'-') {
                chars.next();
                if let Some(end) = chars.next() {
                    ranges.push((ch, end));
                    continue;
                }
            }
            ranges.push((ch, ch));
        }
        let mut output = String::new();
        for current in text.chars() {
            let keeps = ranges
                .iter()
                .any(|(start, end)| current >= *start && current <= *end);
            if keeps {
                output.push(current);
            } else {
                output.push_str(replacement);
            }
        }
        return output;
    }
    text.replace(pattern, replacement)
}

pub fn export_item_properties(jar: &Path, registry: &LegacyRegistry) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    if vm.captured_items.len() != registry.items.len() {
        return Err(format!(
            "item registration count mismatch: runtime {} vs registry {}",
            vm.captured_items.len(),
            registry.items.len()
        ));
    }
    let mut items_json = Vec::with_capacity(registry.items.len());
    let mut sorted_items = registry.items.clone();
    sorted_items.sort_by_key(|entry| (entry.id, entry.name.clone()));
    for entry in &sorted_items {
        let Some((_, _, item)) = vm
            .captured_items
            .iter()
            .find(|(id, name, _)| *id == entry.id && name == &entry.name)
            .cloned()
        else {
            return Err(format!("item {} ({}) missing from runtime registration", entry.name, entry.id));
        };
        let class_name = match &item {
            Value::Object(object) => object.borrow().class.clone(),
            _ => return Err(format!("item {} is not an object", entry.name)),
        };
        let max_stack_size = vm.item_getter_i32(&item, &class_name, "j", "k")
            .map_err(|error| format!("{}: {error}", entry.name))?;
        let max_damage = vm.item_getter_i32(&item, &class_name, "l", "o")
            .map_err(|error| format!("{}: {error}", entry.name))?;
        let has_subtypes = vm.item_getter_bool(&item, &class_name, "k", "m")
            .map_err(|error| format!("{}: {error}", entry.name))?;
        let damageable = vm.item_method_bool(&item, &class_name, "m")
            .map_err(|error| format!("{}: {error}", entry.name))?;
        let unlocalized_name = vm.item_getter_string(&item, &class_name, "a")
            .map_err(|error| format!("{}: {error}", entry.name))?;
        let creative_tab = vm.item_creative_tab(&item, &class_name)
            .map_err(|error| format!("{}: {error}", entry.name))?;
        let mut obj = Map::new();
        obj.insert("id".to_string(), Json::Number(serde_json::Number::from(entry.id)));
        obj.insert("name".to_string(), Json::String(entry.name.clone()));
        obj.insert("class".to_string(), Json::String(class_name));
        obj.insert("maxStackSize".to_string(), Json::Number(serde_json::Number::from(max_stack_size)));
        obj.insert("maxDamage".to_string(), Json::Number(serde_json::Number::from(max_damage)));
        obj.insert("hasSubtypes".to_string(), Json::Bool(has_subtypes));
        obj.insert("damageable".to_string(), Json::Bool(damageable));
        obj.insert("unlocalizedName".to_string(), Json::String(unlocalized_name));
        obj.insert(
            "creativeTab".to_string(),
            creative_tab.map(Json::String).unwrap_or(Json::Null),
        );
        items_json.push(Json::Object(obj));
    }
    Ok(json!({
        "items": items_json.len(),
        "data": items_json,
    }))
}

pub fn export_smelting_recipes(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    let instance = vm.get_static("akp", "a", "Lakp;")
        .map_err(|error| format!("FurnaceRecipes.instance: {error}"))?;
    if matches!(instance, Value::Null) {
        return Err("FurnaceRecipes.instance returned null".into());
    }
    let mut rows = vm.captured_smelting.clone();
    // FurnaceRecipes stores recipes in a map keyed by input item+metadata;
    // later registrations of the same input replace earlier ones.
    let mut by_input: std::collections::BTreeMap<(String, i32), (String, i32, i32, f32)> = std::collections::BTreeMap::new();
    for (input, input_meta, output, output_meta, count, experience) in rows.drain(..) {
        by_input.insert((input, input_meta), (output, output_meta, count, experience));
    }
    rows = by_input.into_iter().map(|((input, input_meta), (output, output_meta, count, experience))| (input, input_meta, output, output_meta, count, experience)).collect();
    let data: Vec<Json> = rows
        .iter()
        .map(|(input, input_meta, output, output_meta, count, experience)| json!({
            "input": {"item": input, "data": input_meta},
            "output": {"item": output, "data": output_meta, "count": count},
            "experience": experience,
        }))
        .collect();
    Ok(json!({
        "recipes": data.len(),
        "data": data,
    }))
}

pub fn export_entity_registry(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    let class = vm.classes.load("vi")?;
    let method = class
        .methods
        .iter()
        .find(|method| method.name == "c" && method.descriptor == "()V")
        .cloned()
        .ok_or_else(|| "EntityList.registerEntities (vi.c()V) not found".to_string())?;
    vm.exec_method(class, &method, None, Vec::new(), 0)?;
    let mut entities = vm.captured_entities.clone();
    entities.sort_by_key(|(id, name, _, _)| (*id, name.clone()));
    let mut eggs = vm.captured_spawn_eggs.clone();
    eggs.sort_by(|left, right| left.0.cmp(&right.0));
    let entity_json: Vec<Json> = entities
        .iter()
        .map(|(id, name, class_name, mcp_name)| {
            json!({
                "id": id,
                "name": name,
                "class": class_name,
                "mcpName": mcp_name,
            })
        })
        .collect();
    let egg_json: Vec<Json> = eggs
        .iter()
        .map(|(name, primary, secondary)| {
            json!({
                "entity": name,
                "primaryColor": primary,
                "secondaryColor": secondary,
            })
        })
        .collect();
    Ok(json!({
        "entities": entity_json.len(),
        "spawnEggs": egg_json.len(),
        "data": entity_json,
        "spawnEggData": egg_json,
    }))
}

fn find_named_object(value: &Value, list: &[(u16, String, Value)], label: &str) -> Option<String> {
    let Value::Object(target) = value else { return None; };
    list.iter()
        .find(|(_, _, candidate)| matches!(candidate, Value::Object(object) if Rc::ptr_eq(object, target)))
        .map(|(_, name, _)| name.clone())
        .or_else(|| Some(format!("<{label}:{}>", target.borrow().class)))
}

fn call_f32(vm: &mut Vm, class_name: &str, receiver: Value, name: &str, descriptor: &str, args: Vec<Value>) -> Result<f64, String> {
    match vm.call_method(class_name, Some(receiver), name, descriptor, args, 0)? {
        Value::Float(number) => Ok(number as f64),
        Value::Double(number) => Ok(number),
        Value::Int(number) => Ok(number as f64),
        other => Err(format!("{class_name}.{name} returned {other:?}")),
    }
}

fn call_i32(vm: &mut Vm, class_name: &str, receiver: Value, name: &str, descriptor: &str, args: Vec<Value>) -> Result<i32, String> {
    vm.call_method(class_name, Some(receiver), name, descriptor, args, 0)?
        .as_int()
        .ok_or_else(|| format!("{class_name}.{name} did not return int"))
}

fn call_bool(vm: &mut Vm, class_name: &str, receiver: Value, name: &str, descriptor: &str, args: Vec<Value>) -> Result<bool, String> {
    vm.call_method(class_name, Some(receiver), name, descriptor, args, 0)?
        .as_bool()
        .ok_or_else(|| format!("{class_name}.{name} did not return bool"))
}

fn record_sound_key(value: &Value) -> Option<String> {
    let Value::Object(object) = value else { return None; };
    let borrowed = object.borrow();
    for key in ["field", "value", "a", "qe.a"] {
        if let Some(Value::Str(text)) = borrowed.fields.get(key) {
            return Some(text.clone());
        }
    }
    if let Some(Value::Object(location)) = borrowed.fields.get("qe.a") {
        for key in ["path", "value", "a", "b"] {
            if let Some(Value::Str(text)) = location.borrow().fields.get(key) {
                return Some(text.clone());
            }
        }
    }
    None
}

pub fn export_item_semantics(jar: &Path, registry: &LegacyRegistry) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;

    let mut fish_types_json = Vec::new();
    if vm.classes.load("aig$a").is_ok() {
        let fish_constants = vm.enum_constants("aig$a")?;
        for (_field_name, fish) in fish_constants {
            let class_name = "aig$a";
            let metadata = call_i32(&mut vm, class_name, fish.clone(), "a", "()I", Vec::new())?;
            let translation_key = vm
                .call_method(class_name, Some(fish.clone()), "b", "()Ljava/lang/String;", Vec::new(), 0)?
                .as_string()
                .unwrap_or_default();
            let uncooked_heal = call_i32(&mut vm, class_name, fish.clone(), "c", "()I", Vec::new())?;
            let uncooked_saturation = call_f32(&mut vm, class_name, fish.clone(), "d", "()F", Vec::new())?;
            let cooked_heal = call_i32(&mut vm, class_name, fish.clone(), "e", "()I", Vec::new())?;
            let cooked_saturation = call_f32(&mut vm, class_name, fish.clone(), "f", "()F", Vec::new())?;
            let can_cook = call_bool(&mut vm, class_name, fish.clone(), "g", "()Z", Vec::new())?;
            let enum_name = vm.value_enum_name(&fish)?;
            fish_types_json.push(json!({
                "field": enum_name,
                "metadata": metadata,
                "translationKey": translation_key,
                "uncookedHeal": uncooked_heal,
                "uncookedSaturation": uncooked_saturation,
                "cookedHeal": cooked_heal,
                "cookedSaturation": cooked_saturation,
                "canCook": can_cook,
            }));
        }
        fish_types_json.sort_by_key(|row| row["metadata"].as_i64().unwrap_or(0));
    }

    let mut sorted_items = registry.items.clone();
    sorted_items.sort_by_key(|entry| (entry.id, entry.name.clone()));
    let mut items_json = Vec::with_capacity(sorted_items.len());
    for entry in &sorted_items {
        let Some((_, _, item)) = vm
            .captured_items
            .iter()
            .find(|(id, name, _)| *id == entry.id && name == &entry.name)
            .cloned()
        else {
            return Err(format!("item {} ({}) missing from runtime registration", entry.name, entry.id));
        };
        let class_name = match &item {
            Value::Object(object) => object.borrow().class.clone(),
            _ => return Err(format!("item {} is not an object", entry.name)),
        };
        let mut obj = Map::new();
        obj.insert("id".to_string(), Json::Number(serde_json::Number::from(entry.id)));
        obj.insert("name".to_string(), Json::String(entry.name.clone()));
        obj.insert("class".to_string(), Json::String(class_name.clone()));

        let block_name = if vm.class_is_a(&class_name, "ahb")? {
            let block = vm.call_method(&class_name, Some(item.clone()), "d", "()Laow;", Vec::new(), 0)
                .map_err(|error| format!("{}.getBlock: {error}", entry.name))?;
            find_named_object(&block, &vm.registered_blocks, "block")
        } else {
            None
        };
        obj.insert("block".to_string(), block_name.map(Json::String).unwrap_or(Json::Null));

        let enchantability = call_i32(&mut vm, &class_name, item.clone(), "c", "()I", Vec::new())
            .map_err(|error| format!("{}.getItemEnchantability: {error}", entry.name))?;
        obj.insert("enchantability".to_string(), Json::Number(serde_json::Number::from(enchantability)));
        let is_map = call_bool(&mut vm, &class_name, item.clone(), "f", "()Z", Vec::new())
            .map_err(|error| format!("{}.isMap: {error}", entry.name))?;
        obj.insert("isMap".to_string(), Json::Bool(is_map));
        let is_full_3d = call_bool(&mut vm, &class_name, item.clone(), "D_", "()Z", Vec::new())
            .map_err(|error| format!("{}.isFull3D: {error}", entry.name))?;
        obj.insert("isFull3D".to_string(), Json::Bool(is_full_3d));
        let rotate = call_bool(&mut vm, &class_name, item.clone(), "F_", "()Z", Vec::new())
            .map_err(|error| format!("{}.shouldRotateAroundWhenRendering: {error}", entry.name))?;
        obj.insert("shouldRotateAroundWhenRendering".to_string(), Json::Bool(rotate));

        let has_container = call_bool(&mut vm, &class_name, item.clone(), "r", "()Z", Vec::new())
            .map_err(|error| format!("{}.hasContainerItem: {error}", entry.name))?;
        let container_item = if has_container {
            let container = vm.call_method(&class_name, Some(item.clone()), "q", "()Lain;", Vec::new(), 0)
                .map_err(|error| format!("{}.getContainerItem: {error}", entry.name))?;
            find_named_object(&container, &vm.captured_items, "item")
        } else {
            None
        };
        obj.insert("hasContainerItem".to_string(), Json::Bool(has_container));
        obj.insert("containerItem".to_string(), container_item.map(Json::String).unwrap_or(Json::Null));

        let food = if vm.class_is_a(&class_name, "aij")? {
            let mut food_obj = Map::new();
            if class_name == "aig" {
                let cooked = Vm::declared_field(&item, "aig", "b")
                    .ok()
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false);
                food_obj.insert("kind".to_string(), Json::String("fish".to_string()));
                food_obj.insert("cooked".to_string(), Json::Bool(cooked));
            } else {
                let heal = call_i32(&mut vm, &class_name, item.clone(), "h", "(Laip;)I", vec![Value::Null])
                    .map_err(|error| format!("{}.getHealAmount: {error}", entry.name))?;
                let saturation = call_f32(&mut vm, &class_name, item.clone(), "i", "(Laip;)F", vec![Value::Null])
                    .map_err(|error| format!("{}.getSaturationModifier: {error}", entry.name))?;
                let wolf_food = call_bool(&mut vm, &class_name, item.clone(), "g", "()Z", Vec::new())
                    .map_err(|error| format!("{}.isWolfsFavoriteMeat: {error}", entry.name))?;
                let always_edible = Vm::declared_field(&item, "aij", "e")
                    .ok()
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false);
                food_obj.insert("kind".to_string(), Json::String("food".to_string()));
                food_obj.insert("heal".to_string(), Json::Number(serde_json::Number::from(heal)));
                food_obj.insert("saturation".to_string(), serde_json::Number::from_f64(saturation).map(Json::Number).unwrap_or(Json::Null));
                food_obj.insert("wolfFood".to_string(), Json::Bool(wolf_food));
                food_obj.insert("alwaysEdible".to_string(), Json::Bool(always_edible));
            }
            Json::Object(food_obj)
        } else {
            Json::Null
        };
        obj.insert("food".to_string(), food);

        let armor = if vm.class_is_a(&class_name, "agv")? {
            let material = vm.call_method(&class_name, Some(item.clone()), "d", "()Lagv$a;", Vec::new(), 0)
                .map_err(|error| format!("{}.getArmorMaterial: {error}", entry.name))?;
            let material_class = match &material {
                Value::Object(object) => object.borrow().class.clone(),
                _ => "agv$a".to_string(),
            };
            let material_name = vm.value_enum_name(&material)?;
            let slot = vm.call_method(&class_name, Some(item.clone()), "E_", "()Lvl;", Vec::new(), 0)
                .map_err(|error| format!("{}.getEquipmentSlot: {error}", entry.name))?;
            let slot_name = vm.value_enum_name(&slot)?;
            let damage_reduction = call_i32(&mut vm, &material_class, material.clone(), "b", "(Lvl;)I", vec![slot.clone()])
                .map_err(|error| format!("{}.armor.damageReduction: {error}", entry.name))?;
            let durability_factor = call_i32(&mut vm, &material_class, material.clone(), "a", "(Lvl;)I", vec![slot.clone()])
                .map_err(|error| format!("{}.armor.durabilityFactor: {error}", entry.name))?;
            let armor_enchantability = call_i32(&mut vm, &material_class, material.clone(), "a", "()I", Vec::new())
                .map_err(|error| format!("{}.armor.enchantability: {error}", entry.name))?;
            let toughness = call_f32(&mut vm, &material_class, material.clone(), "e", "()F", Vec::new())
                .map_err(|error| format!("{}.armor.toughness: {error}", entry.name))?;
            let material_display = vm
                .call_method(&material_class, Some(material.clone()), "d", "()Ljava/lang/String;", Vec::new(), 0)
                .ok()
                .and_then(|value| value.as_string());
            let repair = vm.call_method(&material_class, Some(material.clone()), "c", "()Lain;", Vec::new(), 0)
                .map_err(|error| format!("{}.armor.repairItem: {error}", entry.name))?;
            let repair_name = find_named_object(&repair, &vm.captured_items, "item");
            json!({
                "material": material_name,
                "materialName": material_display,
                "slot": slot_name,
                "damageReduction": damage_reduction,
                "durabilityFactor": durability_factor,
                "enchantability": armor_enchantability,
                "toughness": toughness,
                "repairItem": repair_name,
            })
        } else {
            Json::Null
        };
        obj.insert("armor".to_string(), armor);

        let sword = if class_name == "ajy" {
            let attack_damage = call_f32(&mut vm, &class_name, item.clone(), "g", "()F", Vec::new())
                .map_err(|error| format!("{}.sword.attackDamage: {error}", entry.name))?;
            let tool_material = vm
                .call_method(&class_name, Some(item.clone()), "h", "()Ljava/lang/String;", Vec::new(), 0)
                .ok()
                .and_then(|value| value.as_string());
            json!({"attackDamage": attack_damage, "toolMaterial": tool_material})
        } else {
            Json::Null
        };
        obj.insert("sword".to_string(), sword);

        let record = if vm.class_is_a(&class_name, "ajf")? {
            let sound = vm.call_method(&class_name, Some(item.clone()), "h", "()Lqe;", Vec::new(), 0)
                .map_err(|error| format!("{}.getSound: {error}", entry.name))?;
            let record_name = Vm::declared_field(&item, "ajf", "c")
                .ok()
                .and_then(|value| value.as_string());
            json!({"sound": record_sound_key(&sound), "recordName": record_name})
        } else {
            Json::Null
        };
        obj.insert("record".to_string(), record);

        items_json.push(Json::Object(obj));
    }
    Ok(json!({
        "items": items_json.len(),
        "fishTypes": fish_types_json.len(),
        "fishTypeData": fish_types_json,
        "data": items_json,
    }))
}


pub fn export_biomes(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.call_method("anh", None, "q", "()V", Vec::new(), 0)?;
    let mut data = Vec::new();
    for id in 0..256i32 {
        let biome = match vm.call_method("anh", None, "a", "(I)Lanh;", vec![Value::Int(id)], 0) {
            Ok(Value::Null) => continue,
            Ok(value) => value,
            Err(error) => return Err(format!("Biome.getBiome({id}): {error}")),
        };
        if !matches!(biome, Value::Object(_)) {
            continue;
        }
        let name = vm.call_method("anh", Some(biome.clone()), "l", "()Ljava/lang/String;", Vec::new(), 0)?
            .as_string().ok_or_else(|| format!("biome {id} name is not string"))?;
        let temp = call_f32(&mut vm, "anh", biome.clone(), "f", "()F", Vec::new())?;
        let rainfall = call_f32(&mut vm, "anh", biome.clone(), "n", "()F", Vec::new())?;
        let base_height = call_f32(&mut vm, "anh", biome.clone(), "m", "()F", Vec::new())?;
        let height_variation = call_f32(&mut vm, "anh", biome.clone(), "k", "()F", Vec::new())?;
        let water_color = call_i32(&mut vm, "anh", biome.clone(), "o", "()I", Vec::new())?;
        let temp_category_value = vm.call_method("anh", Some(biome.clone()), "h", "()Lanh$b;", Vec::new(), 0)?;
        let temp_category = match temp_category_value {
            Value::Object(object) => object
                .borrow()
                .fields
                .get("java/lang/Enum.name")
                .and_then(Value::as_string)
                .unwrap_or_default(),
            other => other.as_string().unwrap_or_default(),
        };
        data.push(json!({
            "id": id,
            "name": name,
            "temperature": temp,
            "rainfall": rainfall,
            "baseHeight": base_height,
            "heightVariation": height_variation,
            "waterColor": water_color,
            "tempCategory": temp_category,
        }));
    }
    Ok(json!({
        "biomes": data.len(),
        "data": data,
    }))
}

/// Export biome terrain generation inputs: surface/filler block states and
/// climate flags for all vanilla biomes.
///
/// `biomes.json` holds the scalar climate/height values; worldgen also needs
/// the exact top/filler block states and the snow/rain/humidity flags used by
/// chunk decoration, grass spawning and weather.
pub fn export_biome_generation(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.call_method("anh", None, "q", "()V", Vec::new(), 0)?;

    let mut data = Vec::new();
    let mut failures = Vec::new();
    for id in 0..256i32 {
        let biome = match vm.call_method("anh", None, "a", "(I)Lanh;", vec![Value::Int(id)], 0) {
            Ok(Value::Null) => continue,
            Ok(value) => value,
            Err(error) => return Err(format!("Biome.getBiome({id}): {error}")),
        };
        if !matches!(biome, Value::Object(_)) {
            continue;
        }
        let class_name = match &biome {
            Value::Object(object) => object.borrow().class.clone(),
            _ => continue,
        };
        let name = vm
            .call_method(&class_name, Some(biome.clone()), "l", "()Ljava/lang/String;", Vec::new(), 0)?
            .as_string()
            .ok_or_else(|| format!("biome {id} name is not string"))?;
        let mut state_fields = |field: &str, label: &str| -> Result<(String, i32), String> {
            let state = Vm::field_of(&biome, field);
            let block_value = match &state {
                Value::State(state_obj) => state_obj
                    .block_object
                    .clone()
                    .ok_or_else(|| format!("{name}.{label}: block state has no block object ({})", state_obj.block))?,
                _ => return Err(format!("{name}.{label}: field {field} is not a block state")),
            };
            let block_name = vm
                .registered_blocks
                .iter()
                .find_map(|(_, candidate_name, candidate)| match (candidate, &block_value) {
                    (Value::Object(left), Value::Object(right)) if Rc::ptr_eq(left, right) => Some(candidate_name.clone()),
                    _ => None,
                })
                .ok_or_else(|| format!("{name}.{label}: block state block is not registered"))?;
            let block_class = match &block_value {
                Value::Object(object) => object.borrow().class.clone(),
                _ => return Err(format!("{name}.{label}: block state has no block object")),
            };
            let meta = vm
                .call_method(&block_class, Some(block_value), "e", "(Lawt;)I", vec![state], 0)
                .map_err(|error| format!("{name}.{label}.meta: {error}"))?
                .as_int()
                .ok_or_else(|| format!("{name}.{label}.meta did not return int"))?;
            Ok((block_name, meta))
        };
        let (top_block, top_meta) = match state_fields("q", "topBlock") {
            Ok(value) => value,
            Err(error) => {
                failures.push(error);
                continue;
            }
        };
        let (filler_block, filler_meta) = match state_fields("r", "fillerBlock") {
            Ok(value) => value,
            Err(error) => {
                failures.push(error);
                continue;
            }
        };
        let enable_snow = call_bool(&mut vm, &class_name, biome.clone(), "c", "()Z", Vec::new())?;
        let can_rain = call_bool(&mut vm, &class_name, biome.clone(), "d", "()Z", Vec::new())?;
        let high_humidity = call_bool(&mut vm, &class_name, biome.clone(), "e", "()Z", Vec::new())?;
        let decorator = vm
            .call_method(&class_name, Some(biome.clone()), "a", "()Lank;", Vec::new(), 0)
            .map_err(|error| format!("{name}.createBiomeDecorator: {error}"))?;
        let decorator_class = match &decorator {
            Value::Object(object) => object.borrow().class.clone(),
            _ => String::new(),
        };
        data.push(json!({
            "id": id,
            "name": name,
            "class": class_name,
            "decoratorClass": decorator_class,
            "topBlock": top_block,
            "topMeta": top_meta,
            "fillerBlock": filler_block,
            "fillerMeta": filler_meta,
            "enableSnow": enable_snow,
            "canRain": can_rain,
            "highHumidity": high_humidity,
        }));
    }
    Ok(json!({
        "biomes": data.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": data,
    }))
}

#[cfg(test)]
mod chunk_generator_settings_tests {
    use super::*;
    #[test]
    fn chunk_generator_settings_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_chunk_generator_settings(Path::new(&jar_path)).expect("chunk generator settings");
        assert_eq!(data["fieldCount"], 79);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let settings = data["settings"].as_object().expect("settings");
        assert_eq!(settings.len(), 79);
        assert_eq!(data["preset"], "default");
        let float = |key: &str| settings[key].as_f64().unwrap_or(f64::NAN);
        let int = |key: &str| settings[key].as_i64().unwrap_or(i64::MIN);
        let boolean = |key: &str| settings[key].as_bool().unwrap_or(false);
        assert!((float("coordinateScale") - 684.412).abs() < 1e-4);
        assert!((float("heightScale") - 684.412).abs() < 1e-4);
        assert!((float("baseSize") - 8.5).abs() < 1e-4);
        assert_eq!(int("seaLevel"), 63);
        assert_eq!(int("dungeonChance"), 8);
        assert_eq!(int("biomeSize"), 4);
        assert_eq!(int("riverSize"), 4);
        assert_eq!(int("dirtSize"), 33);
        assert_eq!(int("dirtCount"), 10);
        assert_eq!(int("coalSize"), 17);
        assert_eq!(int("coalCount"), 20);
        assert_eq!(int("ironSize"), 9);
        assert_eq!(int("ironCount"), 20);
        assert_eq!(int("goldCount"), 2);
        assert_eq!(int("redstoneCount"), 8);
        assert_eq!(int("diamondCount"), 1);
        assert_eq!(int("lapisCount"), 1);
        assert_eq!(int("lapisCenterHeight"), 16);
        assert_eq!(int("lapisSpread"), 16);
        assert_eq!(boolean("useCaves"), true);
        assert_eq!(boolean("useStrongholds"), true);
        assert_eq!(boolean("useVillages"), true);
        assert_eq!(boolean("useLavaOceans"), false);
        assert_eq!(int("fixedBiome"), -1);

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_CHUNK_GENERATOR_SETTINGS") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read chunk generator settings oracle");
        let expected: Vec<String> = text.lines().filter(|line| !line.is_empty()).map(str::to_string).collect();
        assert_eq!(expected.len(), 79, "chunk generator settings oracle line count");
        for line in expected {
            let parts: Vec<&str> = line.split('|').collect();
            assert_eq!(parts.len(), 4, "bad oracle line {line}");
            assert_eq!(parts[0], "OK");
            assert_eq!(parts[1], "SETTING");
            let key = parts[2];
            let want = parts[3];
            let got = settings.get(key).unwrap_or_else(|| panic!("missing setting {key}"));
            match got {
                Json::Bool(value) => assert_eq!(*value, want.parse::<bool>().unwrap(), "{key}"),
                Json::Number(_) => {
                    if let Some(got_int) = got.as_i64() {
                        let want_int: i64 = want.parse().unwrap();
                        assert_eq!(got_int, want_int, "{key}");
                    } else {
                        let want_value: f64 = want.parse().unwrap();
                        let got_value = got.as_f64().unwrap();
                        assert!((got_value - want_value).abs() < 1e-4, "{key}: got {got_value}, want {want_value}");
                    }
                }
                other => panic!("unexpected JSON type for {key}: {other:?}"),
            }
        }
    }
}

#[cfg(test)]
mod biome_decorator_tests {
    use super::*;
    #[test]
    fn biome_decorators_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_biome_decorators(Path::new(&jar_path)).expect("biome decorators");
        assert_eq!(data["biomes"], 62);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("biome decorator rows");
        assert_eq!(rows.len(), 62);
        let row = |id: i64| rows.iter().find(|row| row["id"] == id).unwrap_or_else(|| panic!("missing biome {id}"));
        let ocean = row(0);
        assert_eq!(ocean["name"], "Ocean");
        assert_eq!(ocean["decoratorClass"], "ank");
        assert_eq!(ocean["waterlilyPerChunk"], 0);
        assert_eq!(ocean["flowersPerChunk"], 2);
        assert_eq!(ocean["grassPerChunk"], 1);
        assert_eq!(ocean["sandPerChunk"], 3);
        assert_eq!(ocean["clayPerChunk"], 1);
        assert_eq!(ocean["generateLakes"], true);
        let plains = row(1);
        assert_eq!(plains["name"], "Plains");
        assert_eq!(plains["flowersPerChunk"], 4);
        assert_eq!(plains["grassPerChunk"], 10);
        let mesa = row(37);
        assert_eq!(mesa["decoratorClass"], "anw$a");
        assert_eq!(mesa["treesPerChunk"], -999);
        assert_eq!(mesa["deadBushPerChunk"], 20);
        assert_eq!(mesa["reedsPerChunk"], 3);
        assert_eq!(mesa["cactiPerChunk"], 5);
        let mut ids: Vec<i64> = rows.iter().map(|row| row["id"].as_i64().unwrap()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 62, "biome decorator ids are unique");

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_BIOME_DECORATORS") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read biome decorator oracle");
        let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(lines.len(), 62, "biome decorator oracle line count");
        let labels = [
            "waterlilyPerChunk", "treesPerChunk", "extraTreeChance", "flowersPerChunk",
            "grassPerChunk", "deadBushPerChunk", "mushroomsPerChunk", "reedsPerChunk",
            "cactiPerChunk", "gravelPerChunk", "sandPerChunk", "clayPerChunk",
            "bigMushroomsPerChunk", "generateLakes",
        ];
        for line in lines {
            let parts: Vec<&str> = line.split('|').collect();
            assert_eq!(parts.len(), 18, "bad oracle line {line}");
            assert_eq!(parts[0], "OK");
            assert_eq!(parts[1], "DECORATOR");
            let id: i64 = parts[2].parse().unwrap();
            let got = row(id);
            assert_eq!(got["decoratorClass"].as_str(), Some(parts[3]), "biome {id} decorator class");
            for (index, label) in labels.iter().enumerate() {
                let want = parts[4 + index];
                let value = &got[*label];
                match value {
                    Json::Bool(flag) => assert_eq!(*flag, want.parse::<bool>().unwrap(), "biome {id} {label}"),
                    Json::Number(_) => {
                        if let Some(got_int) = value.as_i64() {
                            assert_eq!(got_int, want.parse::<i64>().unwrap(), "biome {id} {label}");
                        } else {
                            let want_value: f64 = want.parse().unwrap();
                            let got_value = value.as_f64().unwrap();
                            assert!((got_value - want_value).abs() < 1e-4, "biome {id} {label}: got {got_value}, want {want_value}");
                        }
                    }
                    other => panic!("biome {id} {label}: unexpected JSON {other:?}"),
                }
            }
        }
    }
}

#[cfg(test)]
mod structure_generation_tests {
    use super::*;
    #[test]
    fn structure_generation_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_structure_generation(Path::new(&jar_path)).expect("structure generation");
        assert_eq!(data["generators"], 7, "data: {}", data);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("structure rows");
        let row = |name: &str| rows.iter().find(|row| row["name"] == name).unwrap_or_else(|| panic!("missing generator {name}"));
        assert_eq!(row("stronghold")["class"], "bbs");
        assert_eq!(row("stronghold")["distance"], 32.0);
        assert_eq!(row("stronghold")["count"], 3);
        assert_eq!(row("village")["distance"], 32);
        assert_eq!(row("village")["separation"], 8);
        assert!((row("mineshaft")["chance"].as_f64().unwrap() - 0.004).abs() < 1e-9);
        assert_eq!(row("ocean_monument")["separation"], 5);
        assert_eq!(row("woodland_mansion")["distance"], 80);
        assert_eq!(row("woodland_mansion")["separation"], 20);
        for row in rows {
            assert_eq!(row["range"], 8, "{row}");
        }
        let names = |value: &Json| -> Vec<String> {
            value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_string()).collect()
        };
        assert_eq!(row("stronghold")["allowedBiomes"].as_array().unwrap().len(), 52);
        assert!(names(&row("stronghold")["allowedBiomes"]).iter().any(|name| name == "Plains"));
        assert_eq!(names(&row("village")["spawnBiomes"]), vec!["Plains", "Desert", "Savanna", "Taiga"]);
        assert_eq!(row("scattered_feature")["spawnBiomes"].as_array().unwrap().len(), 7);
        assert!(names(&row("scattered_feature")["spawnBiomes"]).iter().any(|name| name == "Ice Plains"));
        assert_eq!(names(&row("ocean_monument")["spawnBiomes"]), vec!["Ocean", "Deep Ocean", "River", "FrozenOcean", "FrozenRiver"]);
        assert_eq!(names(&row("ocean_monument")["deepOceanBiomes"]), vec!["Deep Ocean"]);

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_STRUCTURE_GENERATION") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read structure generation oracle");
        let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(lines.len(), 7, "structure oracle line count");
        for line in lines {
            let parts: Vec<&str> = line.split('|').collect();
            assert_eq!(parts[0], "OK");
            assert_eq!(parts[1], "STRUCTURE");
            let name = parts[2];
            let got = row(name);
            assert_eq!(got["class"].as_str(), Some(parts[3]), "{name} class");
            for item in &parts[4..] {
                let (key, want) = item.split_once('=').unwrap_or_else(|| panic!("bad field {item}"));
                let value = &got[key];
                match value {
                    Json::Number(_) => {
                        if let Some(got_int) = value.as_i64() {
                            assert_eq!(got_int, want.parse::<i64>().unwrap(), "{name} {key}");
                        } else {
                            let want_value: f64 = want.parse().unwrap();
                            let got_value = value.as_f64().unwrap();
                            assert!((got_value - want_value).abs() < 1e-9, "{name} {key}: got {got_value}, want {want_value}");
                        }
                    }
                    Json::Array(items) => {
                        let got_names: Vec<&str> = items.iter().map(|item| item.as_str().unwrap()).collect();
                        assert_eq!(got_names.join(","), want, "{name} {key}");
                    }
                    other => panic!("{name} {key}: unexpected JSON {other:?}"),
                }
            }
        }
    }
}

#[cfg(test)]
mod biome_feature_selection_tests {
    use super::*;
    #[test]
    fn biome_feature_selection_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_biome_feature_selection(Path::new(&jar_path)).expect("biome feature selection");
        assert_eq!(data["sampleSeeds"], 64);
        assert_eq!(data["flowerTypeCount"], 10, "data: {}", data);
        assert_eq!(data["biomes"], 62, "data: {}", data);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let flowers = data["flowerTypes"].as_array().expect("flower types");
        assert_eq!(flowers.len(), 10);
        let dandelion = flowers.iter().find(|row| row["name"] == "DANDELION").expect("dandelion");
        assert_eq!(dandelion["color"], "YELLOW");
        assert_eq!(dandelion["block"], "yellow_flower");
        assert_eq!(dandelion["meta"], 0);
        let poppy = flowers.iter().find(|row| row["name"] == "POPPY").expect("poppy");
        assert_eq!(poppy["color"], "RED");
        assert_eq!(poppy["block"], "red_flower");
        assert_eq!(poppy["meta"], 0);
        let oxeye = flowers.iter().find(|row| row["name"] == "OXEYE_DAISY").expect("oxeye");
        assert_eq!(oxeye["block"], "red_flower");
        assert_eq!(oxeye["meta"], 8);

        let rows = data["data"].as_array().expect("biome feature rows");
        assert_eq!(rows.len(), 62);
        let row = |id: i64| rows.iter().find(|row| row["id"] == id).unwrap_or_else(|| panic!("missing biome {id}"));
        let list = |value: &Json| -> Vec<String> {
            value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_string()).collect()
        };
        assert_eq!(row(0)["name"], "Ocean");
        assert_eq!(list(&row(0)["treeGenerators"]), vec!["azh", "bax"]);
        assert_eq!(list(&row(0)["grassGenerators"]), vec!["baw"]);
        assert_eq!(list(&row(0)["flowerTypes"]), vec!["DANDELION", "POPPY"]);
        let plains = row(1);
        assert_eq!(plains["name"], "Plains");
        assert_eq!(list(&plains["flowerTypes"]), vec!["DANDELION", "HOUSTONIA", "OXEYE_DAISY", "POPPY"]);
        let taiga = row(5);
        assert_eq!(taiga["name"], "Taiga");
        assert_eq!(list(&taiga["treeGenerators"]), vec!["bam", "bau"]);
        let swamp = row(6);
        assert_eq!(swamp["name"], "Swampland");
        assert_eq!(list(&swamp["treeGenerators"]), vec!["bav"]);
        assert_eq!(list(&swamp["flowerTypes"]), vec!["BLUE_ORCHID"]);

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_BIOME_FEATURE_SELECTION") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read biome feature selection oracle");
        let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(lines.len(), 72, "feature oracle line count");
        for line in lines {
            let parts: Vec<&str> = line.split('|').collect();
            assert_eq!(parts[0], "OK");
            match parts[1] {
                "FLOWER" => {
                    assert_eq!(parts.len(), 6, "bad flower oracle {line}");
                    let name = parts[2];
                    let got = flowers.iter().find(|row| row["name"] == name).unwrap_or_else(|| panic!("missing flower {name}"));
                    assert_eq!(got["color"].as_str(), Some(parts[3]), "flower {name} color");
                    assert_eq!(got["block"].as_str(), Some(parts[4]), "flower {name} block");
                    assert_eq!(got["meta"].as_i64(), Some(parts[5].parse().unwrap()), "flower {name} meta");
                }
                "FEATURES" => {
                    assert_eq!(parts.len(), 6, "bad feature oracle {line}");
                    let id: i64 = parts[2].parse().unwrap();
                    let got = row(id);
                    assert_eq!(list(&got["treeGenerators"]).join(","), parts[3], "biome {id} trees");
                    assert_eq!(list(&got["grassGenerators"]).join(","), parts[4], "biome {id} grass");
                    assert_eq!(list(&got["flowerTypes"]).join(","), parts[5], "biome {id} flowers");
                }
                other => panic!("unexpected oracle kind {other}"),
            }
        }
    }
}

#[cfg(test)]
mod biome_generator_template_tests {
    use super::*;
    #[test]
    fn biome_generator_templates_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_biome_generator_templates(Path::new(&jar_path)).expect("biome generator templates");
        assert_eq!(data["sampleSeeds"], 64);
        assert_eq!(data["templates"], 22, "data: {}", data);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("template rows");
        assert_eq!(rows.len(), 22);
        let names = |row: &Json| -> Vec<String> {
            row["biomes"].as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_string()).collect()
        };
        let field_state = |row: &Json, key: &str| -> Option<(String, i64)> {
            row["fields"].as_array().and_then(|fields| fields.iter().find(|field| {
                format!("{}.{}:{}", field["owner"].as_str().unwrap(), field["name"].as_str().unwrap(), field["type"].as_str().unwrap()) == key
            })).map(|field| (field["block"].as_str().unwrap().to_string(), field["meta"].as_i64().unwrap()))
        };
        let field_int = |row: &Json, key: &str| -> Option<i64> {
            row["fields"].as_array().and_then(|fields| fields.iter().find(|field| {
                format!("{}.{}:{}", field["owner"].as_str().unwrap(), field["name"].as_str().unwrap(), field["type"].as_str().unwrap()) == key
            })).and_then(|field| field["value"].as_i64())
        };
        let field_bool = |row: &Json, key: &str| -> Option<bool> {
            row["fields"].as_array().and_then(|fields| fields.iter().find(|field| {
                format!("{}.{}:{}", field["owner"].as_str().unwrap(), field["name"].as_str().unwrap(), field["type"].as_str().unwrap()) == key
            })).and_then(|field| field["value"].as_bool())
        };
        let grass = rows.iter().find(|row| row["kind"] == "grass" && field_state(row, "baw.a:state") == Some(("tallgrass".into(), 2))).expect("tallgrass fern template");
        assert!(names(grass).iter().any(|name| name == "Taiga"));
        assert!(!names(grass).iter().any(|name| name == "Plains"));
        let swamp = rows.iter().find(|row| row["class"] == "bav").expect("swamp tree template");
        assert_eq!(field_state(swamp, "bav.a:state"), Some(("log".into(), 0)));
        assert_eq!(field_state(swamp, "bav.b:state"), Some(("leaves".into(), 0)));
        assert_eq!(names(swamp), vec!["Swampland", "Swampland M"]);
        let jungle_big = rows.iter().find(|row| row["class"] == "bax"
            && field_int(row, "bax.c:int") == Some(10)
            && field_bool(row, "bax.d:boolean") == Some(true)).expect("jungle big oak template");
        assert_eq!(field_state(jungle_big, "bax.e:state"), Some(("log".into(), 3)));
        assert_eq!(field_state(jungle_big, "bax.f:state"), Some(("leaves".into(), 3)));
        assert!(names(jungle_big).iter().any(|name| name == "Jungle"));
        let huge_spruce = rows.iter().find(|row| row["class"] == "bah"
            && field_bool(row, "bah.h:boolean") == Some(true)).expect("huge spruce template");
        assert_eq!(field_state(huge_spruce, "bah.e:state"), Some(("log".into(), 1)));
        assert_eq!(field_state(huge_spruce, "bah.g:state"), Some(("dirt".into(), 2)));
        assert!(names(huge_spruce).iter().any(|name| name == "Mega Spruce Taiga"));
        let big_tree = rows.iter().find(|row| row["class"] == "azh").expect("big tree template");
        let height = big_tree["fields"].as_array().unwrap().iter().find(|field| {
            field["owner"] == "azh" && field["name"] == "h"
        }).and_then(|field| field["value"].as_i64());
        assert_eq!(height, Some(12));

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_BIOME_GENERATOR_TEMPLATES") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read biome generator template oracle");
        let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(lines.len(), 22, "template oracle line count");
        let mut matched = std::collections::HashSet::new();
        for line in lines {
            let parts: Vec<&str> = line.split('|').collect();
            assert_eq!(parts.len(), 6, "bad template oracle {line}");
            assert_eq!(parts[0], "OK");
            assert_eq!(parts[1], "TEMPLATE");
            let kind = parts[2];
            let class = parts[3];
            let fields_spec = parts[4];
            let biomes_spec = parts[5].strip_prefix("biomes=").expect("biomes=");
            let expected_fields: Vec<&str> = fields_spec.split(';').collect();
            let found = rows.iter().find(|row| {
                if row["kind"].as_str() != Some(kind) || row["class"].as_str() != Some(class) {
                    return false;
                }
                if names(row).join(",") != biomes_spec {
                    return false;
                }
                let fields = row["fields"].as_array().unwrap();
                if fields.len() != expected_fields.len() {
                    return false;
                }
                expected_fields.iter().all(|spec| {
                    let (key, value) = spec.split_once('=').unwrap();
                    let (key, type_name) = key.split_once(':').unwrap();
                    let (owner, name) = key.split_once('.').unwrap();
                    let field = match fields.iter().find(|field| {
                        field["owner"].as_str() == Some(owner)
                            && field["name"].as_str() == Some(name)
                            && field["type"].as_str() == Some(type_name)
                    }) {
                        Some(field) => field,
                        None => return false,
                    };
                    match type_name {
                        "state" => format!("{}:{}", field["block"].as_str().unwrap(), field["meta"].as_i64().unwrap()) == value,
                        "boolean" => field["value"].as_bool().map(|v| v.to_string()).as_deref() == Some(value),
                        "int" | "long" => field["value"].as_i64().map(|v| v.to_string()).as_deref() == Some(value),
                        "float" | "double" => {
                            let want: f64 = value.parse().unwrap();
                            let got = field["value"].as_f64().unwrap();
                            (got - want).abs() < 1e-6
                        }
                        other => panic!("unexpected field type {other}"),
                    }
                })
            }).unwrap_or_else(|| panic!("no exported template matched oracle line: {}", &line[..line.len().min(140)]));
            assert!(matched.insert(found["id"].as_u64().unwrap()), "duplicate template match");
        }
        assert_eq!(matched.len(), 22);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn property_schema_matches_local_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else {
            return;
        };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let schema = export_property_schema(jar, &registry).expect("properties");
        assert_eq!(schema.blocks.len(), 254);
        let oracle_path = match std::env::var("MC_1122_ORACLE") {
            Ok(path) => path,
            Err(_) => return,
        };
        let oracle_bytes = std::fs::read(&oracle_path).expect("oracle");
        let oracle: Json = serde_json::from_slice(&oracle_bytes).expect("oracle json");
        let oracle_blocks = oracle["data"].as_array().expect("blocks");
        let mut mismatches = Vec::new();
        for expected in oracle_blocks {
            let name = expected["name"].as_str().unwrap_or_default();
            let Some(actual) = schema.blocks.iter().find(|block| block.name == name) else {
                mismatches.push(format!("{name}: missing"));
                continue;
            };
            let expected_props = expected["properties"].as_object().expect("oracle props");
            if expected_props.len() != actual.properties.len() {
                mismatches.push(format!(
                    "{name}: prop count {} != {}; actual={:?}",
                    actual.properties.len(),
                    expected_props.len(),
                    actual.properties.keys().collect::<Vec<_>>()
                ));
                continue;
            }
            for (prop_name, allowed_json) in expected_props {
                let expected_allowed: Vec<String> = allowed_json
                    .as_array()
                    .expect("allowed array")
                    .iter()
                    .map(|value| value.as_str().expect("allowed string").to_string())
                    .collect();
                match actual.properties.get(prop_name) {
                    Some(actual_allowed) if *actual_allowed == expected_allowed => {}
                    Some(actual_allowed) => mismatches.push(format!(
                        "{name}.{prop_name}: allowed {actual_allowed:?} != {expected_allowed:?}"
                    )),
                    None => mismatches.push(format!("{name}: missing property {prop_name}")),
                }
            }
        }
        if !mismatches.is_empty() {
            panic!(
                "{} mismatches (first 30):\n{}",
                mismatches.len(),
                mismatches.iter().take(30).cloned().collect::<Vec<_>>().join("\n")
            );
        }
    }
    #[test]
    fn block_registration_runs_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else {
            return;
        };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let mut classes = Classes::open(jar).expect("classes");
        let specs = parse_property_specs(&mut classes).expect("specs");
        let mut vm = Vm::new(classes, &specs);
        vm.resolve_properties(&specs).expect("props");
        vm.run_register_blocks().expect("register blocks");
        println!("registered {} blocks", vm.registered_blocks.len());
        let (_, _, block) = vm.registered_blocks.iter().find(|(_, name, _)| name == "stone").expect("stone");
        if let Value::Object(object) = block {
            let borrowed = object.borrow();
            println!("stone class {} fields hardness={:?} resistance={:?} light={:?} opacity={:?} material={:?} full={:?} translucent={:?}",
                borrowed.class,
                borrowed.fields.get("q"), borrowed.fields.get("r"), borrowed.fields.get("o"), borrowed.fields.get("m"),
                borrowed.fields.get("x"), borrowed.fields.get("l"), borrowed.fields.get("n"));
        }
        assert_eq!(vm.registered_blocks.len(), registry.blocks.len());
    }

    #[test]
    fn block_static_fields_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE") else { return; };
        let jar = Path::new(&jar_path);
        let mut classes = Classes::open(jar).expect("classes");
        let specs = parse_property_specs(&mut classes).expect("specs");
        let mut vm = Vm::new(classes, &specs);
        vm.resolve_properties(&specs).expect("props");
        vm.run_register_blocks().expect("register blocks");
        let oracle_bytes = std::fs::read(&oracle_path).expect("oracle");
        let oracle: Json = serde_json::from_slice(&oracle_bytes).expect("oracle json");
        let oracle_blocks = oracle["data"].as_array().expect("blocks");
        let mut mismatches = Vec::new();
        for expected in oracle_blocks {
            let name = expected["name"].as_str().unwrap_or_default();
            let Some(block) = vm.registered_blocks.iter().find(|(_, n, _)| n == name).map(|(_, _, block)| block.clone()) else {
                mismatches.push(format!("{name}: missing"));
                continue;
            };
            let class = match &block { Value::Object(o) => o.borrow().class.clone(), _ => String::new() };
            let expected_class = expected["class"].as_str().unwrap_or_default();
            if class != expected_class { mismatches.push(format!("{name}.class {class} != {expected_class}")); }
            let hardness = Vm::field_f32(&block, "q") as f64;
            let exp_h = expected["hardness"].as_f64().unwrap_or(0.0);
            if (hardness - exp_h).abs() > 1e-5 { mismatches.push(format!("{name}.hardness {hardness} != {exp_h}")); }
            let resistance = Vm::field_f32(&block, "r") as f64;
            let exp_r = expected["resistance"].as_f64().unwrap_or(0.0);
            if (resistance - exp_r).abs() > 1e-5 { mismatches.push(format!("{name}.resistance {resistance} != {exp_r}")); }
            let light = Vm::field_i32(&block, "o");
            let exp_light = expected["lightValue"].as_i64().unwrap_or(0) as i32;
            if light != exp_light { mismatches.push(format!("{name}.lightValue {light} != {exp_light}")); }
            let opacity = Vm::field_i32(&block, "m");
            let exp_op = expected["lightOpacity"].as_i64().unwrap_or(0) as i32;
            if opacity != exp_op { mismatches.push(format!("{name}.lightOpacity {opacity} != {exp_op}")); }
            let material = match Vm::field_of(&block, "x") { Value::Object(o) => o.borrow().class.clone(), _ => "?".into() };
            let exp_mat = expected["material"].as_str().unwrap_or_default();
            if material != exp_mat { mismatches.push(format!("{name}.material {material} != {exp_mat}")); }
            let full = Vm::field_bool(&block, "l");
            let exp_full = expected["fullBlock"].as_bool().unwrap_or(false);
            if full != exp_full { mismatches.push(format!("{name}.fullBlock {full} != {exp_full}")); }
            let trans = Vm::field_bool(&block, "n");
            let exp_trans = expected["translucent"].as_bool().unwrap_or(false);
            if trans != exp_trans { mismatches.push(format!("{name}.translucent {trans} != {exp_trans}")); }
            let tile = Vm::field_bool(&block, "u");
            let exp_tile = expected["hasTileEntity"].as_bool().unwrap_or(false);
            if tile != exp_tile { mismatches.push(format!("{name}.hasTileEntity {tile} != {exp_tile}")); }
            let tick = Vm::field_bool(&block, "t");
            let exp_tick = expected["needsRandomTick"].as_bool().unwrap_or(false);
            if tick != exp_tick { mismatches.push(format!("{name}.needsRandomTick {tick} != {exp_tick}")); }
            let neighbor = Vm::field_bool(&block, "p");
            let exp_neighbor = expected["useNeighborBrightness"].as_bool().unwrap_or(false);
            if neighbor != exp_neighbor { mismatches.push(format!("{name}.useNeighborBrightness {neighbor} != {exp_neighbor}")); }
            let sound = vm.call_method(&class, Some(block.clone()), "v", "()Laty;", Vec::new(), 0).expect("sound");
            let sound_class = match &sound { Value::Object(o) => o.borrow().class.clone(), other => format!("{other:?}") };
            let exp_sound = expected["soundType"].as_str().unwrap_or_default();
            if sound_class != exp_sound { mismatches.push(format!("{name}.soundType {sound_class} != {exp_sound}")); }
            let key = vm.call_method(&class, Some(block.clone()), "a", "()Ljava/lang/String;", Vec::new(), 0).expect("key");
            let key_text = key.as_string().unwrap_or_default();
            let exp_key = expected["translationKey"].as_str().unwrap_or_default();
            if key_text != exp_key { mismatches.push(format!("{name}.translationKey {key_text:?} != {exp_key:?}")); }
        }
        if !mismatches.is_empty() {
            panic!("{} static field mismatches (first 40):\n{}", mismatches.len(), mismatches.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
        }
    }

    #[test]
    fn entity_registry_export_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let jar = Path::new(&jar_path);
        let produced = export_entity_registry(jar).expect("entity registry");
        assert_eq!(produced["entities"], 83);
        assert_eq!(produced["spawnEggs"], 43);
    }

    #[test]
    fn entity_registry_matches_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_ENTITIES") else { return; };
        let jar = Path::new(&jar_path);
        let produced = export_entity_registry(jar).expect("entity registry");
        let oracle: Json = serde_json::from_str(&std::fs::read_to_string(&oracle_path).expect("read entities oracle")).expect("parse entities oracle");
        assert_eq!(produced["entities"], oracle["entities"]);
        assert_eq!(produced["spawnEggs"], oracle["spawnEggs"]);
        let produced_entities = produced["data"].as_array().expect("produced entities");
        let oracle_entities = oracle["data"].as_array().expect("oracle entities");
        assert_eq!(produced_entities.len(), oracle_entities.len());
        let mut mismatches = Vec::new();
        for (left, right) in produced_entities.iter().zip(oracle_entities.iter()) {
            for key in ["id", "name", "class"] {
                if left[key] != right[key] {
                    mismatches.push(format!("entity {}.{key}: {} != {}", right["name"], left[key], right[key]));
                }
            }
            if left["mcpName"].as_str().map(|text| text.is_empty()).unwrap_or(true) {
                mismatches.push(format!("entity {}.mcpName missing", right["name"]));
            }
        }
        let produced_eggs = produced["spawnEggData"].as_array().expect("produced eggs");
        let oracle_eggs = oracle["spawnEggData"].as_array().expect("oracle eggs");
        if produced_eggs.len() != oracle_eggs.len() {
            mismatches.push(format!("spawnEggData len {} != {}", produced_eggs.len(), oracle_eggs.len()));
        }
        for (left, right) in produced_eggs.iter().zip(oracle_eggs.iter()) {
            if left != right {
                mismatches.push(format!("spawn egg {}: {} != {}", right["entity"], left, right));
            }
        }
        if !mismatches.is_empty() {
            panic!(
                "{} entity registry mismatches (first 30):\n{}",
                mismatches.len(),
                mismatches.iter().take(30).cloned().collect::<Vec<_>>().join("\n")
            );
        }
    }

    #[test]
    fn smelting_recipes_export_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let jar = Path::new(&jar_path);
        let produced = export_smelting_recipes(jar).expect("smelting recipes");
        let rows = produced["data"].as_array().expect("smelting rows");
        assert_eq!(produced["recipes"], 67);
        assert_eq!(rows.len(), 67);
        let iron = rows.iter().find(|row| row["input"]["item"] == "iron_ore").expect("iron ore smelting");
        assert_eq!(iron["output"]["item"], "iron_ingot");
        assert_eq!(iron["output"]["count"], 1);
        let log = rows.iter().find(|row| row["input"]["item"] == "log").expect("log smelting");
        assert_eq!(log["output"]["item"], "coal");
        assert_eq!(log["input"]["data"], 32767);
        assert_eq!(log["output"]["data"], 1);
    }

    #[test]
    fn smelting_recipes_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_SMELTING") else { return; };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let by_id: HashMap<u16, String> = registry.items.iter().map(|item| (item.id, item.name.clone())).collect();
        let produced = export_smelting_recipes(jar).expect("smelting recipes");
        let oracle: Json = serde_json::from_str(&std::fs::read_to_string(&oracle_path).expect("read smelting oracle")).expect("parse smelting oracle");
        assert_eq!(produced["recipes"], oracle["recipes"]);
        let normalize = |row: &Json| -> (String, i64, String, i64, i64, f64) {
            (
                row["input"]["item"].as_str().unwrap_or("").to_string(),
                row["input"]["data"].as_i64().unwrap_or(-1),
                row["output"]["item"].as_str().unwrap_or("").to_string(),
                row["output"]["data"].as_i64().unwrap_or(-1),
                row["output"]["count"].as_i64().unwrap_or(-1),
                row["experience"].as_f64().unwrap_or(-1.0),
            )
        };
        let mut left: Vec<_> = produced["data"].as_array().expect("produced rows").iter().map(&normalize).collect();
        let mut right: Vec<_> = oracle["data"].as_array().expect("oracle rows").iter().map(|row| {
            let input_id = row["input"]["id"].as_u64().unwrap_or(9999) as u16;
            let output_id = row["output"]["id"].as_u64().unwrap_or(9999) as u16;
            (
                by_id.get(&input_id).cloned().unwrap_or_else(|| format!("#{input_id}")),
                row["input"]["data"].as_i64().unwrap_or(-1),
                by_id.get(&output_id).cloned().unwrap_or_else(|| format!("#{output_id}")),
                row["output"]["data"].as_i64().unwrap_or(-1),
                row["output"]["count"].as_i64().unwrap_or(-1),
                row["experience"].as_f64().unwrap_or(-1.0),
            )
        }).collect();
        left.sort_by(|a, b| (a.0.clone(), a.1, a.2.clone(), a.3, a.4).cmp(&(b.0.clone(), b.1, b.2.clone(), b.3, b.4)));
        right.sort_by(|a, b| (a.0.clone(), a.1, a.2.clone(), a.3, a.4).cmp(&(b.0.clone(), b.1, b.2.clone(), b.3, b.4)));
        assert_eq!(left.len(), right.len());
        for (l, r) in left.iter().zip(right.iter()) {
            assert_eq!((&l.0, l.1, &l.2, l.3, l.4), (&r.0, r.1, &r.2, r.3, r.4), "row {l:?} != {r:?}");
            assert!((l.5 - r.5).abs() < 1e-4, "experience {} != {} for {l:?}", l.5, r.5);
        }
    }

    #[test]
    fn recipes_export_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let jar = Path::new(&jar_path);
        let produced = crate::export_recipes(jar).expect("recipes");
        assert_eq!(produced["crafting"], 432);
        assert_eq!(produced["shaped"], 342);
        assert_eq!(produced["shapeless"], 90);
        assert_eq!(produced["smelting"], 67);
        let rows = produced["data"].as_array().expect("crafting rows");
        let boat = rows.iter().find(|row| row["id"] == "acacia_boat").expect("acacia boat recipe");
        assert_eq!(boat["type"], "crafting_shaped");
        assert_eq!(boat["recipe"]["result"]["item"], "minecraft:acacia_boat");
        let andesite = rows.iter().find(|row| row["id"] == "andesite").expect("andesite recipe");
        assert_eq!(andesite["type"], "crafting_shapeless");
        assert_eq!(andesite["recipe"]["result"]["count"], 2);
        let smelting = produced["smeltingData"].as_array().expect("smelting rows");
        assert_eq!(smelting.len(), 67);
    }

    #[test]
    fn asset_catalog_exports_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let jar = Path::new(&jar_path);
        let produced = crate::export_asset_catalog(jar).expect("asset catalog");
        assert_eq!(produced["models"], 1595);
        assert_eq!(produced["blockstates"], 407);
        assert_eq!(produced["lootTables"], 82);
        assert_eq!(produced["advancements"], 488);
        assert_eq!(produced["structures"], 113);
        assert_eq!(produced["textures"], 1432);
        assert_eq!(produced["shaders"], 87);
        let rows = produced["data"].as_array().expect("asset rows");
        assert_eq!(rows.len(), 1595 + 407 + 82 + 488 + 113 + 1432 + 87);
        assert!(rows.iter().any(|row| row["kind"] == "blockstates" && row["path"] == "blockstates/stonebrick.json"));
        assert!(rows.iter().any(|row| row["kind"] == "models" && row["path"] == "models/block/stone.json"));
        assert!(rows.iter().any(|row| row["kind"] == "advancements" && row["path"] == "advancements/story/root.json"));
        assert!(rows.iter().any(|row| row["kind"] == "structures" && row["path"] == "structures/endcity/base_floor.nbt"));
        assert!(rows.iter().any(|row| row["kind"] == "textures" && row["path"] == "textures/blocks/stone.png"));
        assert!(rows.iter().any(|row| row["kind"] == "shaders" && row["path"] == "shaders/program/notch.fsh"));
    }

    #[test]
    fn en_us_lang_exports_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let jar = Path::new(&jar_path);
        let produced = crate::export_en_us_lang(jar).expect("en_us lang");
        assert_eq!(produced["locale"], "en_us");
        assert_eq!(produced["entries"], 3303);
        let data = produced["data"].as_object().expect("lang map");
        assert_eq!(data.get("item.diamond.name").and_then(|v| v.as_str()), Some("Diamond"));
        assert_eq!(data.get("entity.Bat.name").and_then(|v| v.as_str()), Some("Bat"));
        assert_eq!(data.get("language.name").and_then(|v| v.as_str()), Some("English"));
    }

    #[test]
    fn item_semantics_export_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let produced = export_item_semantics(jar, &registry).expect("item semantics");
        assert_eq!(produced["items"], 411);
        assert_eq!(produced["fishTypes"], 4);
    }

    #[test]
    fn item_semantics_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_ITEM_SEMANTICS") else { return; };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let produced = export_item_semantics(jar, &registry).expect("item semantics");
        let oracle: Json = serde_json::from_str(&std::fs::read_to_string(&oracle_path).expect("read item semantics oracle")).expect("parse item semantics oracle");
        fn close(left: &Json, right: &Json) -> bool {
            if left == right {
                return true;
            }
            match (left, right) {
                (Json::Number(a), Json::Number(b)) => match (a.as_f64(), b.as_f64()) {
                    (Some(a), Some(b)) => (a - b).abs() <= 1e-5,
                    _ => false,
                },
                (Json::Array(a), Json::Array(b)) => {
                    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| close(x, y))
                }
                (Json::Object(a), Json::Object(b)) => {
                    a.len() == b.len()
                        && a.iter().all(|(key, value)| b.get(key).map(|other| close(value, other)).unwrap_or(false))
                }
                _ => false,
            }
        }
        assert_eq!(produced["items"], oracle["items"]);
        assert_eq!(produced["fishTypes"], oracle["fishTypes"]);
        let mut mismatches = Vec::new();
        for key in ["fishTypeData", "data"] {
            let left = produced[key].as_array().expect("produced array");
            let right = oracle[key].as_array().expect("oracle array");
            if left.len() != right.len() {
                mismatches.push(format!("{key}: len {} != {}", left.len(), right.len()));
                continue;
            }
            for (index, (a, b)) in left.iter().zip(right.iter()).enumerate() {
                let name = b["name"].as_str().unwrap_or("?");
                if !close(a, b) {
                    mismatches.push(format!("{key}[{index}] {name}: {a} != {b}"));
                }
            }
        }
        if !mismatches.is_empty() {
            panic!(
                "{} item semantics mismatches (first 30):\n{}",
                mismatches.len(),
                mismatches.iter().take(30).cloned().collect::<Vec<_>>().join("\n")
            );
        }
    }

    #[test]
    fn tool_rules_export_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let produced = export_tool_rules(jar, &registry).expect("tool rules");
        assert_eq!(produced["blocks"], 254);
        assert_eq!(produced["tools"], 21);
        assert_eq!(produced["rules"], 5334);
    }

    #[test]
    fn tool_rules_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_TOOLS") else { return; };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let produced = export_tool_rules(jar, &registry).expect("tool rules");
        let oracle: Json = serde_json::from_str(&std::fs::read_to_string(&oracle_path).expect("read tools oracle")).expect("parse tools oracle");
        assert_eq!(produced["tools"], oracle["tools"]);
        assert_eq!(produced["blocks"], oracle["blocks"]);
        let approx = |left: &Json, right: &Json| -> bool {
            match (left.as_f64(), right.as_f64()) {
                (Some(a), Some(b)) => (a - b).abs() <= 1e-5,
                _ => false,
            }
        };
        let mut mismatches = Vec::new();
        let produced_tools = produced["toolData"].as_array().expect("produced tools");
        let oracle_tools = oracle["toolData"].as_array().expect("oracle tools");
        if produced_tools.len() != oracle_tools.len() {
            mismatches.push(format!("toolData len {} != {}", produced_tools.len(), oracle_tools.len()));
        }
        for (left, right) in produced_tools.iter().zip(oracle_tools.iter()) {
            let name = right["name"].as_str().unwrap_or("?");
            for key in ["id", "name", "class"] {
                if left[key] != right[key] {
                    mismatches.push(format!("tool {name}.{key}: {} != {}", left[key], right[key]));
                }
            }
            let left_material = &left["material"];
            let right_material = &right["material"];
            if left_material.is_null() != right_material.is_null() {
                mismatches.push(format!("tool {name}.material null mismatch"));
            } else if !right_material.is_null() {
                for key in ["name", "maxUses", "harvestLevel", "enchantability"] {
                    if left_material[key] != right_material[key] {
                        mismatches.push(format!("tool {name}.material.{key}: {} != {}", left_material[key], right_material[key]));
                    }
                }
                for key in ["efficiency", "attackDamage"] {
                    if !approx(&left_material[key], &right_material[key]) {
                        mismatches.push(format!("tool {name}.material.{key}: {} != {}", left_material[key], right_material[key]));
                    }
                }
            }
        }
        let produced_blocks = produced["data"].as_array().expect("produced blocks");
        let oracle_blocks = oracle["data"].as_array().expect("oracle blocks");
        if produced_blocks.len() != oracle_blocks.len() {
            mismatches.push(format!("data len {} != {}", produced_blocks.len(), oracle_blocks.len()));
        }
        for (left, right) in produced_blocks.iter().zip(oracle_blocks.iter()) {
            let name = right["name"].as_str().unwrap_or("?");
            for key in ["id", "name", "class"] {
                if left[key] != right[key] {
                    mismatches.push(format!("block {name}.{key}: {} != {}", left[key], right[key]));
                }
            }
            let left_rules = left["tools"].as_object().expect("produced rules");
            let right_rules = right["tools"].as_object().expect("oracle rules");
            if left_rules.len() != right_rules.len() {
                mismatches.push(format!("block {name}.tools len {} != {}", left_rules.len(), right_rules.len()));
            }
            for (tool_name, expected) in right_rules {
                let Some(actual) = left_rules.get(tool_name) else {
                    mismatches.push(format!("block {name}: missing tool {tool_name}"));
                    continue;
                };
                if actual["harvest"] != expected["harvest"] {
                    mismatches.push(format!("block {name}.{tool_name}.harvest: {} != {}", actual["harvest"], expected["harvest"]));
                }
                if !approx(&actual["speed"], &expected["speed"]) {
                    mismatches.push(format!("block {name}.{tool_name}.speed: {} != {}", actual["speed"], expected["speed"]));
                }
            }
        }
        if !mismatches.is_empty() {
            panic!(
                "{} tool rule mismatches (first 30):\n{}",
                mismatches.len(),
                mismatches.iter().take(30).cloned().collect::<Vec<_>>().join("\n")
            );
        }
    }

    #[test]
    fn block_behaviour_exports_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let produced = export_block_behaviour(jar, &registry).expect("block behaviour");
        assert_eq!(produced["blocks"], 254);
        assert_eq!(produced["totalStates"], 5485);
    }

    #[test]
    fn block_behaviour_matches_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_BEHAVIOUR") else { return; };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let produced = export_block_behaviour(jar, &registry).expect("block behaviour");
        let oracle: Json = serde_json::from_str(&std::fs::read_to_string(&oracle_path).expect("read behaviour oracle")).expect("parse behaviour oracle");
        assert_eq!(produced["blocks"], oracle["blocks"]);
        assert_eq!(produced["totalStates"], oracle["totalStates"]);
        let produced_blocks = produced["data"].as_array().expect("produced blocks");
        let oracle_blocks = oracle["data"].as_array().expect("oracle blocks");
        assert_eq!(produced_blocks.len(), oracle_blocks.len());
        let oracle_by_name: HashMap<String, &Json> = oracle_blocks
            .iter()
            .map(|block| (block["name"].as_str().unwrap_or("?").to_string(), block))
            .collect();
        let mut mismatches = Vec::new();
        for left in produced_blocks.iter() {
            let name = left["name"].as_str().unwrap_or("?");
            let Some(right) = oracle_by_name.get(name) else {
                mismatches.push(format!("{name}: missing from oracle"));
                continue;
            };
            for key in ["id", "name", "class", "renderLayer", "stateCount"] {
                if left[key] != right[key] {
                    mismatches.push(format!("{name}.{key}: {} != {}", left[key], right[key]));
                }
            }
            let left_states = left["states"].as_array().expect("produced states");
            let right_states = right["states"].as_array().expect("oracle states");
            if left_states.len() != right_states.len() {
                mismatches.push(format!("{name}.states len {} != {}", left_states.len(), right_states.len()));
                continue;
            }
            for (ls, rs) in left_states.iter().zip(right_states.iter()) {
                let meta = rs["meta"].as_i64().unwrap_or(-1);
                for key in [
                    "meta", "stateId", "isFullBlock", "isFullCube", "isOpaqueCube", "isTranslucent",
                    "canProvidePower", "hasComparatorInputOverride", "isBlockNormalCube", "isNormalCube",
                    "causesSuffocation", "lightOpacity", "lightValue", "ambientOcclusionLightValue",
                    "renderType", "pushReaction", "offset", "faceShapes",
                ] {
                    if ls[key] != rs[key] {
                        mismatches.push(format!("{name}[meta={meta}].{key}: {} != {}", ls[key], rs[key]));
                    }
                }
            }
        }
        if !mismatches.is_empty() {
            panic!("{} block behaviour mismatches (first 40):\n{}", mismatches.len(), mismatches.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
        }
    }

    #[test]
    fn block_states_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE") else { return; };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let produced = export_block_states(jar, &registry).expect("block states");
        let oracle: Json = serde_json::from_slice(&std::fs::read(&oracle_path).expect("oracle")).expect("oracle json");
        let produced_blocks = produced["data"].as_array().expect("produced");
        let oracle_blocks = oracle["data"].as_array().expect("oracle");
        let mut mismatches = Vec::new();
        let mut produced_map = std::collections::HashMap::new();
        for block in produced_blocks {
            produced_map.insert(block["name"].as_str().unwrap_or_default().to_string(), block);
        }
        for expected in oracle_blocks {
            let name = expected["name"].as_str().unwrap_or_default();
            let Some(actual) = produced_map.get(name) else {
                mismatches.push(format!("{name}: missing"));
                continue;
            };
            for key in ["id", "class", "hardness", "resistance", "lightValue", "lightOpacity", "material", "soundType", "fullBlock", "translucent", "hasTileEntity", "useNeighborBrightness", "needsRandomTick", "properties", "defaultMeta", "defaultStateId", "stateCount", "translationKey", "states", "metaStates"] {
                let left = &actual[key];
                let right = &expected[key];
                let equal = if key == "metaStates" {
                    let left_items = left.as_array().cloned().unwrap_or_default();
                    let right_items = right.as_array().cloned().unwrap_or_default();
                    left_items.len() == right_items.len() && left_items.iter().zip(&right_items).all(|(a, b)| {
                        let a_error = a.get("error").is_some();
                        let b_error = b.get("error").is_some();
                        a["meta"] == b["meta"] && a_error == b_error && (a_error || (a["metaOf"] == b["metaOf"] && a["stateId"] == b["stateId"]))
                    })
                } else {
                    match (left, right) {
                        (Json::Number(a), Json::Number(b)) => (a.as_f64().unwrap_or(0.0) - b.as_f64().unwrap_or(0.0)).abs() < 1e-5,
                        _ => left == right,
                    }
                };
                if !equal {
                    let left_text = left.to_string();
                    let right_text = right.to_string();
                    mismatches.push(format!("{name}.{key}: {} != {}", left_text.chars().take(200).collect::<String>(), right_text.chars().take(200).collect::<String>()));
                }
            }
        }
        if !mismatches.is_empty() {
            panic!("{} state mismatches (first 30):\n{}", mismatches.len(), mismatches.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
        }
        assert_eq!(produced["totalStates"], oracle["totalStates"]);
    }

    #[test]
    fn item_properties_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_ITEMS") else { return; };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let produced = export_item_properties(jar, &registry).expect("item export");
        let oracle: Json = serde_json::from_str(&std::fs::read_to_string(&oracle_path).expect("read oracle")).expect("parse oracle");
        assert_eq!(produced["items"], oracle["items"]);
        let produced_items = produced["data"].as_array().expect("produced data");
        let oracle_items = oracle["data"].as_array().expect("oracle data");
        assert_eq!(produced_items.len(), oracle_items.len());
        let mut mismatches = Vec::new();
        for (left, right) in produced_items.iter().zip(oracle_items.iter()) {
            let name = right["name"].as_str().unwrap_or("?");
            for key in ["id", "name", "class", "maxStackSize", "maxDamage", "hasSubtypes", "damageable", "unlocalizedName", "creativeTab"] {
                if left[key] != right[key] {
                    mismatches.push(format!("{name}.{key}: {} != {}", left[key], right[key]));
                }
            }
        }
        if !mismatches.is_empty() {
            panic!("{} item mismatches (first 30):\n{}", mismatches.len(), mismatches.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
        }
    }

}


pub fn export_biome_spawns(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.call_method("vi", None, "c", "()V", Vec::new(), 0)?;
    vm.call_method("anh", None, "q", "()V", Vec::new(), 0)?;
    let entity_by_class: BTreeMap<String, String> = vm
        .captured_entities
        .iter()
        .map(|(_, name, class_name, _)| (class_name.clone(), name.clone()))
        .collect();
    let types = vm.enum_values("vr", "()[Lvr;")?;
    let mut data = Vec::new();
    let mut total_entries = 0usize;
    for id in 0..256i32 {
        let biome = match vm.call_method("anh", None, "a", "(I)Lanh;", vec![Value::Int(id)], 0)? {
            Value::Null => continue,
            value => value,
        };
        if !matches!(biome, Value::Object(_)) {
            continue;
        }
        let name = vm
            .call_method("anh", Some(biome.clone()), "l", "()Ljava/lang/String;", Vec::new(), 0)?
            .as_string()
            .ok_or_else(|| format!("biome {id} name is not string"))?;
        let mut spawns = serde_json::Map::new();
        for (type_name, type_value) in &types {
            let list = vm.call_method("anh", Some(biome.clone()), "a", "(Lvr;)Ljava/util/List;", vec![type_value.clone()], 0)?;
            let items: Vec<Value> = match list {
                Value::Array(array) => array.borrow().clone(),
                Value::Null => Vec::new(),
                other => return Err(format!("biome {id} {type_name} spawn list is {other:?}")),
            };
            let mut rows = Vec::new();
            for item in items {
                let class_name = match Vm::field_of(&item, "b") {
                    Value::Class(class) => class,
                    Value::Str(class) => class,
                    _ => String::new(),
                };
                if class_name.is_empty() {
                    continue;
                }
                let weight = Vm::field_i32(&item, "a");
                let min_count = Vm::field_i32(&item, "c");
                let max_count = Vm::field_i32(&item, "d");
                let entity = entity_by_class.get(&class_name).cloned();
                rows.push(json!({
                    "class": class_name,
                    "entity": entity,
                    "weight": weight,
                    "minCount": min_count,
                    "maxCount": max_count,
                }));
                total_entries += 1;
            }
            spawns.insert(type_name.clone(), Json::Array(rows));
        }
        data.push(json!({
            "id": id,
            "name": name,
            "spawns": Json::Object(spawns),
        }));
    }
    Ok(json!({
        "biomes": data.len(),
        "spawnTypes": types.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>(),
        "entries": total_entries,
        "data": data,
    }))
}


fn item_identity_for(vm: &Vm, item: &Value, valid_item_names: &std::collections::BTreeSet<String>) -> (Option<String>, Option<u16>) {
    match item {
        Value::Null => (None, None),
        Value::Object(target) => {
            for (id, name, candidate) in &vm.captured_items {
                if let Value::Object(o) = candidate {
                    if Rc::ptr_eq(o, target) && valid_item_names.contains(name) {
                        return (Some(name.clone()), Some(*id));
                    }
                }
            }
            let fallback = vm
                .captured_items
                .iter()
                .find(|(_, _, candidate)| matches!(candidate, Value::Object(o) if Rc::ptr_eq(o, target)))
                .map(|(id, name, _)| (Some(name.clone()), Some(*id)));
            fallback.unwrap_or((None, None))
        }
        _ => (None, None),
    }
}

pub fn export_block_drops(jar: &Path) -> Result<Json, String> {
    let registry = crate::registry::export_1_12_2(jar)?;
    let valid_item_names: std::collections::BTreeSet<String> = registry.items.iter().map(|item| item.name.clone()).collect();
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    let mut blocks = vm.registered_blocks.clone();
    blocks.sort_by_key(|(id, _, _)| *id);
    let mut data = Vec::new();
    let mut failures = Vec::new();
    for (id, name, block) in blocks {
        let class_name = match &block {
            Value::Object(object) => object.borrow().class.clone(),
            _ => continue,
        };
        let state = match Vm::default_state_of(&block) {
            Ok(state) => state,
            Err(error) => {
                failures.push(format!("{name}: default state: {error}"));
                continue;
            }
        };
        let mut samples = Vec::new();
        let mut failed = false;
        for seed in 0..8i64 {
            let random = || Value::Object(Rc::new(RefCell::new(Object {
                class: "java/util/Random".to_string(),
                fields: BTreeMap::from([(
                    "random.seed".to_string(),
                    Value::Long(((seed as u64) ^ 0x5DEECE66D) as i64),
                )]),
            })));
            let item = match vm.call_method(&class_name, Some(block.clone()), "a", "(Lawt;Ljava/util/Random;I)Lain;", vec![state.clone(), random(), Value::Int(0)], 0) {
                Ok(item) => item,
                Err(error) => {
                    failures.push(format!("{name}: getItemDropped(seed {seed}): {error}"));
                    failed = true;
                    break;
                }
            };
            let (item_name, item_id) = item_identity_for(&vm, &item, &valid_item_names);
            let quantity = match vm.call_method(&class_name, Some(block.clone()), "a", "(ILjava/util/Random;)I", vec![Value::Int(0), random()], 0) {
                Ok(value) => value.as_int(),
                Err(error) => {
                    failures.push(format!("{name}: quantityDroppedWithBonus(seed {seed}): {error}"));
                    failed = true;
                    break;
                }
            };
            let damage = match vm.call_method(&class_name, Some(block.clone()), "d", "(Lawt;)I", vec![state.clone()], 0) {
                Ok(value) => value.as_int(),
                Err(error) => {
                    failures.push(format!("{name}: damageDropped(seed {seed}): {error}"));
                    failed = true;
                    break;
                }
            };
            let sample = match &item_name {
                Some(item) if item != "air" && quantity.unwrap_or(0) > 0 => json!({
                    "item": item,
                    "itemId": item_id,
                    "metadata": damage,
                    "quantity": quantity,
                }),
                _ => Json::Null,
            };
            samples.push(sample);
        }
        if failed {
            continue;
        }
        let drops = match &samples[0] {
            Json::Null => json!([]),
            other => json!([other]),
        };
        let randomized = samples.iter().any(|sample| sample != &samples[0]);
        let compact: Vec<Json> = samples.iter().map(|sample| match sample {
            Json::Null => json!({"itemId": 0, "metadata": 0, "quantity": 0}),
            other => other.clone(),
        }).collect();
        data.push(json!({
            "id": id,
            "name": name,
            "class": class_name,
            "randomized": randomized,
            "drops": drops,
            "samples": compact,
        }));
    }
    Ok(json!({
        "blocks": data.len(),
        "drops": data.iter().filter(|row| !row["drops"].as_array().map(|a| a.is_empty()).unwrap_or(true)).count(),
        "randomized": data.iter().filter(|row| row["randomized"] == json!(true)).count(),
        "failureCount": failures.len(),
        "failureData": failures,
        "data": data,
    }))
}


pub fn export_creative_tabs(jar: &Path) -> Result<Json, String> {
    let registry = crate::registry::export_1_12_2(jar)?;
    let valid_item_names: std::collections::BTreeSet<String> = registry.items.iter().map(|item| item.name.clone()).collect();
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.ensure_initialized("vi")?;
    vm.call_method("vi", None, "c", "()V", Vec::new(), 0)?;
    vm.call_static("akg", "b", "()V", Vec::new(), 0)?;
    vm.ensure_initialized("akj")?;
    vm.call_static("alk", "g", "()V", Vec::new(), 0)?;
    let tabs_value = vm.get_static("ahp", "a", "[Lahp;")?;
    let tab_items = match tabs_value {
        Value::Array(items) => items.borrow().clone(),
        other => return Err(format!("CreativeTabs array is {other:?}")),
    };
    let item_id_by_name: BTreeMap<String, u16> = registry.items.iter().map(|item| (item.name.clone(), item.id)).collect();
    let mut unique_items: BTreeMap<usize, (u16, String, Value)> = BTreeMap::new();
    for (_, name, candidate) in &vm.captured_items {
        if let (Some(id), Value::Object(object)) = (item_id_by_name.get(name), candidate) {
            unique_items.entry(Rc::as_ptr(object) as usize).or_insert_with(|| (*id, name.clone(), candidate.clone()));
        }
    }
    let mut ordered_items: Vec<(u16, String, Value)> = unique_items.into_values().collect();
    ordered_items.sort_by_key(|(id, _, _)| *id);
    let mut data = Vec::new();
    let mut failures = Vec::new();
    for (index, tab) in tab_items.into_iter().enumerate() {
        if matches!(tab, Value::Null) {
            continue;
        }
        let label = match vm.call_method("ahp", Some(tab.clone()), "c", "()Ljava/lang/String;", Vec::new(), 0) {
            Ok(value) => value.as_string().unwrap_or_default(),
            Err(error) => {
                failures.push(format!("tab {index} label: {error}"));
                continue;
            }
        };
        let tab_name = vm.call_method("ahp", Some(tab.clone()), "f", "()Ljava/lang/String;", Vec::new(), 0)
            .ok().and_then(|value| value.as_string()).unwrap_or_default();
        let container = Value::Array(Rc::new(RefCell::new(Vec::new())));
        if label != "itemGroup.hotbar" {
            for (_, item_name, item_value) in &ordered_items {
                let item_class = match item_value {
                    Value::Object(object) => object.borrow().class.clone(),
                    _ => "ain".to_string(),
                };
                if let Err(error) = vm.call_method(&item_class, Some(item_value.clone()), "a", "(Lahp;Lfi;)V", vec![tab.clone(), container.clone()], 0) {
                    failures.push(format!("tab {index} {label} item {item_name}: {error}"));
                }
            }
        }
        let stack_values = match &container {
            Value::Array(array) => array.borrow().clone(),
            _ => Vec::new(),
        };
        let mut items = Vec::new();
        for stack in stack_values {
            let first = Vm::field_of(&stack, "first");
            let (item_name, item_id) = item_identity_for(&vm, &first, &valid_item_names);
            let metadata = Vm::field_i32(&stack, "meta");
            let count = Vm::field_i32(&stack, "count").max(1);
            if let Some(name) = item_name {
                let mut nbt: Option<String> = None;
                if let Some(potion) = Vm::field_of(&stack, "potion").as_string() {
                    nbt = Some(format!("{{Potion:\"{potion}\"}}"));
                } else if let Some(entity) = Vm::field_of(&stack, "entity").as_string() {
                    nbt = Some(format!("{{EntityTag:{{id:\"{entity}\"}}}}"));
                } else if let Some(enchantment) = Vm::field_of(&stack, "enchantment").as_string() {
                    let level = Vm::field_i32(&stack, "level").max(1);
                    let enchantment_id = Vm::field_i32(&stack, "enchantment_id");
                    let _ = enchantment;
                    nbt = Some(format!("{{StoredEnchantments:[{{lvl:{level}s,id:{enchantment_id}s}}]}}"));
                }
                items.push(json!({
                    "item": name,
                    "itemId": item_id,
                    "metadata": metadata,
                    "count": count,
                    "nbt": nbt,
                }));
            }
        }
        data.push(json!({
            "index": index,
            "label": label,
            "name": tab_name,
            "special": if label == "itemGroup.hotbar" { json!("hotbar_throws_in_vanilla") } else { Json::Null },
            "items": items,
        }));
    }
    Ok(json!({
        "tabs": data.len(),
        "items": data.iter().map(|tab| tab["items"].as_array().map(Vec::len).unwrap_or(0)).sum::<usize>(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": data,
    }))
}


fn vm_registry_values(vm: &mut Vm, registry: &Value) -> Result<Vec<Value>, String> {
    let class = match registry {
        Value::Object(object) => object.borrow().class.clone(),
        other => return Err(format!("registry expected object, got {other:?}")),
    };
    let iterator = vm.call_method(&class, Some(registry.clone()), "iterator", "()Ljava/util/Iterator;", Vec::new(), 0)?;
    let mut values = Vec::new();
    loop {
        let has_next = vm.call_method("fake/Iterator", Some(iterator.clone()), "hasNext", "()Z", Vec::new(), 0)?;
        if !has_next.as_bool().unwrap_or(false) {
            break;
        }
        values.push(vm.call_method("fake/Iterator", Some(iterator.clone()), "next", "()Ljava/lang/Object;", Vec::new(), 0)?);
    }
    Ok(values)
}

fn vm_enum_name(vm: &mut Vm, value: &Value) -> Result<String, String> {
    let class = match value {
        Value::Object(object) => object.borrow().class.clone(),
        other => return Err(format!("enum object expected, got {other:?}")),
    };
    let result = vm.call_method(&class, Some(value.clone()), "name", "()Ljava/lang/String;", Vec::new(), 0)?;
    result.as_string().ok_or_else(|| format!("{class}.name() returned {result:?}"))
}

fn mob_effect_unlocalized(letter: &str) -> Option<&'static str> {
    match letter {
        "a" => Some("effect.moveSpeed"),
        "b" => Some("effect.moveSlowdown"),
        "c" => Some("effect.digSpeed"),
        "d" => Some("effect.digSlowDown"),
        "e" => Some("effect.damageBoost"),
        "f" => Some("effect.heal"),
        "g" => Some("effect.harm"),
        "h" => Some("effect.jump"),
        "i" => Some("effect.confusion"),
        "j" => Some("effect.regeneration"),
        "k" => Some("effect.resistance"),
        "l" => Some("effect.fireResistance"),
        "m" => Some("effect.waterBreathing"),
        "n" => Some("effect.invisibility"),
        "o" => Some("effect.blindness"),
        "p" => Some("effect.nightVision"),
        "q" => Some("effect.hunger"),
        "r" => Some("effect.weakness"),
        "s" => Some("effect.poison"),
        "t" => Some("effect.wither"),
        "u" => Some("effect.healthBoost"),
        "v" => Some("effect.absorption"),
        "w" => Some("effect.saturation"),
        "x" => Some("effect.glowing"),
        "y" => Some("effect.levitation"),
        "z" => Some("effect.luck"),
        "A" => Some("effect.unluck"),
        _ => None,
    }
}

fn mob_effect_name(value: &Value) -> Result<String, String> {
    let Value::Object(object) = value else {
        return Err(format!("mob effect object expected, got {value:?}"));
    };
    let borrowed = object.borrow();
    if let Some(Value::Str(name)) = borrowed.fields.get("field") {
        if let Some(letter) = name.strip_prefix("mob_effect_") {
            if let Some(full) = mob_effect_unlocalized(letter) {
                return Ok(full.to_string());
            }
        }
        if name.starts_with("effect.") {
            return Ok(name.clone());
        }
    }
    for key in ["uz.e", "e"] {
        if let Some(Value::Str(name)) = borrowed.fields.get(key) {
            return Ok(name.clone());
        }
    }
    Err(format!("mob effect has no name: {:?}", borrowed.fields))
}

pub fn export_enchantments(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.ensure_initialized("vi")?;
    vm.call_method("vi", None, "c", "()V", Vec::new(), 0)?;
    vm.call_static("akg", "b", "()V", Vec::new(), 0)?;
    vm.ensure_initialized("akj")?;
    vm.call_static("alk", "g", "()V", Vec::new(), 0)?;
    let registry = vm.get_static("alk", "b", "Lfh;")?;
    let rows = vm_registry_values(&mut vm, &registry)?;
    let mut data = Vec::new();
    let mut failures = Vec::new();
    for row in rows {
        let id = Vm::field_of(&row, "__registry_id").as_int().unwrap_or(-1);
        let name = Vm::field_of(&row, "__registry_key").as_string().unwrap_or_default();
        let type_value = Vm::declared_field(&row, "alk", "c").unwrap_or(Value::Null);
        let rarity_value = Vm::declared_field(&row, "alk", "e").unwrap_or(Value::Null);
        let type_name = match vm_enum_name(&mut vm, &type_value) {
            Ok(text) => text,
            Err(error) => { failures.push(format!("enchantment {id} type: {error}")); continue; }
        };
        let rarity = match vm_enum_name(&mut vm, &rarity_value) {
            Ok(text) => text,
            Err(error) => { failures.push(format!("enchantment {id} rarity: {error}")); continue; }
        };
        let max_level = match vm.call_method("alk", Some(row.clone()), "b", "()I", Vec::new(), 0).and_then(|value| value.as_int().ok_or_else(|| "max level not int".to_string())) {
            Ok(value) => value,
            Err(error) => { failures.push(format!("enchantment {id} max level: {error}")); continue; }
        };
        let min_level = match vm.call_method("alk", Some(row.clone()), "f", "()I", Vec::new(), 0).and_then(|value| value.as_int().ok_or_else(|| "min level not int".to_string())) {
            Ok(value) => value,
            Err(error) => { failures.push(format!("enchantment {id} min level: {error}")); continue; }
        };
        let curse = match vm.call_method("alk", Some(row.clone()), "d", "()Z", Vec::new(), 0).and_then(|value| value.as_bool().ok_or_else(|| "curse not bool".to_string())) {
            Ok(value) => value,
            Err(error) => { failures.push(format!("enchantment {id} curse: {error}")); continue; }
        };
        let mut min_enchantability = Vec::new();
        let mut max_enchantability = Vec::new();
        let mut failed = false;
        for level in 1..=max_level {
            let min_value = vm.call_method("alk", Some(row.clone()), "a", "(I)I", vec![Value::Int(level)], 0);
            let max_value = vm.call_method("alk", Some(row.clone()), "b", "(I)I", vec![Value::Int(level)], 0);
            match (min_value, max_value) {
                (Ok(min_value), Ok(max_value)) => {
                    let Some(min_number) = min_value.as_int() else { failures.push(format!("enchantment {id} level {level} min not int")); failed = true; break; };
                    let Some(max_number) = max_value.as_int() else { failures.push(format!("enchantment {id} level {level} max not int")); failed = true; break; };
                    min_enchantability.push(min_number);
                    max_enchantability.push(max_number);
                }
                (min_value, max_value) => {
                    failures.push(format!("enchantment {id} level {level}: min={min_value:?} max={max_value:?}"));
                    failed = true;
                    break;
                }
            }
        }
        if failed {
            continue;
        }
        let mut slots = Vec::new();
        if let Value::Array(array) = Vm::declared_field(&row, "alk", "a").unwrap_or(Value::Null) {
            let mut slot_failed = false;
            for slot in array.borrow().iter() {
                match vm_enum_name(&mut vm, slot) {
                    Ok(text) => slots.push(text),
                    Err(error) => { failures.push(format!("enchantment {id} slot: {error}")); slot_failed = true; break; }
                }
            }
            if slot_failed {
                continue;
            }
        } else {
            failures.push(format!("enchantment {id} ({name}) slots missing"));
            continue;
        }
        data.push(json!({
            "id": id,
            "name": name,
            "type": type_name,
            "rarity": rarity,
            "minLevel": min_level,
            "maxLevel": max_level,
            "minEnchantability": min_enchantability,
            "maxEnchantability": max_enchantability,
            "curse": curse,
            "slots": slots,
        }));
    }
    data.sort_by_key(|row| row["id"].as_i64().unwrap_or(0));
    Ok(json!({
        "count": data.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": data,
    }))
}

pub fn export_potion_types(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.ensure_initialized("vi")?;
    vm.call_method("vi", None, "c", "()V", Vec::new(), 0)?;
    vm.call_static("akg", "b", "()V", Vec::new(), 0)?;
    let registry = vm.get_static("akg", "a", "Ley;")?;
    let rows = vm_registry_values(&mut vm, &registry)?;
    let mut data = Vec::new();
    let mut failures = Vec::new();
    for row in rows {
        let id = Vm::field_of(&row, "__registry_id").as_int().unwrap_or(-1);
        let name = Vm::field_of(&row, "__registry_key").as_string().unwrap_or_default();
        let effect_values = match Vm::declared_field(&row, "akg", "e").unwrap_or(Value::Null) {
            Value::Array(array) => array.borrow().clone(),
            _ => match vm.call_method("akg", Some(row.clone()), "a", "()Ljava/util/List;", Vec::new(), 0) {
                Ok(Value::Array(array)) => array.borrow().clone(),
                other => { failures.push(format!("potion {id} effects: {other:?}")); continue; }
            },
        };
        let mut effects = Vec::new();
        let mut failed = false;
        for effect in effect_values {
            let mob = Vm::declared_field(&effect, "va", "b").unwrap_or(Value::Null);
            let effect_name = match mob_effect_name(&mob) {
                Ok(text) => text,
                Err(error) => { failures.push(format!("potion {id} effect: {error}")); failed = true; break; }
            };
            let duration = vm.call_method("va", Some(effect.clone()), "b", "()I", Vec::new(), 0);
            let amplifier = vm.call_method("va", Some(effect.clone()), "c", "()I", Vec::new(), 0);
            let ambient = vm.call_method("va", Some(effect.clone()), "d", "()Z", Vec::new(), 0);
            let show_particles = vm.call_method("va", Some(effect.clone()), "e", "()Z", Vec::new(), 0);
            match (duration, amplifier, ambient, show_particles) {
                (Ok(duration), Ok(amplifier), Ok(ambient), Ok(show_particles)) => {
                    let (Some(duration), Some(amplifier), Some(ambient), Some(show_particles)) = (duration.as_int(), amplifier.as_int(), ambient.as_bool(), show_particles.as_bool()) else {
                        failures.push(format!("potion {id} effect fields have unexpected values"));
                        failed = true;
                        break;
                    };
                    effects.push(json!({
                        "effect": effect_name,
                        "duration": duration,
                        "amplifier": amplifier,
                        "ambient": ambient,
                        "showParticles": show_particles,
                    }));
                }
                (duration, amplifier, ambient, show_particles) => {
                    failures.push(format!("potion {id} effect methods: {duration:?} {amplifier:?} {ambient:?} {show_particles:?}"));
                    failed = true;
                    break;
                }
            }
        }
        if failed {
            continue;
        }
        let instant = effects.iter().any(|effect| matches!(effect["effect"].as_str(), Some("effect.heal" | "effect.harm")));
        data.push(json!({
            "id": id,
            "name": name,
            "instant": instant,
            "effects": effects,
        }));
    }
    data.sort_by_key(|row| row["id"].as_i64().unwrap_or(0));
    Ok(json!({
        "count": data.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": data,
    }))
}

#[cfg(test)]
mod biome_tests {
    use super::*;
    #[test]
    fn biomes_export_62_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_biomes(Path::new(&jar_path)).expect("biomes");
        assert_eq!(data["biomes"], 62);
        assert_eq!(data["data"][0]["name"], "Ocean");
        assert_eq!(data["data"][0]["tempCategory"], "OCEAN");
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_BIOMES") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read biome oracle");
        let rows = data["data"].as_array().expect("biome rows");
        assert_eq!(rows.len(), 62);
        for (row, line) in rows.iter().zip(text.lines()) {
            let parts: Vec<&str> = line.split('|').collect();
            assert_eq!(parts.len(), 8, "bad oracle line {line}");
            assert_eq!(row["id"].as_i64(), Some(parts[0].parse().unwrap()));
            assert_eq!(row["name"].as_str(), Some(parts[1]));
            for (key, expected) in [("temperature", parts[2]), ("rainfall", parts[3]), ("baseHeight", parts[4]), ("heightVariation", parts[5])] {
                let want: f64 = expected.parse().unwrap();
                let got = row[key].as_f64().unwrap();
                assert!((got - want).abs() < 1e-6, "{key}: got {got}, want {want}");
            }
            assert_eq!(row["waterColor"].as_i64(), Some(parts[6].parse().unwrap()));
            assert_eq!(row["tempCategory"].as_str(), Some(parts[7]));
        }
    }
}

#[cfg(test)]
mod biome_generation_tests {
    use super::*;
    #[test]
    fn biome_generation_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_biome_generation(Path::new(&jar_path)).expect("biome generation");
        assert_eq!(data["biomes"], 62);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("rows");
        assert_eq!(rows.len(), 62);
        let row = |name: &str| rows.iter().find(|row| row["name"] == name).unwrap_or_else(|| panic!("missing biome {name}"));
        let ocean = row("Ocean");
        assert_eq!(ocean["id"], 0);
        assert_eq!(ocean["topBlock"], "grass");
        assert_eq!(ocean["topMeta"], 0);
        assert_eq!(ocean["fillerBlock"], "dirt");
        assert_eq!(ocean["fillerMeta"], 0);
        assert_eq!(ocean["enableSnow"], false);
        assert_eq!(ocean["canRain"], true);
        assert_eq!(ocean["highHumidity"], false);
        let desert = row("Desert");
        assert_eq!(desert["topBlock"], "sand");
        assert_eq!(desert["fillerBlock"], "sand");
        assert_eq!(desert["canRain"], false);
        let mushroom = row("MushroomIsland");
        assert_eq!(mushroom["topBlock"], "mycelium");
        assert_eq!(mushroom["highHumidity"], true);
        let swamp = row("Swampland");
        assert_eq!(swamp["highHumidity"], true);
        let frozen = row("FrozenOcean");
        assert_eq!(frozen["enableSnow"], true);
        assert_eq!(frozen["canRain"], false);
        assert!(rows.iter().all(|row| row["class"].as_str().map(|v| !v.is_empty()).unwrap_or(false)));
        assert!(rows.iter().all(|row| row["decoratorClass"].as_str().map(|v| !v.is_empty()).unwrap_or(false)));

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_BIOME_GENERATION") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read biome generation oracle");
        let expected: Vec<String> = text.lines().filter(|line| !line.is_empty()).map(str::to_string).collect();
        assert_eq!(rows.len(), expected.len(), "biome generation oracle line count");
        for (index, (row, line)) in rows.iter().zip(expected.iter()).enumerate() {
            let got = format!(
                "OK|BIOME|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                row["id"],
                row["name"].as_str().unwrap(),
                row["class"].as_str().unwrap(),
                row["decoratorClass"].as_str().unwrap(),
                row["topBlock"].as_str().unwrap(),
                row["topMeta"],
                row["fillerBlock"].as_str().unwrap(),
                row["fillerMeta"],
                row["enableSnow"],
                row["canRain"],
                row["highHumidity"],
            );
            assert_eq!(&got, line, "biome generation oracle mismatch at line {}", index + 1);
        }
    }
}

#[cfg(test)]
mod biome_spawn_tests {
    use super::*;
    #[test]
    fn biome_spawns_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_biome_spawns(Path::new(&jar_path)).expect("biome spawns");
        assert_eq!(data["biomes"], 62);
        assert_eq!(data["spawnTypes"], json!(["MONSTER", "CREATURE", "AMBIENT", "WATER_CREATURE"]));
        let rows = data["data"].as_array().unwrap();
        let plains = rows.iter().find(|row| row["id"] == 1).expect("plains");
        let creatures = plains["spawns"]["CREATURE"].as_array().unwrap();
        let pigs = creatures.iter().find(|row| row["entity"] == "pig").unwrap_or_else(|| panic!("plains creatures: {creatures:?}"));
        assert_eq!(pigs["weight"], 10);
        assert_eq!(pigs["minCount"], 4);
        assert_eq!(pigs["maxCount"], 4);
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_BIOME_SPAWNS") else { return; };
        let oracle_text = std::fs::read_to_string(&oracle_path).expect("read spawn oracle");
        let mut got = Vec::new();
        for row in rows {
            let id = row["id"].as_i64().unwrap();
            for type_name in ["MONSTER", "CREATURE", "AMBIENT", "WATER_CREATURE"] {
                for spawn in row["spawns"][type_name].as_array().unwrap() {
                    got.push(format!(
                        "{}|{}|{}|{}|{}|{}",
                        id, type_name,
                        spawn["class"].as_str().unwrap_or(""),
                        spawn["weight"].as_i64().unwrap_or(0),
                        spawn["minCount"].as_i64().unwrap_or(0),
                        spawn["maxCount"].as_i64().unwrap_or(0),
                    ));
                }
            }
        }
        let want: Vec<String> = oracle_text.lines().map(str::to_string).collect();
        for (index, (left, right)) in got.iter().zip(want.iter()).enumerate() {
            assert_eq!(left, right, "spawn mismatch at row {index}");
        }
        assert_eq!(got.len(), want.len(), "spawn count mismatch");
    }
}

#[cfg(test)]
mod block_drop_tests {
    use super::*;
    #[test]
    fn block_drops_export_254_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_block_drops(Path::new(&jar_path)).expect("block drops");
        assert_eq!(data["blocks"], 254);
        assert_eq!(data["failureCount"], 0);
        assert!(data["randomized"].as_u64().unwrap() > 0);
        let rows = data["data"].as_array().unwrap();
        let stone = rows.iter().find(|row| row["name"] == "stone").unwrap();
        assert_eq!(stone["drops"][0]["item"], "cobblestone");
        let coal = rows.iter().find(|row| row["name"] == "coal_ore").unwrap();
        assert_eq!(coal["drops"][0]["item"], "coal");
        let diamond = rows.iter().find(|row| row["name"] == "diamond_ore").unwrap();
        assert_eq!(diamond["drops"][0]["item"], "diamond");
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_BLOCK_DROPS") else { return; };
        let oracle_text = std::fs::read_to_string(&oracle_path).expect("read drop oracle");
        let oracle_by_id: BTreeMap<i64, &str> = oracle_text
            .lines()
            .filter_map(|line| {
                let id = line.split('|').next()?.parse::<i64>().ok()?;
                Some((id, line))
            })
            .collect();
        assert_eq!(oracle_by_id.len(), 256);
        for row in rows {
            let row_id = row["id"].as_i64().unwrap();
            let line = oracle_by_id.get(&row_id).unwrap_or_else(|| panic!("missing oracle row for block {row_id}"));
            let parts: Vec<&str> = line.split('|').collect();
            assert_eq!(parts.len(), 4, "bad oracle line {line}");
            let id: i64 = parts[0].parse().unwrap();
            let item_id: i64 = parts[1].parse().unwrap();
            let damage: i64 = parts[2].parse().unwrap();
            let quantity: i64 = parts[3].parse().unwrap();
            assert_eq!(row["id"].as_i64(), Some(id));
            let drops = row["drops"].as_array().unwrap();
            if item_id == 0 || quantity <= 0 {
                assert!(drops.is_empty(), "block {id} ({}) should not drop: {drops:?}", row["name"]);
            } else {
                assert_eq!(drops.len(), 1, "block {id} ({}) drops: {drops:?} (oracle item {item_id})", row["name"]);
                assert_eq!(drops[0]["itemId"].as_i64(), Some(item_id), "block {id} item");
                assert_eq!(drops[0]["metadata"].as_i64(), Some(damage), "block {id} metadata");
                assert_eq!(drops[0]["quantity"].as_i64(), Some(quantity), "block {id} quantity");
            }
        }
    }
}

#[cfg(test)]
mod creative_tab_tests {
    use super::*;

    #[test]
    fn creative_tabs_export_12_tabs_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_creative_tabs(Path::new(&jar_path)).expect("creative tabs");
        assert_eq!(data["tabs"], 12);
        assert_eq!(data["items"], 1726);
        assert_eq!(data["failureCount"], 0, "creative tab failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("creative tab rows");
        let expected_counts = [197usize, 179, 39, 18, 0, 890, 128, 34, 35, 87, 119, 0];
        assert_eq!(rows.len(), expected_counts.len());
        for (index, row) in rows.iter().enumerate() {
            assert_eq!(row["index"].as_u64(), Some(index as u64));
            assert_eq!(row["items"].as_array().expect("tab items").len(), expected_counts[index], "tab {index} count");
        }
        assert_eq!(rows[0]["label"], "itemGroup.buildingBlocks");
        assert_eq!(rows[0]["items"][0]["item"], "stone");
        assert_eq!(rows[0]["items"][0]["metadata"], 0);
        assert_eq!(rows[4]["special"], "hotbar_throws_in_vanilla");
        assert_eq!(rows[10]["label"], "itemGroup.brewing");
        assert_eq!(rows[10]["items"][0]["item"], "ghast_tear");
        assert_eq!(rows[10]["items"][1]["item"], "potion");
        assert_eq!(rows[10]["items"][1]["nbt"], "{Potion:\"minecraft:water\"}");
        let search = rows[5]["items"].as_array().expect("search items");
        assert!(search.iter().any(|item| item["item"] == "spawn_egg" && item["nbt"] == "{EntityTag:{id:\"minecraft:pig\"}}"));
        assert!(search.iter().any(|item| item["item"] == "enchanted_book" && item["nbt"].as_str().map(|tag| tag.starts_with("{StoredEnchantments:")).unwrap_or(false)));
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_CREATIVE_TABS") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read creative tab oracle");
        let mut oracle: Vec<(String, usize, Vec<(i64, i64, i64, Option<String>)>)> = Vec::new();
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("TAB ") {
                let mut parts = rest.split_whitespace();
                let index: usize = parts.next().expect("tab index").parse().expect("tab index");
                let label = parts.next().expect("tab label").to_string();
                let count: usize = parts.next().expect("tab count").parse().expect("tab count");
                assert_eq!(index, oracle.len(), "oracle tab index");
                oracle.push((label, count, Vec::new()));
            } else if let Some(rest) = line.strip_prefix("ERR ") {
                let mut parts = rest.split_whitespace();
                let index: usize = parts.next().expect("err index").parse().expect("err index");
                let label = parts.next().expect("err label").to_string();
                assert_eq!(index, oracle.len(), "oracle err index");
                oracle.push((label, 0, Vec::new()));
            } else if let Some(rest) = line.strip_prefix("I ") {
                let (left, tag) = match rest.split_once('\t') {
                    Some((left, tag)) => (left, tag.trim()),
                    None => (rest, ""),
                };
                let parts: Vec<&str> = left.split_whitespace().collect();
                assert!(parts.len() >= 4, "bad oracle item line {line}");
                let index: usize = parts[0].parse().expect("item tab");
                assert_eq!(index + 1, oracle.len(), "oracle item tab order");
                let nbt = if tag.is_empty() { None } else { Some(tag.to_string()) };
                oracle[index].2.push((
                    parts[1].parse().expect("item id"),
                    parts[2].parse().expect("item meta"),
                    parts[3].parse().expect("item count"),
                    nbt,
                ));
            }
        }
        assert_eq!(oracle.len(), rows.len(), "oracle tab count");
        for (index, (row, (label, count, expected))) in rows.iter().zip(oracle.iter()).enumerate() {
            assert_eq!(row["index"].as_u64(), Some(index as u64));
            assert_eq!(row["label"].as_str(), Some(label.as_str()), "tab {index} label");
            let items = row["items"].as_array().expect("tab items");
            assert_eq!(items.len(), *count, "tab {index} count");
            assert_eq!(items.len(), expected.len(), "tab {index} oracle items");
            for (slot, (got, (id, meta, item_count, nbt))) in items.iter().zip(expected.iter()).enumerate() {
                assert_eq!(got["itemId"].as_i64(), Some(*id), "tab {index} slot {slot} itemId");
                assert_eq!(got["metadata"].as_i64(), Some(*meta), "tab {index} slot {slot} metadata");
                assert_eq!(got["count"].as_i64(), Some(*item_count), "tab {index} slot {slot} count");
                assert_eq!(got["nbt"].as_str().map(str::to_string), *nbt, "tab {index} slot {slot} nbt");
            }
        }
    }
}


fn potion_key_for(value: &Value) -> Option<String> {
    match value {
        Value::Object(object) => object.borrow().fields.get("__registry_key").and_then(|field| match field {
            Value::Str(text) => Some(text.clone()),
            _ => None,
        }),
        _ => None,
    }
}

fn ingredient_stack_text(vm: &Vm, stack: &Value) -> Result<String, String> {
    let item = Vm::declared_field(stack, "aip", "e")
        .or_else(|_| Vm::declared_field(stack, "aip", "first"))
        .unwrap_or(Value::Null);
    let name = match &item {
        Value::Object(target) => vm.captured_items.iter().find_map(|(_, name, candidate)| match candidate {
            Value::Object(object) if Rc::ptr_eq(object, target) => Some(name.clone()),
            _ => None,
        }),
        _ => None,
    }.ok_or_else(|| format!("ingredient stack has unknown item: {stack:?}"))?;
    let meta = match Vm::declared_field(stack, "aip", "h") {
        Ok(value) => value.as_int().unwrap_or_else(|| Vm::field_i32(stack, "meta")),
        Err(_) => Vm::field_i32(stack, "meta"),
    };
    Ok(format!("{meta}:minecraft:{name}"))
}

fn ingredient_text(vm: &mut Vm, ingredient: &Value) -> Result<String, String> {
    let stacks = vm.call_method("akq", Some(ingredient.clone()), "a", "()[Laip;", Vec::new(), 0)?;
    let Value::Array(array) = stacks else {
        return Err(format!("Ingredient.a() returned {stacks:?}"));
    };
    if array.borrow().is_empty() {
        return Err(format!("empty ingredient {ingredient:?}"));
    }
    let mut out = Vec::new();
    for stack in array.borrow().iter() {
        out.push(ingredient_stack_text(vm, stack)?);
    }
    Ok(out.join(","))
}

fn mix_entry_parts(entry: &Value) -> Result<(Value, Value, Value), String> {
    let input = Vm::declared_field(entry, "akh$a", "a").unwrap_or(Value::Null);
    let ingredient = Vm::declared_field(entry, "akh$a", "b").unwrap_or(Value::Null);
    let output = Vm::declared_field(entry, "akh$a", "c").unwrap_or(Value::Null);
    Ok((input, ingredient, output))
}

fn item_object_name(vm: &Vm, value: &Value) -> Option<String> {
    vm.captured_items.iter().find_map(|(_, name, candidate)| match (value, candidate) {
        (Value::Object(target), Value::Object(object)) if Rc::ptr_eq(target, object) => Some(name.clone()),
        _ => None,
    })
}

pub fn export_brewing_recipes(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.ensure_initialized("vi")?;
    vm.call_method("vi", None, "c", "()V", Vec::new(), 0)?;
    vm.call_static("akg", "b", "()V", Vec::new(), 0)?;
    vm.ensure_initialized("akj")?;
    vm.call_static("akh", "a", "()V", Vec::new(), 0)?;
    let mixes_value = vm.get_static("akh", "a", "Ljava/util/List;")?;
    let conv_value = vm.get_static("akh", "b", "Ljava/util/List;")?;
    let ing_value = vm.get_static("akh", "c", "Ljava/util/List;")?;
    let list_values = |value: Value, label: &str| -> Result<Vec<Value>, String> {
        match value {
            Value::Array(array) => Ok(array.borrow().clone()),
            other => Err(format!("{label} is not array: {other:?}")),
        }
    };
    let mix_entries = list_values(mixes_value, "brewing mixes")?;
    let conv_entries = list_values(conv_value, "brewing conversions")?;
    let ing_entries = list_values(ing_value, "brewing ingredients")?;
    let mut failures = Vec::new();
    let item_class = |value: &Value| -> Option<String> {
        match value {
            Value::Object(object) if object.borrow().class == "ain" => Some("item".into()),
            Value::Object(object) if object.borrow().class == "akg" => Some("potion".into()),
            _ => None,
        }
    };
    let mut mixes = Vec::new();
    for (index, entry) in mix_entries.iter().enumerate() {
        let (input, ingredient, output) = match mix_entry_parts(entry) {
            Ok(parts) => parts,
            Err(error) => { failures.push(format!("mix {index}: {error}")); continue; }
        };
        let input_text = match potion_key_for(&input) {
            Some(name) => name,
            None => match item_class(&input) {
                Some(_) => match item_object_name(&vm, &input) {
                    Some(name) => format!("item:{name}"),
                    None => { failures.push(format!("mix {index}: unknown input {input:?}")); continue; }
                },
                None => { failures.push(format!("mix {index}: unsupported input {input:?}")); continue; }
            },
        };
        let ingredient_text_value = match ingredient_text(&mut vm, &ingredient) {
            Ok(text) => text,
            Err(error) => { failures.push(format!("mix {index} ingredient: {error}")); continue; }
        };
        let output_text = match potion_key_for(&output) {
            Some(name) => name,
            None => match item_class(&output) {
                Some(_) => match item_object_name(&vm, &output) {
                    Some(name) => format!("item:{name}"),
                    None => { failures.push(format!("mix {index}: unknown output {output:?}")); continue; }
                },
                None => { failures.push(format!("mix {index}: unsupported output {output:?}")); continue; }
            },
        };
        mixes.push(json!({
            "input": input_text,
            "ingredient": ingredient_text_value,
            "output": output_text,
        }));
    }
    let mut conversions = Vec::new();
    for (index, entry) in conv_entries.iter().enumerate() {
        let (input, ingredient, output) = match mix_entry_parts(entry) {
            Ok(parts) => parts,
            Err(error) => { failures.push(format!("conversion {index}: {error}")); continue; }
        };
        let input_name = item_object_name(&vm, &input).map(|name| format!("minecraft:{name}")).ok_or_else(|| format!("unknown input item {input:?}"));
        let output_name = item_object_name(&vm, &output).map(|name| format!("minecraft:{name}")).ok_or_else(|| format!("unknown output item {output:?}"));
        let ingredient_text_value = ingredient_text(&mut vm, &ingredient);
        match (input_name, ingredient_text_value, output_name) {
            (Ok(input_text), Ok(ingredient_text_value), Ok(output_text)) => conversions.push(json!({
                "inputItem": input_text,
                "ingredient": ingredient_text_value,
                "outputItem": output_text,
            })),
            (input_name, ingredient_text_value, output_name) => failures.push(format!("conversion {index}: input={input_name:?} ingredient={ingredient_text_value:?} output={output_name:?}")),
        }
    }
    let mut ingredients = Vec::new();
    for (index, ingredient) in ing_entries.iter().enumerate() {
        match ingredient_text(&mut vm, ingredient) {
            Ok(text) => ingredients.push(text),
            Err(error) => failures.push(format!("ingredient {index}: {error}")),
        }
    }
    Ok(json!({
        "mixes": mixes.len(),
        "conversions": conversions.len(),
        "ingredients": ingredients.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "mixData": mixes,
        "conversionData": conversions,
        "ingredientData": ingredients,
    }))
}

pub fn export_fuel_values(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    let items: Vec<(u16, String, Value)> = vm.captured_items.clone();
    let mut data = Vec::new();
    let mut failures = Vec::new();
    for (id, name, item) in &items {
        for meta in 0..16 {
            let stack = Value::Object(Rc::new(RefCell::new(Object {
                class: "aip".to_string(),
                fields: BTreeMap::from([
                    ("aip.first".to_string(), item.clone()),
                    ("aip.count".to_string(), Value::Int(1)),
                    ("aip.meta".to_string(), Value::Int(meta)),
                ]),
            })));
            match vm.call_static("avu", "b", "(Laip;)I", vec![stack], 0) {
                Ok(value) => {
                    if let Some(burn) = value.as_int() {
                        if burn > 0 {
                            data.push(json!({
                                "id": id,
                                "item": name,
                                "meta": meta,
                                "burnTime": burn,
                            }));
                        }
                    } else {
                        failures.push(format!("{name}:{meta}: burn time not int: {value:?}"));
                    }
                }
                Err(error) => failures.push(format!("{name}:{meta}: {error}")),
            }
        }
    }
    Ok(json!({
        "items": items.len(),
        "probes": items.len() * 16,
        "count": data.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": data,
    }))
}

#[cfg(test)]
mod gameplay_registry_tests {
    use super::*;

    #[test]
    fn enchantments_export_30_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_enchantments(Path::new(&jar_path)).expect("enchantments");
        assert_eq!(data["count"], 30, "failures: {}", data["failures"]);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("enchantment rows");
        let protection = &rows[0];
        assert_eq!(protection["name"], "minecraft:protection");
        assert_eq!(protection["type"], "ARMOR");
        assert_eq!(protection["rarity"], "COMMON");
        assert_eq!(protection["maxLevel"], 4);
        assert_eq!(protection["minEnchantability"], json!([1, 12, 23, 34]));
        assert_eq!(protection["maxEnchantability"], json!([12, 23, 34, 45]));
        assert_eq!(protection["slots"], json!(["HEAD", "CHEST", "LEGS", "FEET"]));
        let mending = rows.iter().find(|row| row["name"] == "minecraft:mending").expect("mending");
        assert_eq!(mending["id"], 70);
        assert_eq!(mending["curse"], false);
        assert_eq!(mending["type"], "BREAKABLE");
        assert_eq!(mending["slots"], json!(["MAINHAND", "OFFHAND", "FEET", "LEGS", "CHEST", "HEAD"]));
        let binding = rows.iter().find(|row| row["name"] == "minecraft:binding_curse").expect("binding_curse");
        assert_eq!(binding["curse"], true);
        assert_eq!(binding["type"], "WEARABLE");
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_ENCHANTMENTS") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read enchantment oracle");
        let mut got = Vec::new();
        for row in rows {
            let min: Vec<String> = row["minEnchantability"].as_array().unwrap().iter().map(|v| v.to_string()).collect();
            let max: Vec<String> = row["maxEnchantability"].as_array().unwrap().iter().map(|v| v.to_string()).collect();
            let slots: Vec<String> = row["slots"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
            got.push(format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                row["id"], row["name"].as_str().unwrap(), row["type"].as_str().unwrap(), row["rarity"].as_str().unwrap(),
                row["minLevel"], row["maxLevel"], min.join(","), max.join(","), row["curse"], slots.join(",")
            ));
        }
        let want: Vec<String> = text.lines().map(str::to_string).collect();
        for (index, (left, right)) in got.iter().zip(want.iter()).enumerate() {
            assert_eq!(left, right, "enchantment mismatch at row {index}");
        }
        assert_eq!(got.len(), want.len(), "enchantment count mismatch");
    }

    #[test]
    fn potion_types_export_37_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_potion_types(Path::new(&jar_path)).expect("potion types");
        assert_eq!(data["count"], 37, "failures: {}", data["failures"]);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("potion rows");
        assert_eq!(rows[0]["name"], "minecraft:empty");
        assert_eq!(rows[0]["effects"], json!([]));
        let water = rows.iter().find(|row| row["name"] == "minecraft:water").expect("water");
        assert_eq!(water["instant"], false);
        let healing = rows.iter().find(|row| row["name"] == "minecraft:healing").expect("healing");
        assert_eq!(healing["instant"], true);
        assert_eq!(healing["effects"][0]["effect"], "effect.heal");
        assert_eq!(healing["effects"][0]["duration"], 1);
        assert_eq!(healing["effects"][0]["amplifier"], 0);
        let strength = rows.iter().find(|row| row["name"] == "minecraft:strong_strength").expect("strong_strength");
        assert_eq!(strength["effects"][0]["effect"], "effect.damageBoost");
        assert_eq!(strength["effects"][0]["duration"], 1800);
        assert_eq!(strength["effects"][0]["amplifier"], 1);
        assert_eq!(strength["effects"][0]["showParticles"], true);
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_POTION_TYPES") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read potion oracle");
        let mut got = Vec::new();
        for row in rows {
            let mut effects = Vec::new();
            for effect in row["effects"].as_array().unwrap() {
                effects.push(format!(
                    "{}:{}:{}:{}:{}",
                    effect["effect"].as_str().unwrap(), effect["duration"], effect["amplifier"], effect["ambient"], effect["showParticles"]
                ));
            }
            got.push(format!(
                "{}|{}|{}|{}",
                row["id"], row["name"].as_str().unwrap(), row["instant"], effects.join(";")
            ));
        }
        let want: Vec<String> = text.lines().map(str::to_string).collect();
        for (index, (left, right)) in got.iter().zip(want.iter()).enumerate() {
            assert_eq!(left, right, "potion mismatch at row {index}");
        }
        assert_eq!(got.len(), want.len(), "potion count mismatch");
    }
}

#[cfg(test)]
mod brewing_tests {
    use super::*;

    #[test]
    fn brewing_recipes_export_49_mixes_2_conversions_3_ingredients() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_brewing_recipes(Path::new(&jar_path)).expect("brewing recipes");
        assert_eq!(data["mixes"], 49, "failures: {}", data["failures"]);
        assert_eq!(data["conversions"], 2, "failures: {}", data["failures"]);
        assert_eq!(data["ingredients"], 3, "failures: {}", data["failures"]);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let mixes = data["mixData"].as_array().expect("mixes");
        let awkward = mixes.iter().find(|row| row["ingredient"] == "0:minecraft:nether_wart").expect("nether wart mix");
        assert_eq!(awkward["input"], "minecraft:water");
        assert_eq!(awkward["output"], "minecraft:awkward");
        let healing = mixes.iter().find(|row| row["input"] == "minecraft:awkward" && row["ingredient"] == "0:minecraft:speckled_melon").expect("healing mix");
        assert_eq!(healing["output"], "minecraft:healing");
        let conv = data["conversionData"].as_array().expect("conversions");
        assert_eq!(conv[0]["inputItem"], "minecraft:potion");
        assert_eq!(conv[0]["ingredient"], "0:minecraft:gunpowder");
        assert_eq!(conv[0]["outputItem"], "minecraft:splash_potion");
        assert_eq!(conv[1]["outputItem"], "minecraft:lingering_potion");
        assert_eq!(data["ingredientData"], json!(["0:minecraft:potion", "0:minecraft:splash_potion", "0:minecraft:lingering_potion"]));
        let Ok(mix_oracle) = std::env::var("MC_1122_ORACLE_BREWING_MIXES") else { return; };
        let mix_text = std::fs::read_to_string(&mix_oracle).expect("read mixes oracle");
        let got_mixes: Vec<String> = mixes.iter().map(|row| format!("{}|{}|{}", row["input"].as_str().unwrap(), row["ingredient"].as_str().unwrap(), row["output"].as_str().unwrap())).collect();
        let want_mixes: Vec<String> = mix_text.lines().map(str::to_string).collect();
        for (index, (left, right)) in got_mixes.iter().zip(want_mixes.iter()).enumerate() {
            assert_eq!(left, right, "mix mismatch at row {index}");
        }
        assert_eq!(got_mixes.len(), want_mixes.len(), "mix row count mismatch");
        let conv_oracle = std::env::var("MC_1122_ORACLE_BREWING_CONVERSIONS").expect("missing conversions oracle env");
        let conv_text = std::fs::read_to_string(&conv_oracle).expect("read conversions oracle");
        let got_conv: Vec<String> = conv.iter().map(|row| format!("{}|{}|{}", row["inputItem"].as_str().unwrap(), row["ingredient"].as_str().unwrap(), row["outputItem"].as_str().unwrap())).collect();
        let want_conv: Vec<String> = conv_text.lines().map(str::to_string).collect();
        assert_eq!(got_conv, want_conv, "conversion mismatch");
        let ing_oracle = std::env::var("MC_1122_ORACLE_BREWING_INGREDIENTS").expect("missing ingredients oracle env");
        let ing_text = std::fs::read_to_string(&ing_oracle).expect("read ingredients oracle");
        let got_ing: Vec<String> = data["ingredientData"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        let want_ing: Vec<String> = ing_text.lines().map(str::to_string).collect();
        assert_eq!(got_ing, want_ing, "ingredient mismatch");
    }
}
#[cfg(test)]
mod fuel_tests {
    use super::*;

    #[test]
    fn fuel_values_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_fuel_values(Path::new(&jar_path)).expect("fuel values");
        assert_eq!(data["items"], 411);
        assert_eq!(data["probes"], 6576);
        assert_eq!(data["count"], 1040, "failures: {}", data["failures"]);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("fuel rows");
        let find = |name: &str, meta: i64| rows.iter().find(|row| row["item"] == name && row["meta"] == meta).unwrap_or_else(|| panic!("missing {name}:{meta}"));
        assert_eq!(find("coal", 0)["burnTime"], 1600);
        assert_eq!(find("coal_block", 0)["burnTime"], 16000);
        assert_eq!(find("planks", 5)["burnTime"], 300);
        assert_eq!(find("lava_bucket", 0)["burnTime"], 20000);
        assert_eq!(find("wooden_sword", 0)["burnTime"], 200);
        assert_eq!(find("stick", 0)["burnTime"], 100);
        assert_eq!(find("blaze_rod", 0)["burnTime"], 2400);
        assert_eq!(find("sapling", 0)["burnTime"], 100);
        assert!(rows.iter().all(|row| row["id"].as_u64().is_some() && row["burnTime"].as_i64().unwrap_or(0) > 0));
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_FUEL") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read fuel oracle");
        let mut expected: Vec<String> = text
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_string)
            .collect();
        expected.sort();
        let mut got: Vec<String> = rows
            .iter()
            .map(|row| format!("{}|{}|{}", row["item"].as_str().unwrap(), row["meta"], row["burnTime"]))
            .collect();
        got.sort();
        assert_eq!(got.len(), expected.len(), "fuel row count");
        for (index, (left, right)) in got.iter().zip(expected.iter()).enumerate() {
            assert_eq!(left, right, "fuel row {index}");
        }
    }
}
pub fn export_mob_effects(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.call_static("uz", "k", "()V", Vec::new(), 0)?;
    let registry = vm.get_static("uz", "b", "Lfh;")?;
    let rows = vm_registry_values(&mut vm, &registry)?;
    let attribute_fields = [
        ("a", "minecraft:generic.maxHealth"),
        ("b", "minecraft:generic.followRange"),
        ("c", "minecraft:generic.knockbackResistance"),
        ("d", "minecraft:generic.movementSpeed"),
        ("e", "minecraft:generic.flyingSpeed"),
        ("f", "minecraft:generic.attackDamage"),
        ("g", "minecraft:generic.attackSpeed"),
        ("h", "minecraft:generic.armor"),
        ("i", "minecraft:generic.armorToughness"),
        ("j", "minecraft:generic.luck"),
    ];
    let mut attribute_names: HashMap<String, String> = HashMap::new();
    let mut attribute_failures = Vec::new();
    for (field, name) in attribute_fields {
        match vm.get_static("adh", field, "Lwc;") {
            Ok(attribute) => {
                attribute_names.insert(map_lookup_key(Some(&attribute)), name.to_string());
            }
            Err(error) => attribute_failures.push(format!("adh.{field}: {error}")),
        }
    }
    let to_f64 = |value: &Value| -> Option<f64> {
        match value {
            Value::Double(number) => Some(*number),
            Value::Float(number) => Some(*number as f64),
            Value::Int(number) => Some(*number as f64),
            Value::Long(number) => Some(*number as f64),
            _ => None,
        }
    };
    let mut data = Vec::new();
    let mut failures = Vec::new();
    for row in rows {
        let id = Vm::field_of(&row, "__registry_id").as_int().unwrap_or(-1);
        let name = Vm::field_of(&row, "__registry_key").as_string().unwrap_or_default();
        let bad_effect = Vm::declared_field(&row, "uz", "c").ok().and_then(|value| value.as_bool()).unwrap_or(false);
        let liquid_color = match Vm::declared_field(&row, "uz", "d").and_then(|value| value.as_int().ok_or_else(|| "liquid color not int".to_string())) {
            Ok(value) => value,
            Err(error) => { failures.push(format!("effect {id} liquidColor: {error}")); continue; }
        };
        let localized_name = match Vm::declared_field(&row, "uz", "e").and_then(|value| value.as_string().ok_or_else(|| "name not string".to_string())) {
            Ok(value) => value,
            Err(error) => { failures.push(format!("effect {id} name: {error}")); continue; }
        };
        let status_icon = match Vm::declared_field(&row, "uz", "f").and_then(|value| value.as_int().ok_or_else(|| "status icon not int".to_string())) {
            Ok(value) => value,
            Err(error) => { failures.push(format!("effect {id} statusIcon: {error}")); continue; }
        };
        let effectiveness = match Vm::declared_field(&row, "uz", "g").ok().and_then(|value| to_f64(&value)) {
            Some(value) => value,
            None => { failures.push(format!("effect {id} effectiveness missing")); continue; }
        };
        let beneficial = Vm::declared_field(&row, "uz", "h").ok().and_then(|value| value.as_bool()).unwrap_or(false);
        let instant = match vm.call_method("uz", Some(row.clone()), "b", "()Z", Vec::new(), 0) {
            Ok(value) => value.as_bool().unwrap_or(false),
            Err(error) => { failures.push(format!("effect {id} instant: {error}")); continue; }
        };
        let mut modifiers = Vec::new();
        let mut modifiers_failed = false;
        if let Ok(Value::Map(map)) = Vm::declared_field(&row, "uz", "a") {
            for (key, modifier) in map.borrow().iter() {
                let attribute = match attribute_names.get(key) {
                    Some(attribute) => attribute.clone(),
                    None => { failures.push(format!("effect {id} unknown attribute key {key}")); modifiers_failed = true; break; }
                };
                let amount = match Vm::declared_field(modifier, "we", "a").ok().and_then(|value| to_f64(&value)) {
                    Some(value) => value,
                    None => { failures.push(format!("effect {id} modifier amount")); modifiers_failed = true; break; }
                };
                let operation = match Vm::declared_field(modifier, "we", "b").and_then(|value| value.as_int().ok_or_else(|| "operation not int".to_string())) {
                    Ok(value) => value,
                    Err(error) => { failures.push(format!("effect {id} modifier operation: {error}")); modifiers_failed = true; break; }
                };
                let modifier_name = match Vm::declared_field(modifier, "we", "c").and_then(|value| value.as_string().ok_or_else(|| "modifier name not string".to_string())) {
                    Ok(value) => value,
                    Err(error) => { failures.push(format!("effect {id} modifier name: {error}")); modifiers_failed = true; break; }
                };
                let uuid = match Vm::declared_field(modifier, "we", "d").ok().and_then(|value| Vm::declared_field(&value, "java/util/UUID", "value").ok()).and_then(|value| value.as_string()) {
                    Some(value) => value.to_ascii_lowercase(),
                    None => { failures.push(format!("effect {id} modifier uuid")); modifiers_failed = true; break; }
                };
                let serialize = Vm::declared_field(modifier, "we", "e").ok().and_then(|value| value.as_bool()).unwrap_or(true);
                let mut effective_amount = |amplifier: i32| -> Result<f64, String> {
                    let value = vm.call_method(
                        "uz",
                        Some(row.clone()),
                        "a",
                        "(ILwe;)D",
                        vec![Value::Int(amplifier), modifier.clone()],
                        0,
                    )?;
                    to_f64(&value).ok_or_else(|| format!("amount for amplifier {amplifier} not numeric: {value:?}"))
                };
                let (effective_level1, effective_level2) = match (effective_amount(0), effective_amount(1)) {
                    (Ok(level1), Ok(level2)) => (level1, level2),
                    (level1, level2) => { failures.push(format!("effect {id} effective amount: {level1:?} {level2:?}")); modifiers_failed = true; break; }
                };
                modifiers.push(json!({
                    "attribute": attribute,
                    "uuid": uuid,
                    "name": modifier_name,
                    "baseAmount": amount,
                    "operation": operation,
                    "serialize": serialize,
                    "effectiveAmountLevel1": effective_level1,
                    "effectiveAmountLevel2": effective_level2,
                }));
            }
        } else {
            failures.push(format!("effect {id} attribute map missing")); continue;
        }
        if modifiers_failed { continue; }
        modifiers.sort_by(|left, right| {
            (left["attribute"].as_str(), left["uuid"].as_str()).cmp(&(right["attribute"].as_str(), right["uuid"].as_str()))
        });
        data.push(json!({
            "id": id,
            "name": name,
            "localizedName": localized_name,
            "liquidColor": liquid_color,
            "isBadEffect": bad_effect,
            "beneficial": beneficial,
            "instant": instant,
            "statusIconIndex": status_icon,
            "effectiveness": effectiveness,
            "attributeModifiers": modifiers,
        }));
    }
    data.sort_by_key(|row| row["id"].as_i64().unwrap_or(0));
    Ok(json!({
        "count": data.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "attributeFailures": attribute_failures,
        "data": data,
    }))
}

#[cfg(test)]
mod mob_effect_tests {
    use super::*;

    #[test]
    fn mob_effects_export_27_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_mob_effects(Path::new(&jar_path)).expect("mob effects");
        assert_eq!(data["attributeFailures"].as_array().map(|items| items.len()), Some(0));
        assert_eq!(data["count"], 27, "failures: {}", data["failures"]);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("effect rows");
        let speed = &rows[0];
        assert_eq!(speed["id"], 1);
        assert_eq!(speed["name"], "minecraft:speed");
        assert_eq!(speed["localizedName"], "effect.moveSpeed");
        assert_eq!(speed["liquidColor"], 8171462);
        assert_eq!(speed["isBadEffect"], false);
        assert_eq!(speed["beneficial"], true);
        assert_eq!(speed["instant"], false);
        assert_eq!(speed["statusIconIndex"], 0);
        assert_eq!(speed["effectiveness"], 1.0);
        assert_eq!(speed["attributeModifiers"][0]["attribute"], "minecraft:generic.movementSpeed");
        assert_eq!(speed["attributeModifiers"][0]["operation"], 2);
        assert_eq!(speed["attributeModifiers"][0]["uuid"], "91aeaa56-376b-4498-935b-2f7f68070635");
        let sleep = rows.iter().find(|row| row["name"] == "minecraft:slowness").expect("slowness");
        assert_eq!(sleep["isBadEffect"], true);
        assert_eq!(sleep["beneficial"], false);
        assert_eq!(sleep["effectiveness"], 0.5);
        let heal = rows.iter().find(|row| row["name"] == "minecraft:instant_health").expect("heal");
        assert_eq!(heal["instant"], true);
        assert_eq!(heal["beneficial"], true);
        assert_eq!(heal["statusIconIndex"], -1);
        let hunger = rows.iter().find(|row| row["name"] == "minecraft:hunger").expect("hunger");
        assert_eq!(hunger["effectiveness"], 0.5);
        let luck = rows.iter().find(|row| row["name"] == "minecraft:luck").expect("luck");
        assert_eq!(luck["attributeModifiers"][0]["attribute"], "minecraft:generic.luck");
        assert_eq!(luck["attributeModifiers"][0]["effectiveAmountLevel1"], 1.0);
        let strength = rows.iter().find(|row| row["name"] == "minecraft:strength").expect("strength");
        assert_eq!(strength["attributeModifiers"][0]["attribute"], "minecraft:generic.attackDamage");
        assert_eq!(strength["attributeModifiers"][0]["baseAmount"], 0.0);
        assert_eq!(strength["attributeModifiers"][0]["effectiveAmountLevel1"], 3.0);
        assert_eq!(strength["attributeModifiers"][0]["effectiveAmountLevel2"], 6.0);
        let weakness = rows.iter().find(|row| row["name"] == "minecraft:weakness").expect("weakness");
        assert_eq!(weakness["attributeModifiers"][0]["baseAmount"], 0.0);
        assert_eq!(weakness["attributeModifiers"][0]["effectiveAmountLevel1"], -4.0);
        assert_eq!(weakness["attributeModifiers"][0]["effectiveAmountLevel2"], -8.0);
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_MOB_EFFECTS") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read mob effect oracle");
        let expected: Vec<String> = text
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_string)
            .collect();
        let mut got: Vec<String> = rows
            .iter()
            .map(|row| {
                let modifiers: Vec<String> = row["attributeModifiers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|modifier| format!(
                        "{}:{}:{}:{}:{}:{:.8}:{:.8}:{:.8}",
                        modifier["attribute"].as_str().unwrap(),
                        modifier["uuid"].as_str().unwrap(),
                        modifier["name"].as_str().unwrap(),
                        modifier["operation"],
                        modifier["serialize"],
                        modifier["baseAmount"].as_f64().unwrap(),
                        modifier["effectiveAmountLevel1"].as_f64().unwrap(),
                        modifier["effectiveAmountLevel2"].as_f64().unwrap(),
                    ))
                    .collect();
                format!(
                    "{}|{}|{}|{}|{}|{}|{}|{}|{:.8}|{}",
                    row["id"],
                    row["name"].as_str().unwrap(),
                    row["localizedName"].as_str().unwrap(),
                    row["liquidColor"],
                    row["isBadEffect"],
                    row["beneficial"],
                    row["instant"],
                    row["statusIconIndex"],
                    row["effectiveness"].as_f64().unwrap(),
                    modifiers.join(","),
                )
            })
            .collect();
        got.sort_by_key(|line| line.split('|').next().unwrap().parse::<i64>().unwrap_or(0));
        assert_eq!(got.len(), expected.len(), "mob effect rows");
        for (index, (left, right)) in got.iter().zip(expected.iter()).enumerate() {
            assert_eq!(left, right, "mob effect row {index}");
        }
    }
}
pub fn export_entity_spawn_placements(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    let class = vm.classes.load("vi")?;
    let method = class
        .methods
        .iter()
        .find(|method| method.name == "c" && method.descriptor == "()V")
        .cloned()
        .ok_or_else(|| "EntityList.registerEntities (vi.c()V) not found".to_string())?;
    vm.exec_method(class, &method, None, Vec::new(), 0)?;
    vm.ensure_initialized("vt")?;
    let entities = vm.captured_entities.clone();
    let mut data = Vec::new();
    let mut failures = Vec::new();
    for (id, name, class_name, _mcp_name) in &entities {
        let result = vm.call_static(
            "vt",
            "a",
            "(Ljava/lang/Class;)Lvq$a;",
            vec![Value::Class(class_name.clone())],
            0,
        );
        match result {
            Ok(Value::Null) => {}
            Ok(value) => match vm_enum_name(&mut vm, &value) {
                Ok(placement) => data.push(json!({
                    "id": id,
                    "name": name,
                    "class": class_name,
                    "placement": placement,
                })),
                Err(error) => failures.push(format!("{name} ({class_name}): {error}")),
            },
            Err(error) => failures.push(format!("{name} ({class_name}): {error}")),
        }
    }
    data.sort_by_key(|row| row["id"].as_i64().unwrap_or(0));
    Ok(json!({
        "entities": entities.len(),
        "count": data.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": data,
    }))
}

pub fn export_entity_attributes(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    let class = vm.classes.load("vi")?;
    let method = class
        .methods
        .iter()
        .find(|method| method.name == "c" && method.descriptor == "()V")
        .cloned()
        .ok_or_else(|| "EntityList.registerEntities (vi.c()V) not found".to_string())?;
    vm.exec_method(class, &method, None, Vec::new(), 0)?;
    let entities = vm.captured_entities.clone();
    let to_f64 = |value: &Value| -> Option<f64> {
        match value {
            Value::Double(number) => Some(*number),
            Value::Float(number) => Some(*number as f64),
            Value::Int(number) => Some(*number as f64),
            Value::Long(number) => Some(*number as f64),
            _ => None,
        }
    };
    let mut data = Vec::new();
    let mut failures = Vec::new();
    let mut definitions: BTreeMap<String, Json> = BTreeMap::new();
    for (id, name, class_name, _mcp_name) in &entities {
        let receiver = Value::Object(Rc::new(RefCell::new(Object {
            class: class_name.clone(),
            fields: BTreeMap::new(),
        })));
        if let Err(error) = vm.construct(class_name, "(Lamu;)V", receiver.clone(), vec![Value::Null], 0) {
            failures.push(format!("{name} ({class_name}): construct: {error}"));
            continue;
        }
        let attribute_map = match &receiver {
            Value::Object(object) => match object.borrow().fields.get("vp.bs") {
                Some(Value::Object(map_owner)) => match map_owner.borrow().fields.get("wg.a") {
                    Some(Value::Map(map)) => Some(map.clone()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        let Some(attribute_map) = attribute_map else {
            continue;
        };
        let mut attributes = Vec::new();
        let mut row_failed = false;
        for (key, instance) in attribute_map.borrow().iter().map(|(key, value)| (key.clone(), value.clone())) {
            let attribute = match Vm::declared_field(&instance, "wh", "b") {
                Ok(value) => value,
                Err(error) => {
                    failures.push(format!("{name} ({class_name}) attribute {key}: {error}"));
                    row_failed = true;
                    break;
                }
            };
            let attribute_class = match &attribute {
                Value::Object(object) => object.borrow().class.clone(),
                _ => "wf".to_string(),
            };
            let raw_name = match vm.call_method(&attribute_class, Some(attribute.clone()), "a", "()Ljava/lang/String;", Vec::new(), 0) {
                Ok(value) => value.as_string().unwrap_or_default(),
                Err(error) => {
                    failures.push(format!("{name} ({class_name}) attribute {key} name: {error}"));
                    row_failed = true;
                    break;
                }
            };
            let full_name = if raw_name.contains(':') {
                raw_name.clone()
            } else {
                format!("minecraft:{raw_name}")
            };
            let base_value = match vm.call_method("wh", Some(instance.clone()), "b", "()D", Vec::new(), 0).ok().and_then(|value| to_f64(&value)) {
                Some(value) => value,
                None => {
                    failures.push(format!("{name} ({class_name}) attribute {raw_name} baseValue"));
                    row_failed = true;
                    break;
                }
            };
            let value = match vm.call_method("wh", Some(instance.clone()), "e", "()D", Vec::new(), 0).ok().and_then(|value| to_f64(&value)) {
                Some(value) => value,
                None => {
                    failures.push(format!("{name} ({class_name}) attribute {raw_name} value"));
                    row_failed = true;
                    break;
                }
            };
            let default_value = match vm.call_method(&attribute_class, Some(attribute.clone()), "b", "()D", Vec::new(), 0).ok().and_then(|value| to_f64(&value)) {
                Some(value) => value,
                None => {
                    failures.push(format!("{name} ({class_name}) attribute {raw_name} defaultValue"));
                    row_failed = true;
                    break;
                }
            };
            let watch = vm.call_method(&attribute_class, Some(attribute.clone()), "c", "()Z", Vec::new(), 0).ok().and_then(|value| value.as_bool()).unwrap_or(false);
            if !definitions.contains_key(&full_name) {
                let mut definition = json!({
                    "name": full_name,
                    "defaultValue": default_value,
                    "watch": watch,
                    "ranged": attribute_class == "wj",
                });
                if attribute_class == "wj" {
                    match (
                        Vm::declared_field(&attribute, "wj", "a").ok().and_then(|value| to_f64(&value)),
                        Vm::declared_field(&attribute, "wj", "b").ok().and_then(|value| to_f64(&value)),
                    ) {
                        (Some(minimum), Some(maximum)) => {
                            definition["minValue"] = json!(minimum);
                            definition["maxValue"] = json!(maximum);
                        }
                        _ => {
                            failures.push(format!("{name} ({class_name}) attribute {raw_name} range"));
                            row_failed = true;
                            break;
                        }
                    }
                }
                definitions.insert(full_name.clone(), definition);
            }
            attributes.push(json!({
                "attribute": full_name,
                "baseValue": base_value,
                "value": value,
            }));
        }
        if row_failed {
            continue;
        }
        attributes.sort_by(|left, right| left["attribute"].as_str().cmp(&right["attribute"].as_str()));
        data.push(json!({
            "id": id,
            "name": name,
            "class": class_name,
            "attributes": attributes,
        }));
    }
    data.sort_by_key(|row| row["id"].as_i64().unwrap_or(0));
    let definitions: Vec<Json> = definitions.into_values().collect();
    Ok(json!({
        "entities": entities.len(),
        "attributeDefinitions": definitions,
        "count": data.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": data,
    }))
}

/// Export the default collision box and behaviour constants of every 1.12.2
/// entity class.
///
/// Each entity constructor calls `Entity.setSize(width, height)` with its
/// vanilla dimensions; `getEyeHeight()` derives the eye offset and
/// `stepHeight` controls auto-stepping. `fireImmune` is the `Entity` field
/// toggled by classes such as the wither, ender dragon, blaze and magma cube.
/// All values are read from constructed entity instances so the native
/// runtime does not need a copied entity table.
pub fn export_entity_dimensions(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    let class = vm.classes.load("vi")?;
    let method = class
        .methods
        .iter()
        .find(|method| method.name == "c" && method.descriptor == "()V")
        .cloned()
        .ok_or_else(|| "EntityList.registerEntities (vi.c()V) not found".to_string())?;
    vm.exec_method(class, &method, None, Vec::new(), 0)?;
    let entities = vm.captured_entities.clone();
    let to_f64 = |value: &Value| -> Option<f64> {
        match value {
            Value::Double(number) => Some(*number),
            Value::Float(number) => Some(*number as f64),
            Value::Int(number) => Some(*number as f64),
            Value::Long(number) => Some(*number as f64),
            _ => None,
        }
    };
    let mut data = Vec::with_capacity(entities.len());
    let mut failures = Vec::new();
    for (id, name, class_name, _mcp_name) in &entities {
        let receiver = Value::Object(Rc::new(RefCell::new(Object {
            class: class_name.clone(),
            fields: BTreeMap::new(),
        })));
        if let Err(error) = vm.construct(class_name, "(Lamu;)V", receiver.clone(), vec![Value::Null], 0) {
            failures.push(format!("{name} ({class_name}): construct: {error}"));
            continue;
        }
        let width = Vm::field_f32(&receiver, "G") as f64;
        let height = Vm::field_f32(&receiver, "H") as f64;
        let step_height = Vm::field_f32(&receiver, "P") as f64;
        let fire_immune = Vm::field_bool(&receiver, "X");
        let eye_height = match vm.call_method(class_name, Some(receiver), "by", "()F", Vec::new(), 0) {
            Ok(value) => match to_f64(&value) {
                Some(number) => number,
                None => {
                    failures.push(format!("{name} ({class_name}): getEyeHeight returned {value:?}"));
                    continue;
                }
            },
            Err(error) => {
                failures.push(format!("{name} ({class_name}): getEyeHeight: {error}"));
                continue;
            }
        };
        data.push(json!({
            "id": id,
            "name": name,
            "class": class_name,
            "width": width,
            "height": height,
            "eyeHeight": eye_height,
            "stepHeight": step_height,
            "fireImmune": fire_immune,
        }));
    }
    data.sort_by_key(|row| row["id"].as_i64().unwrap_or(0));
    Ok(json!({
        "entities": entities.len(),
        "count": data.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": data,
    }))
}

/// Export the vanilla `ChunkGeneratorSettings` used by the overworld
/// generator.
///
/// These 79 scalars describe terrain noise, feature toggles and the exact ore
/// vein size/count/height ranges for every overworld ore. Without them a
/// native generator cannot reproduce 1.12.2 terrain or ore distribution.
/// Export the configured per-biome `BiomeDecorator` counts (the field `s` on
/// each registered `Biome`, not the fresh default returned by `createBiomeDecorator`).
///
/// These counts decide how many trees, flowers, cacti, reeds, lakes and other
/// features each biome attempts to place per chunk.
/// Export the per-biome feature generator choices observed by probing the
/// vanilla `getRandomWorldGenForTrees`, `getRandomWorldGenForGrass` and
/// `pickRandomFlower` methods with 64 deterministic Java Random seeds.
///
/// It also exports the ten `BlockFlower.EnumFlowerType` identities (color,
/// block name and metadata). The observed sets tell a native decorator which
/// tree/grass generator classes and flower types each biome can select.
/// Export the distinct configured tree/grass generator templates observed by
/// probing every biome's `getRandomWorldGenForTrees` / `getRandomWorldGenForGrass`
/// over 64 deterministic Random seeds.
///
/// Each template records the generator class, its configured block-state and
/// scalar fields (including static final block states) and the biomes where it
/// was observed. This turns the class names from feature selection into usable
/// species/height parameters for native chunk population.
pub fn export_biome_generator_templates(jar: &Path) -> Result<Json, String> {
    use hzr_bytecode::classfile::Member;
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.call_method("anh", None, "q", "()V", Vec::new(), 0)?;

    const SAMPLE_SEEDS: u32 = 64;
    let random = |seed: u32| -> Value {
        Value::Object(Rc::new(RefCell::new(Object {
            class: "java/util/Random".to_string(),
            fields: BTreeMap::from([(
                "random.seed".to_string(),
                Value::Long(((seed as u64) ^ 0x5DEECE66D) as i64),
            )]),
        })))
    };
    let mut state_identity = |vm: &mut Vm, state: &Value| -> Result<(String, i32), String> {
        let state_obj = match state {
            Value::State(state_obj) => state_obj,
            other => return Err(format!("expected block state, got {other:?}")),
        };
        let block_value = state_obj
            .block_object
            .clone()
            .ok_or_else(|| format!("block state has no block object ({})", state_obj.block))?;
        let block_name = vm
            .registered_blocks
            .iter()
            .find_map(|(_, candidate_name, candidate)| match (candidate, &block_value) {
                (Value::Object(left), Value::Object(right)) if Rc::ptr_eq(left, right) => Some(candidate_name.clone()),
                _ => None,
            })
            .ok_or_else(|| "block state block is not registered".to_string())?;
        let block_class = match &block_value {
            Value::Object(object) => object.borrow().class.clone(),
            _ => return Err("block state block is not an object".to_string()),
        };
        let meta = vm
            .call_method(&block_class, Some(block_value), "e", "(Lawt;)I", vec![state.clone()], 0)
            .map_err(|error| format!("state meta: {error}"))?
            .as_int()
            .ok_or_else(|| "state meta did not return int".to_string())?;
        Ok((block_name, meta))
    };

    fn collect_fields(
        vm: &mut Vm,
        class_name: &str,
        instance: &Value,
        state_identity: &mut dyn FnMut(&mut Vm, &Value) -> Result<(String, i32), String>,
    ) -> Result<Vec<Json>, String> {
        let mut result = Vec::new();
        let mut current = class_name.to_string();
        let mut seen = HashSet::new();
        while !current.is_empty() && current != "java/lang/Object" && seen.insert(current.clone()) {
            let class = vm.classes.load(&current).map_err(|error| format!("load {current}: {error}"))?;
            let fields: Vec<Member> = class.fields.clone();
            for field in fields {
                let type_name = match field.descriptor.as_str() {
                    "I" => "int",
                    "F" => "float",
                    "D" => "double",
                    "Z" => "boolean",
                    "J" => "long",
                    "Lawt;" => "state",
                    _ => continue,
                };
                let is_static = field.access & 0x0008 != 0;
                let raw = if is_static {
                    vm.get_static(&current, &field.name, &field.descriptor)
                        .map_err(|error| format!("{current}.{}: {error}", field.name))?
                } else {
                    match instance {
                        Value::Object(object) => object
                            .borrow()
                            .fields
                            .get(&format!("{current}.{}", field.name))
                            .cloned()
                            .unwrap_or(Value::Null),
                        _ => Value::Null,
                    }
                };
                let mut entry = Map::new();
                entry.insert("owner".to_string(), json!(current));
                entry.insert("name".to_string(), json!(field.name));
                entry.insert("type".to_string(), json!(type_name));
                if type_name == "state" {
                    let (block, meta) = state_identity(vm, &raw)
                        .map_err(|error| format!("{current}.{}: {error}", field.name))?;
                    entry.insert("block".to_string(), json!(block));
                    entry.insert("meta".to_string(), json!(meta));
                } else {
                    let value = match type_name {
                        "int" => match &raw { Value::Null => json!(0), _ => raw.as_int().map(|v| json!(v)).ok_or_else(|| format!("{current}.{} is not int: {raw:?}", field.name))? },
                        "long" => match &raw { Value::Null => json!(0), _ => raw.as_int().map(|v| json!(v)).ok_or_else(|| format!("{current}.{} is not long: {raw:?}", field.name))? },
                        "boolean" => match &raw { Value::Null => json!(false), _ => raw.as_bool().map(|v| json!(v)).ok_or_else(|| format!("{current}.{} is not bool: {raw:?}", field.name))? },
                        "float" | "double" => match &raw {
                            Value::Null => json!(0.0),
                            Value::Float(v) => serde_json::Number::from_f64(*v as f64).map(|n| Json::Number(n)).unwrap(),
                            Value::Double(v) => serde_json::Number::from_f64(*v).map(|n| Json::Number(n)).unwrap(),
                            Value::Int(v) => serde_json::Number::from_f64(*v as f64).map(|n| Json::Number(n)).unwrap(),
                            other => return Err(format!("{current}.{} is not float: {other:?}", field.name)),
                        },
                        _ => unreachable!(),
                    };
                    entry.insert("value".to_string(), value);
                }
                result.push(Json::Object(entry));
            }
            current = class.super_name.clone();
        }
        Ok(result)
    }

    let mut templates: BTreeMap<String, (String, String, Vec<Json>, std::collections::BTreeSet<String>)> = BTreeMap::new();
    let mut failures = Vec::new();
    for id in 0..256i32 {
        let biome = match vm.call_method("anh", None, "a", "(I)Lanh;", vec![Value::Int(id)], 0) {
            Ok(Value::Null) => continue,
            Ok(value) => value,
            Err(error) => return Err(format!("Biome.getBiome({id}): {error}")),
        };
        if !matches!(biome, Value::Object(_)) {
            continue;
        }
        let class_name = match &biome {
            Value::Object(object) => object.borrow().class.clone(),
            _ => continue,
        };
        let name = vm
            .call_method(&class_name, Some(biome.clone()), "l", "()Ljava/lang/String;", Vec::new(), 0)?
            .as_string()
            .ok_or_else(|| format!("biome {id} name is not string"))?;
        for seed in 0..SAMPLE_SEEDS {
            for (kind, method, descriptor) in [
                ("tree", "a", "(Ljava/util/Random;)Lazg;"),
                ("grass", "b", "(Ljava/util/Random;)Lazu;"),
            ] {
                let value = match vm.call_method(&class_name, Some(biome.clone()), method, descriptor, vec![random(seed)], 0) {
                    Ok(Value::Null) => continue,
                    Ok(value) => value,
                    Err(error) => {
                        failures.push(format!("{name} {kind} seed {seed}: {error}"));
                        continue;
                    }
                };
                let generator_class = match &value {
                    Value::Object(object) => object.borrow().class.clone(),
                    _ => {
                        failures.push(format!("{name} {kind} seed {seed}: generator is not object"));
                        continue;
                    }
                };
                let fields = match collect_fields(&mut vm, &generator_class, &value, &mut state_identity) {
                    Ok(fields) => fields,
                    Err(error) => {
                        failures.push(format!("{name} {kind} {generator_class}: {error}"));
                        continue;
                    }
                };
                let fields_json = Json::Array(fields.clone()).to_string();
                let key = format!("{kind}|{generator_class}|{fields_json}");
                templates
                    .entry(key)
                    .or_insert_with(|| (kind.to_string(), generator_class.clone(), fields, std::collections::BTreeSet::new()))
                    .3
                    .insert(name.clone());
            }
        }
    }

    let mut ordered: Vec<(String, String, Vec<Json>, std::collections::BTreeSet<String>)> = templates.into_values().collect();
    ordered.sort_by(|left, right| {
        left.0.cmp(&right.0).then(left.1.cmp(&right.1)).then(Json::Array(left.2.clone()).to_string().cmp(&Json::Array(right.2.clone()).to_string()))
    });
    let mut data = Vec::new();
    for (index, (kind, class_name, fields, biomes)) in ordered.into_iter().enumerate() {
        data.push(json!({
            "id": index + 1,
            "kind": kind,
            "class": class_name,
            "fields": fields,
            "biomes": biomes.into_iter().collect::<Vec<_>>(),
        }));
    }

    Ok(json!({
        "sampleSeeds": SAMPLE_SEEDS,
        "templates": data.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": data,
    }))
}

pub fn export_biome_feature_selection(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.call_method("anh", None, "q", "()V", Vec::new(), 0)?;

    const SAMPLE_SEEDS: u32 = 64;
    let random = |seed: u32| -> Value {
        Value::Object(Rc::new(RefCell::new(Object {
            class: "java/util/Random".to_string(),
            fields: BTreeMap::from([(
                "random.seed".to_string(),
                Value::Long(((seed as u64) ^ 0x5DEECE66D) as i64),
            )]),
        })))
    };
    let block_name_of = |vm: &Vm, block_value: &Value| -> Option<String> {
        vm.registered_blocks.iter().find_map(|(_, candidate_name, candidate)| match (candidate, block_value) {
            (Value::Object(left), Value::Object(right)) if Rc::ptr_eq(left, right) => Some(candidate_name.clone()),
            _ => None,
        })
    };

    let mut failures = Vec::new();
    let mut flower_types = Vec::new();
    match vm.enum_values("aqr$a", "()[Laqr$a;") {
        Ok(values) => {
            for (name, value) in values {
                let color = vm.call_method("aqr$a", Some(value.clone()), "a", "()Laqr$b;", Vec::new(), 0);
                let color = match color {
                    Ok(value) => value,
                    Err(error) => {
                        failures.push(format!("flower type {name}: color: {error}"));
                        continue;
                    }
                };
                let color_name = match vm.value_enum_name(&color) {
                    Ok(name) => name,
                    Err(error) => {
                        failures.push(format!("flower type {name}: color name: {error}"));
                        continue;
                    }
                };
                let block = vm.call_method("aqr$b", Some(color), "a", "()Laqr;", Vec::new(), 0);
                let block = match block {
                    Ok(value) => value,
                    Err(error) => {
                        failures.push(format!("flower type {name}: block: {error}"));
                        continue;
                    }
                };
                let block_name = match block_name_of(&vm, &block) {
                    Some(name) => name,
                    None => {
                        failures.push(format!("flower type {name}: block is not registered"));
                        continue;
                    }
                };
                let meta = match vm.call_method("aqr$a", Some(value), "b", "()I", Vec::new(), 0) {
                    Ok(value) => match value.as_int() {
                        Some(meta) => meta,
                        None => {
                            failures.push(format!("flower type {name}: meta is not int"));
                            continue;
                        }
                    },
                    Err(error) => {
                        failures.push(format!("flower type {name}: meta: {error}"));
                        continue;
                    }
                };
                flower_types.push(json!({
                    "name": name,
                    "color": color_name,
                    "block": block_name,
                    "meta": meta,
                }));
            }
        }
        Err(error) => failures.push(format!("EnumFlowerType.values: {error}")),
    }

    let mut data = Vec::new();
    for id in 0..256i32 {
        let biome = match vm.call_method("anh", None, "a", "(I)Lanh;", vec![Value::Int(id)], 0) {
            Ok(Value::Null) => continue,
            Ok(value) => value,
            Err(error) => return Err(format!("Biome.getBiome({id}): {error}")),
        };
        if !matches!(biome, Value::Object(_)) {
            continue;
        }
        let class_name = match &biome {
            Value::Object(object) => object.borrow().class.clone(),
            _ => continue,
        };
        let name = vm
            .call_method(&class_name, Some(biome.clone()), "l", "()Ljava/lang/String;", Vec::new(), 0)?
            .as_string()
            .ok_or_else(|| format!("biome {id} name is not string"))?;
        let mut trees = std::collections::BTreeSet::new();
        let mut grasses = std::collections::BTreeSet::new();
        let mut flowers = std::collections::BTreeSet::new();
        let mut row_failed = false;
        for seed in 0..SAMPLE_SEEDS {
            match vm.call_method(&class_name, Some(biome.clone()), "a", "(Ljava/util/Random;)Lazg;", vec![random(seed)], 0) {
                Ok(value) => {
                    if let Value::Object(object) = value {
                        trees.insert(object.borrow().class.clone());
                    }
                }
                Err(error) => {
                    failures.push(format!("{name}: getRandomWorldGenForTrees(seed {seed}): {error}"));
                    row_failed = true;
                    break;
                }
            }
            match vm.call_method(&class_name, Some(biome.clone()), "b", "(Ljava/util/Random;)Lazu;", vec![random(seed)], 0) {
                Ok(value) => {
                    if let Value::Object(object) = value {
                        grasses.insert(object.borrow().class.clone());
                    }
                }
                Err(error) => {
                    failures.push(format!("{name}: getRandomWorldGenForGrass(seed {seed}): {error}"));
                    row_failed = true;
                    break;
                }
            }
            match vm.call_method(&class_name, Some(biome.clone()), "a", "(Ljava/util/Random;Let;)Laqr$a;", vec![random(seed), dummy_block_pos()], 0) {
                Ok(value) => match vm.value_enum_name(&value) {
                    Ok(flower) => {
                        flowers.insert(flower);
                    }
                    Err(error) => {
                        failures.push(format!("{name}: pickRandomFlower name(seed {seed}): {error}"));
                        row_failed = true;
                        break;
                    }
                },
                Err(error) => {
                    failures.push(format!("{name}: pickRandomFlower(seed {seed}): {error}"));
                    row_failed = true;
                    break;
                }
            }
        }
        if row_failed {
            continue;
        }
        data.push(json!({
            "id": id,
            "name": name,
            "treeGenerators": trees.into_iter().collect::<Vec<_>>(),
            "grassGenerators": grasses.into_iter().collect::<Vec<_>>(),
            "flowerTypes": flowers.into_iter().collect::<Vec<_>>(),
        }));
    }

    Ok(json!({
        "sampleSeeds": SAMPLE_SEEDS,
        "flowerTypeCount": flower_types.len(),
        "flowerTypes": flower_types,
        "biomes": data.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": data,
    }))
}

pub fn export_biome_decorators(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.call_method("anh", None, "q", "()V", Vec::new(), 0)?;

    let fields: [(&str, &str, &str); 14] = [
        ("waterlilyPerChunk", "y", "int"),
        ("treesPerChunk", "z", "int"),
        ("extraTreeChance", "A", "float"),
        ("flowersPerChunk", "B", "int"),
        ("grassPerChunk", "C", "int"),
        ("deadBushPerChunk", "D", "int"),
        ("mushroomsPerChunk", "E", "int"),
        ("reedsPerChunk", "F", "int"),
        ("cactiPerChunk", "G", "int"),
        ("gravelPerChunk", "H", "int"),
        ("sandPerChunk", "I", "int"),
        ("clayPerChunk", "J", "int"),
        ("bigMushroomsPerChunk", "K", "int"),
        ("generateLakes", "L", "bool"),
    ];

    let mut data = Vec::new();
    let mut failures = Vec::new();
    for id in 0..256i32 {
        let biome = match vm.call_method("anh", None, "a", "(I)Lanh;", vec![Value::Int(id)], 0) {
            Ok(Value::Null) => continue,
            Ok(value) => value,
            Err(error) => return Err(format!("Biome.getBiome({id}): {error}")),
        };
        if !matches!(biome, Value::Object(_)) {
            continue;
        }
        let class_name = match &biome {
            Value::Object(object) => object.borrow().class.clone(),
            _ => continue,
        };
        let name = vm
            .call_method(&class_name, Some(biome.clone()), "l", "()Ljava/lang/String;", Vec::new(), 0)?
            .as_string()
            .ok_or_else(|| format!("biome {id} name is not string"))?;
        let decorator = Vm::field_of(&biome, "s");
        let decorator_class = match &decorator {
            Value::Object(object) => object.borrow().class.clone(),
            _ => {
                failures.push(format!("{name} ({id}): biome field s is not a decorator object"));
                continue;
            }
        };
        let mut row = Map::new();
        let mut row_failed = false;
        for (label, field, kind) in fields {
            let raw = Vm::field_of(&decorator, field);
            // The VM omits Java default-valued fields (0 / 0.0 / false) from
            // the object field map, so an absent scalar reads as its Java
            // default. Every field was validated against the JVM oracle.
            let value = match kind {
                "int" => match &raw {
                    Value::Null => Some(Json::Number(serde_json::Number::from(0))),
                    _ => raw.as_int().map(|number| Json::Number(serde_json::Number::from(number))),
                },
                "float" => match &raw {
                    Value::Null => serde_json::Number::from_f64(0.0).map(Json::Number),
                    Value::Float(number) => serde_json::Number::from_f64(*number as f64).map(Json::Number),
                    Value::Double(number) => serde_json::Number::from_f64(*number).map(Json::Number),
                    Value::Int(number) => serde_json::Number::from_f64(*number as f64).map(Json::Number),
                    _ => None,
                },
                "bool" => match &raw {
                    Value::Null => Some(Json::Bool(false)),
                    _ => raw.as_bool().map(Json::Bool),
                },
                _ => None,
            };
            match value {
                Some(value) => {
                    row.insert(label.to_string(), value);
                }
                None => {
                    failures.push(format!("{name} ({id}).{label}: decorator field {field} missing or wrong type ({raw:?})"));
                    row_failed = true;
                }
            }
        }
        if row_failed {
            continue;
        }
        row.insert("id".to_string(), json!(id));
        row.insert("name".to_string(), json!(name));
        row.insert("class".to_string(), json!(class_name));
        row.insert("decoratorClass".to_string(), json!(decorator_class));
        // Keep key order stable: id/name/class first, then decorator values.
        let mut ordered = Map::new();
        for key in ["id", "name", "class", "decoratorClass"] {
            if let Some(value) = row.remove(key) {
                ordered.insert(key.to_string(), value);
            }
        }
        for (key, value) in row {
            ordered.insert(key, value);
        }
        data.push(Json::Object(ordered));
    }

    Ok(json!({
        "biomes": data.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": data,
    }))
}

/// Export the overworld structure generator spacing/chance constants.
///
/// These values decide where villages, strongholds, mineshafts, scattered
/// features, ocean monuments and woodland mansions can start. They come from
/// each `MapGenStructure` subclass constructor / base field, not from guesses.
pub fn export_structure_generation(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.call_method("anh", None, "q", "()V", Vec::new(), 0)?;

    struct Spec {
        name: &'static str,
        class: &'static str,
        ctor: &'static str,
        fields: &'static [(&'static str, &'static str, &'static str)],
    }
    let specs_list = [
        Spec { name: "stronghold", class: "bbs", ctor: "()V", fields: &[
            ("range", "e", "int"), ("distance", "h", "double"), ("count", "i", "int")] },
        Spec { name: "village", class: "bca", ctor: "()V", fields: &[
            ("range", "e", "int"), ("distance", "d", "int"), ("separation", "h", "int")] },
        Spec { name: "mineshaft", class: "bbj", ctor: "()V", fields: &[
            ("range", "e", "int"), ("chance", "a", "double")] },
        Spec { name: "scattered_feature", class: "bbq", ctor: "()V", fields: &[
            ("range", "e", "int"), ("distance", "d", "int"), ("separation", "h", "int")] },
        Spec { name: "ocean_monument", class: "bbo", ctor: "()V", fields: &[
            ("range", "e", "int"), ("distance", "d", "int"), ("separation", "h", "int")] },
        Spec { name: "woodland_mansion", class: "bcc", ctor: "(Laze;)V", fields: &[
            ("range", "e", "int"), ("distance", "b", "int"), ("separation", "d", "int")] },
        Spec { name: "nether_bridge", class: "bbm", ctor: "()V", fields: &[
            ("range", "e", "int")] },
    ];

    let mut generators = Vec::new();
    let mut failures = Vec::new();
    for spec in specs_list {
        let instance = Value::Object(Rc::new(RefCell::new(Object {
            class: spec.class.to_string(),
            fields: BTreeMap::new(),
        })));
        let args = if spec.class == "bcc" {
            // WoodlandMansion's constructor only stores the WorldServer field;
            // a placeholder object is enough to run its 80/20 field setup.
            vec![Value::Object(Rc::new(RefCell::new(Object {
                class: "aze".to_string(),
                fields: BTreeMap::new(),
            })))]
        } else {
            Vec::new()
        };
        if let Err(error) = vm.construct(spec.class, spec.ctor, instance.clone(), args, 0) {
            failures.push(format!("{}: constructor {} failed: {error}", spec.name, spec.class));
            continue;
        }
        let mut row = Map::new();
        row.insert("name".to_string(), json!(spec.name));
        row.insert("class".to_string(), json!(spec.class));
        let mut ok = true;
        for &(label, field, kind) in spec.fields {
            let raw = Vm::field_of(&instance, field);
            let value = match kind {
                "int" => match &raw {
                    Value::Null => Some(Json::Number(serde_json::Number::from(0))),
                    _ => raw.as_int().map(|number| Json::Number(serde_json::Number::from(number))),
                },
                "double" => match &raw {
                    Value::Null => serde_json::Number::from_f64(0.0).map(Json::Number),
                    Value::Double(number) => serde_json::Number::from_f64(*number).map(Json::Number),
                    Value::Float(number) => serde_json::Number::from_f64(*number as f64).map(Json::Number),
                    Value::Int(number) => serde_json::Number::from_f64(*number as f64).map(Json::Number),
                    _ => None,
                },
                _ => None,
            };
            match value {
                Some(value) => {
                    row.insert(label.to_string(), value);
                }
                None => {
                    failures.push(format!("{} ({}) .{label}: field {field} missing or wrong type ({raw:?})", spec.name, spec.class));
                    ok = false;
                }
            }
        }
        if ok {
            // Subclass-specific biome filters used by the structure locator.
            let list_specs: &[(&str, &str, bool)] = match spec.name {
                "stronghold" => &[("a", "allowedBiomes", false)],
                "village" => &[("a", "spawnBiomes", true)],
                "scattered_feature" => &[("a", "spawnBiomes", true)],
                "ocean_monument" => &[("a", "spawnBiomes", true), ("b", "deepOceanBiomes", true)],
                _ => &[],
            };
            for &(field, label, is_static) in list_specs {
                let list = if is_static {
                    vm.get_static(spec.class, field, "Ljava/util/List;")
                } else {
                    Ok(Vm::field_of(&instance, field))
                };
                let list = match list {
                    Ok(value) => value,
                    Err(error) => {
                        failures.push(format!("{}.{label}: {error}", spec.name));
                        ok = false;
                        continue;
                    }
                };
                let items = match &list {
                    Value::Array(items) => items.borrow().clone(),
                    Value::Null => Vec::new(),
                    other => {
                        failures.push(format!("{}.{label}: field {field} is not a list ({other:?})", spec.name));
                        ok = false;
                        continue;
                    }
                };
                let mut names = Vec::new();
                for item in items {
                    let biome_class = match &item {
                        Value::Object(object) => object.borrow().class.clone(),
                        _ => {
                            failures.push(format!("{}.{label}: list contains non-object biome", spec.name));
                            ok = false;
                            continue;
                        }
                    };
                    match vm.call_method(&biome_class, Some(item), "l", "()Ljava/lang/String;", Vec::new(), 0)
                        .and_then(|value| value.as_string().ok_or_else(|| "biome name is not a string".to_string()))
                    {
                        Ok(name) => names.push(name),
                        Err(error) => {
                            failures.push(format!("{}.{label}: biome name: {error}", spec.name));
                            ok = false;
                        }
                    }
                }
                row.insert(label.to_string(), json!(names));
            }
        }
        if ok {
            generators.push(Json::Object(row));
        }
    }

    Ok(json!({
        "generators": generators.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "data": generators,
    }))
}

pub fn export_chunk_generator_settings(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.ensure_initialized("ayx")?;

    let fields: [(&str, &str, &str); 79] = [
        ("coordinateScale", "a", "float"), ("heightScale", "b", "float"), ("lowerLimitScale", "c", "float"),
        ("upperLimitScale", "d", "float"), ("depthNoiseScaleX", "e", "float"), ("depthNoiseScaleZ", "f", "float"),
        ("depthNoiseScaleExponent", "g", "float"), ("mainNoiseScaleX", "h", "float"), ("mainNoiseScaleY", "i", "float"),
        ("mainNoiseScaleZ", "j", "float"), ("baseSize", "k", "float"), ("stretchY", "l", "float"),
        ("biomeDepthWeight", "m", "float"), ("biomeDepthOffset", "n", "float"), ("biomeScaleWeight", "o", "float"),
        ("biomeScaleOffset", "p", "float"), ("seaLevel", "q", "int"), ("useCaves", "r", "bool"),
        ("useDungeons", "s", "bool"), ("dungeonChance", "t", "int"), ("useStrongholds", "u", "bool"),
        ("useVillages", "v", "bool"), ("useMineShafts", "w", "bool"), ("useTemples", "x", "bool"),
        ("useMonuments", "y", "bool"), ("useMansions", "z", "bool"), ("useRavines", "A", "bool"),
        ("useWaterLakes", "B", "bool"), ("waterLakeChance", "C", "int"), ("useLavaLakes", "D", "bool"),
        ("lavaLakeChance", "E", "int"), ("useLavaOceans", "F", "bool"), ("fixedBiome", "G", "int"),
        ("biomeSize", "H", "int"), ("riverSize", "I", "int"), ("dirtSize", "J", "int"),
        ("dirtCount", "K", "int"), ("dirtMinHeight", "L", "int"), ("dirtMaxHeight", "M", "int"),
        ("gravelSize", "N", "int"), ("gravelCount", "O", "int"), ("gravelMinHeight", "P", "int"),
        ("gravelMaxHeight", "Q", "int"), ("graniteSize", "R", "int"), ("graniteCount", "S", "int"),
        ("graniteMinHeight", "T", "int"), ("graniteMaxHeight", "U", "int"), ("dioriteSize", "V", "int"),
        ("dioriteCount", "W", "int"), ("dioriteMinHeight", "X", "int"), ("dioriteMaxHeight", "Y", "int"),
        ("andesiteSize", "Z", "int"), ("andesiteCount", "aa", "int"), ("andesiteMinHeight", "ab", "int"),
        ("andesiteMaxHeight", "ac", "int"), ("coalSize", "ad", "int"), ("coalCount", "ae", "int"),
        ("coalMinHeight", "af", "int"), ("coalMaxHeight", "ag", "int"), ("ironSize", "ah", "int"),
        ("ironCount", "ai", "int"), ("ironMinHeight", "aj", "int"), ("ironMaxHeight", "ak", "int"),
        ("goldSize", "al", "int"), ("goldCount", "am", "int"), ("goldMinHeight", "an", "int"),
        ("goldMaxHeight", "ao", "int"), ("redstoneSize", "ap", "int"), ("redstoneCount", "aq", "int"),
        ("redstoneMinHeight", "ar", "int"), ("redstoneMaxHeight", "as", "int"), ("diamondSize", "at", "int"),
        ("diamondCount", "au", "int"), ("diamondMinHeight", "av", "int"), ("diamondMaxHeight", "aw", "int"),
        ("lapisSize", "ax", "int"), ("lapisCount", "ay", "int"), ("lapisCenterHeight", "az", "int"),
        ("lapisSpread", "aA", "int"),
    ];

    // Construct the factory directly: the string lookup path routes through
    // Gson's JsonReader, which is not part of the interpreter surface. The
    // no-argument constructor installs the same vanilla default values.
    let factory = Value::Object(Rc::new(RefCell::new(Object {
        class: "ayx$a".to_string(),
        fields: BTreeMap::new(),
    })));
    vm.construct("ayx$a", "()V", factory.clone(), Vec::new(), 0)?;
    let settings = vm.call_method("ayx$a", Some(factory), "b", "()Layx;", Vec::new(), 0)?;
    if !matches!(settings, Value::Object(_)) {
        return Err("ChunkGeneratorSettings factory did not produce an object".into());
    }

    let mut failures = Vec::new();
    let mut values = Map::new();
    for (name, field, kind) in fields {
        let raw = Vm::field_of(&settings, field);
        let value = match kind {
            "float" => match raw {
                Value::Float(number) => serde_json::Number::from_f64(number as f64).map(Json::Number),
                Value::Double(number) => serde_json::Number::from_f64(number).map(Json::Number),
                _ => None,
            },
            "int" => raw.as_int().map(|number| Json::Number(serde_json::Number::from(number))),
            "bool" => raw.as_bool().map(Json::Bool),
            _ => None,
        };
        match value {
            Some(value) => {
                values.insert(name.to_string(), value);
            }
            None => failures.push(format!("{name} ({field}): missing or wrong type")),
        }
    }

    Ok(json!({
        "preset": "default",
        "fieldCount": values.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "settings": Json::Object(values),
    }))
}

pub fn export_world_profile(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.ensure_initialized("ayn")?;
    vm.ensure_initialized("amz")?;
    let to_f64 = |value: &Value| -> Option<f64> {
        match value {
            Value::Double(number) => Some(*number),
            Value::Float(number) => Some(*number as f64),
            Value::Int(number) => Some(*number as f64),
            Value::Long(number) => Some(*number as f64),
            _ => None,
        }
    };
    let mut failures = Vec::new();
    let mut dimensions = Vec::new();
    let flat_world_type = vm.get_static("amz", "c", "Lamz;")?;
    let default_world_type = vm.get_static("amz", "b", "Lamz;")?;
    let mut provider_profiles: BTreeMap<String, Json> = BTreeMap::new();
    for (field, expected_ordinal) in [("a", 0usize), ("b", 1), ("c", 2)] {
        let constant = match vm.get_static("ayn", field, "Layn;") {
            Ok(value) => value,
            Err(error) => {
                failures.push(format!("DimensionType.{field}: {error}"));
                continue;
            }
        };
        let enum_name = match vm_enum_name(&mut vm, &constant) {
            Ok(name) => name,
            Err(error) => {
                failures.push(format!("DimensionType.{field} name: {error}"));
                continue;
            }
        };
        let id = match Vm::declared_field(&constant, "ayn", "d").ok().and_then(|value| value.as_int()) {
            Some(value) => value,
            None => {
                failures.push(format!("DimensionType.{field} id"));
                continue;
            }
        };
        let name = match Vm::declared_field(&constant, "ayn", "e").ok().and_then(|value| value.as_string()) {
            Some(value) => value,
            None => {
                failures.push(format!("DimensionType.{field} name"));
                continue;
            }
        };
        let suffix = match Vm::declared_field(&constant, "ayn", "f").ok().and_then(|value| value.as_string()) {
            Some(value) => value,
            None => {
                failures.push(format!("DimensionType.{field} suffix"));
                continue;
            }
        };
        let provider_class = match Vm::declared_field(&constant, "ayn", "g") {
            Ok(Value::Class(name)) => name,
            Ok(other) => {
                failures.push(format!("DimensionType.{field} providerClass: {other:?}"));
                continue;
            }
            Err(error) => {
                failures.push(format!("DimensionType.{field} providerClass: {error}"));
                continue;
            }
        };
        if !provider_profiles.contains_key(&provider_class) {
            let receiver = Value::Object(Rc::new(RefCell::new(Object {
                class: provider_class.clone(),
                fields: BTreeMap::new(),
            })));
            let profile = (|| -> Result<Json, String> {
                vm.construct(&provider_class, "()V", receiver.clone(), Vec::new(), 0)?;
                let is_surface = vm.call_method(&provider_class, Some(receiver.clone()), "d", "()Z", Vec::new(), 0)?.as_bool().unwrap_or(false);
                let can_respawn = vm.call_method(&provider_class, Some(receiver.clone()), "e", "()Z", Vec::new(), 0)?.as_bool().unwrap_or(false);
                let cloud_height = to_f64(&vm.call_method(&provider_class, Some(receiver.clone()), "f", "()F", Vec::new(), 0)?).ok_or("cloud height not numeric")?;
                let sky_colored = vm.call_method(&provider_class, Some(receiver.clone()), "g", "()Z", Vec::new(), 0)?.as_bool().unwrap_or(false);
                let set_terrain_type = |receiver: &Value, value: &Value| -> Result<(), String> {
                    if let Value::Object(object) = receiver {
                        object.borrow_mut().fields.insert("aym.h".to_string(), value.clone());
                    }
                    Ok(())
                };
                set_terrain_type(&receiver, &flat_world_type)?;
                let flat_void_fog = to_f64(&vm.call_method(&provider_class, Some(receiver.clone()), "j", "()D", Vec::new(), 0)?).ok_or("flat void fog factor not numeric")?;
                set_terrain_type(&receiver, &default_world_type)?;
                let default_void_fog = to_f64(&vm.call_method(&provider_class, Some(receiver.clone()), "j", "()D", Vec::new(), 0)?).ok_or("default void fog factor not numeric")?;
                if let Value::Object(object) = &receiver {
                    object.borrow_mut().fields.remove("aym.h");
                }
                Ok(json!({
                    "isSurfaceWorld": is_surface,
                    "canRespawnHere": can_respawn,
                    "isSkyColored": sky_colored,
                    "cloudHeight": cloud_height,
                    "flatVoidFogYFactor": flat_void_fog,
                    "defaultVoidFogYFactor": default_void_fog,
                }))
            })();
            match profile {
                Ok(profile) => {
                    provider_profiles.insert(provider_class.clone(), profile);
                }
                Err(error) => {
                    failures.push(format!("provider {provider_class}: {error}"));
                    continue;
                }
            }
        }
        dimensions.push(json!({
            "ordinal": expected_ordinal,
            "enum": enum_name,
            "id": id,
            "name": name,
            "suffix": suffix,
            "providerClass": provider_class,
            "provider": provider_profiles.get(&provider_class).cloned().unwrap_or(Json::Null),
        }));
    }
    let mut world_types = Vec::new();
    for field in ["b", "c", "d", "e", "f", "g", "h"] {
        let value = match vm.get_static("amz", field, "Lamz;") {
            Ok(value) => value,
            Err(error) => {
                failures.push(format!("WorldType.{field}: {error}"));
                continue;
            }
        };
        let id = vm.call_method("amz", Some(value.clone()), "g", "()I", Vec::new(), 0).ok().and_then(|value| value.as_int());
        let name = vm.call_method("amz", Some(value.clone()), "a", "()Ljava/lang/String;", Vec::new(), 0).ok().and_then(|value| value.as_string());
        let generator_version = vm.call_method("amz", Some(value.clone()), "d", "()I", Vec::new(), 0).ok().and_then(|value| value.as_int());
        let can_be_created = vm.call_method("amz", Some(value.clone()), "e", "()Z", Vec::new(), 0).ok().and_then(|value| value.as_bool());
        let versioned = vm.call_method("amz", Some(value.clone()), "f", "()Z", Vec::new(), 0).ok().and_then(|value| value.as_bool());
        let amplified = vm.call_method("amz", Some(value.clone()), "h", "()Z", Vec::new(), 0).ok().and_then(|value| value.as_bool());
        match (id, name, generator_version, can_be_created, versioned, amplified) {
            (Some(id), Some(name), Some(generator_version), Some(can_be_created), Some(versioned), Some(amplified)) => {
                world_types.push(json!({
                    "id": id,
                    "name": name,
                    "generatorVersion": generator_version,
                    "canBeCreated": can_be_created,
                    "versioned": versioned,
                    "amplified": amplified,
                }));
            }
            _ => failures.push(format!("WorldType.{field} fields incomplete")),
        }
    }
    world_types.sort_by_key(|row| row["id"].as_i64().unwrap_or(0));
    Ok(json!({
        "worldDefaults": {
            "seaLevel": 63,
        },
        "count": dimensions.len(),
        "worldTypeCount": world_types.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "dimensions": dimensions,
        "worldTypes": world_types,
    }))
}

#[cfg(test)]
mod entity_spawn_placement_tests {
    use super::*;

    #[test]
    fn entity_spawn_placements_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_entity_spawn_placements(Path::new(&jar_path)).expect("spawn placements");
        assert_eq!(data["entities"], 83);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("placement rows");
        assert_eq!(data["count"].as_u64().unwrap() as usize, rows.len());
        let row = |name: &str| rows.iter().find(|row| row["name"] == name).unwrap_or_else(|| panic!("missing placement {name}"));
        assert_eq!(row("cow")["placement"], "ON_GROUND");
        assert_eq!(row("bat")["placement"], "ON_GROUND");
        assert_eq!(row("squid")["placement"], "IN_WATER");
        assert_eq!(row("guardian")["placement"], "IN_WATER");
        assert!(rows.iter().all(|row| matches!(row["placement"].as_str(), Some("ON_GROUND" | "IN_AIR" | "IN_WATER"))));
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_SPAWN_PLACEMENTS") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read spawn placement oracle");
        let expected: Vec<String> = text
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_string)
            .collect();
        let mut got: Vec<String> = rows
            .iter()
            .map(|row| format!("{}|{}", row["name"].as_str().unwrap(), row["placement"].as_str().unwrap()))
            .collect();
        got.sort();
        assert_eq!(got, expected);
    }
}

#[cfg(test)]
mod entity_attribute_tests {
    use super::*;

    #[test]
    fn entity_attributes_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_entity_attributes(Path::new(&jar_path)).expect("entity attributes");
        assert_eq!(data["entities"], 83);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("attribute rows");
        assert_eq!(data["count"].as_u64().unwrap() as usize, rows.len());
        assert_eq!(rows.len(), 50);
        let definitions = data["attributeDefinitions"].as_array().expect("attribute definitions");
        assert_eq!(definitions.len(), 10);
        let definition = |name: &str| definitions.iter().find(|row| row["name"] == name).unwrap_or_else(|| panic!("missing attribute definition {name}"));
        assert_eq!(definition("minecraft:generic.maxHealth")["defaultValue"], 20.0);
        assert_eq!(definition("minecraft:generic.maxHealth")["minValue"], 0.0);
        assert_eq!(definition("minecraft:generic.maxHealth")["maxValue"], 1024.0);
        assert_eq!(definition("minecraft:generic.movementSpeed")["defaultValue"], 0.699999988079071);
        assert_eq!(definition("minecraft:horse.jumpStrength")["ranged"], true);
        assert_eq!(definition("minecraft:horse.jumpStrength")["minValue"], 0.0);
        assert_eq!(definition("minecraft:horse.jumpStrength")["maxValue"], 2.0);
        assert_eq!(definition("minecraft:zombie.spawnReinforcements")["maxValue"], 1.0);
        let row = |name: &str| rows.iter().find(|row| row["name"] == name).unwrap_or_else(|| panic!("missing entity attributes {name}"));
        let attr = |name: &str, attribute: &str| -> f64 {
            row(name)["attributes"].as_array().unwrap().iter()
                .find(|entry| entry["attribute"] == attribute)
                .unwrap_or_else(|| panic!("missing {name}.{attribute}"))["baseValue"].as_f64().unwrap()
        };
        assert_eq!(attr("cow", "minecraft:generic.maxHealth"), 10.0);
        assert!((attr("cow", "minecraft:generic.movementSpeed") - 0.20000000298023224).abs() < 1e-12);
        assert_eq!(attr("cow", "minecraft:generic.followRange"), 16.0);
        assert_eq!(attr("ender_dragon", "minecraft:generic.maxHealth"), 200.0);
        assert!((attr("ender_dragon", "minecraft:generic.movementSpeed") - 0.699999988079071).abs() < 1e-9);
        assert_eq!(attr("wither", "minecraft:generic.maxHealth"), 300.0);
        assert_eq!(attr("wither", "minecraft:generic.armor"), 4.0);
        assert_eq!(attr("zombie", "minecraft:generic.followRange"), 35.0);
        assert!((attr("zombie", "minecraft:zombie.spawnReinforcements") - 0.0637417434848368).abs() < 1e-12);
        assert_eq!(attr("horse", "minecraft:horse.jumpStrength"), 0.849842654523066);
        assert_eq!(attr("skeleton_horse", "minecraft:horse.jumpStrength"), 0.7570799476134533);
        assert_eq!(attr("wolf", "minecraft:generic.maxHealth"), 8.0);
        assert_eq!(row("cow")["attributes"].as_array().unwrap().len(), 6);
        assert_eq!(row("zombie")["attributes"].as_array().unwrap().len(), 8);
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_ENTITY_ATTRIBUTES") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read entity attribute oracle");
        let mut expected: Vec<String> = text
            .lines()
            .filter(|line| line.starts_with("OK|"))
            .map(|line| line.replacen("OK|minecraft:", "OK|", 1))
            .collect();
        let mut got: Vec<String> = rows
            .iter()
            .map(|row| {
                let attrs = row["attributes"].as_array().unwrap().iter().map(|entry| {
                    let name = entry["attribute"].as_str().unwrap().strip_prefix("minecraft:").unwrap_or(entry["attribute"].as_str().unwrap());
                    format!("{}={:.8}:{:.8}", name, entry["baseValue"].as_f64().unwrap(), entry["value"].as_f64().unwrap())
                }).collect::<Vec<_>>();
                format!("OK|{}|{}|{}", row["name"].as_str().unwrap(), row["class"].as_str().unwrap(), attrs.join(","))
            })
            .collect();
        expected.sort();
        got.sort();
        assert_eq!(got, expected);
    }
}

#[cfg(test)]
mod material_tests {
    use super::*;

    #[test]
    fn material_properties_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let produced = export_material_properties(jar, &registry).expect("material properties");
        assert_eq!(produced["failureCount"], 0, "failures: {}", produced["failures"]);
        assert_eq!(produced["count"], 36);
        assert_eq!(produced["blockCount"], 254);
        let materials = produced["materials"].as_object().expect("materials");
        let air = &materials["air"];
        assert_eq!(air["staticField"], "a");
        assert_eq!(air["isOpaque"], false);
        assert_eq!(air["isSolid"], false);
        assert_eq!(air["blocksMovement"], false);
        assert_eq!(air["isLiquid"], false);
        assert_eq!(air["canBurn"], false);
        assert_eq!(air["isReplaceable"], true);
        assert_eq!(air["canBlockGrass"], false);
        assert_eq!(air["requiresNoTool"], true);
        assert_eq!(air["pushReaction"], "NORMAL");
        assert_eq!(air["mapColor"], 0);
        assert_eq!(air["mapColorIndex"], 0);
        let water = &materials["water"];
        assert_eq!(water["staticField"], "h");
        assert_eq!(water["isOpaque"], false);
        assert_eq!(water["isSolid"], true);
        assert_eq!(water["blocksMovement"], false);
        assert_eq!(water["isLiquid"], true);
        assert_eq!(water["isReplaceable"], true);
        assert_eq!(water["canBlockGrass"], false);
        assert_eq!(water["pushReaction"], "DESTROY");
        assert_eq!(water["mapColor"], 4210943);
        assert_eq!(water["mapColorIndex"], 12);
        let wood = &materials["wood"];
        assert_eq!(wood["canBurn"], true);
        assert_eq!(wood["requiresNoTool"], true);
        let rock = &materials["rock"];
        assert_eq!(rock["requiresNoTool"], false);
        assert_eq!(rock["mapColor"], 7368816);
        assert_eq!(rock["mapColorIndex"], 11);
        let leaves = &materials["leaves"];
        assert_eq!(leaves["canBurn"], true);
        assert_eq!(leaves["canBlockGrass"], false);
        assert_eq!(leaves["pushReaction"], "DESTROY");
        let glass = &materials["glass"];
        assert_eq!(glass["canBlockGrass"], false);
        assert_eq!(glass["requiresNoTool"], true);
        let barrier = &materials["barrier"];
        assert_eq!(barrier["requiresNoTool"], false);
        assert_eq!(barrier["pushReaction"], "BLOCK");
        let blocks = produced["data"].as_array().expect("blocks");
        assert_eq!(blocks.len(), 254);
        let block = |name: &str| blocks.iter().find(|row| row["name"] == name).unwrap_or_else(|| panic!("missing block {name}"));
        assert_eq!(block("air")["material"], "air");
        assert_eq!(block("stone")["material"], "rock");
        assert_eq!(block("planks")["material"], "wood");
        assert_eq!(block("water")["material"], "water");
        assert_eq!(block("lava")["material"], "lava");
        assert_eq!(block("tallgrass")["material"], "vine");
        assert_eq!(block("redstone_lamp")["material"], "redstone_light");

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_MATERIALS") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read materials oracle");
        let expected: Vec<String> = text.lines().filter(|line| !line.is_empty()).map(str::to_string).collect();
        let order = [
            "air", "grass", "ground", "wood", "rock", "iron", "anvil", "water", "lava", "leaves",
            "plants", "vine", "sponge", "cloth", "fire", "sand", "circuits", "carpet", "glass",
            "redstone_light", "tnt", "coral", "ice", "packed_ice", "snow", "crafted_snow", "cactus",
            "clay", "gourd", "dragon_egg", "portal", "cake", "web", "piston", "barrier", "structure_void",
        ];
        let mut got = Vec::new();
        for key in order {
            let row = &materials[key];
            got.push(format!(
                "OK|MAT|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                key,
                row["staticField"].as_str().unwrap(),
                row["isOpaque"],
                row["isSolid"],
                row["blocksMovement"],
                row["isLiquid"],
                row["canBurn"],
                row["isReplaceable"],
                row["canBlockGrass"],
                row["requiresNoTool"],
                row["pushReaction"].as_str().unwrap(),
                row["mapColor"],
                row["mapColorIndex"],
            ));
        }
        for row in blocks {
            got.push(format!(
                "OK|BLOCK|{}|{}|{}",
                row["id"],
                row["name"].as_str().unwrap(),
                row["material"].as_str().unwrap(),
            ));
        }
        assert_eq!(got.len(), expected.len(), "material oracle line count");
        for (index, (left, right)) in got.iter().zip(expected.iter()).enumerate() {
            assert_eq!(left, right, "material oracle mismatch at line {}", index + 1);
        }
    }
}

#[cfg(test)]
mod block_sound_tests {
    use super::*;

    #[test]
    fn block_sound_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let jar = Path::new(&jar_path);
        let registry = crate::registry::export_1_12_2(jar).expect("registry");
        let produced = export_block_sounds(jar, &registry).expect("block sounds");
        assert_eq!(produced["failureCount"], 0, "failures: {}", produced["failures"]);
        assert_eq!(produced["soundTypeCount"], 12);
        assert_eq!(produced["count"], 254);
        assert_eq!(produced["totalBlocks"], 254);
        let types = produced["soundTypes"].as_object().expect("sound types");
        assert_eq!(types.len(), 12);
        let wood = &types["wood"];
        assert_eq!(wood["staticField"], "a");
        assert_eq!(wood["volume"], 1.0);
        assert_eq!(wood["pitch"], 1.0);
        assert_eq!(wood["breakSound"], "minecraft:block.wood.break");
        assert_eq!(wood["stepSound"], "minecraft:block.wood.step");
        assert_eq!(wood["placeSound"], "minecraft:block.wood.place");
        assert_eq!(wood["hitSound"], "minecraft:block.wood.hit");
        assert_eq!(wood["fallSound"], "minecraft:block.wood.fall");
        let metal = &types["metal"];
        assert_eq!(metal["staticField"], "e");
        assert_eq!(metal["pitch"], 1.5);
        let anvil = &types["anvil"];
        assert_eq!(anvil["staticField"], "k");
        assert_eq!(anvil["volume"], 0.30000001192092896);
        let blocks = produced["data"].as_array().expect("blocks");
        assert_eq!(blocks.len(), 254);
        let block = |name: &str| blocks.iter().find(|row| row["name"] == name).unwrap_or_else(|| panic!("missing block {name}"));
        assert_eq!(block("stone")["soundType"], "stone");
        assert_eq!(block("grass")["soundType"], "grass");
        assert_eq!(block("slime")["soundType"], "slime");
        assert_eq!(block("anvil")["soundType"], "anvil");
        assert_eq!(block("planks")["soundType"], "wood");
        assert_eq!(block("log")["soundType"], "wood");
        assert_eq!(block("gravel")["soundType"], "gravel");
        assert_eq!(block("glass")["soundType"], "glass");
        assert_eq!(block("wool")["soundType"], "cloth");
        assert_eq!(block("sand")["soundType"], "sand");
        assert_eq!(block("snow_layer")["soundType"], "snow");
        assert_eq!(block("ladder")["soundType"], "ladder");

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_BLOCK_SOUNDS") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read block sounds oracle");
        let expected: Vec<String> = text.lines().filter(|line| !line.is_empty()).map(str::to_string).collect();
        let mut got = Vec::new();
        for key in ["wood", "gravel", "grass", "stone", "metal", "glass", "cloth", "sand", "snow", "ladder", "anvil", "slime"] {
            let row = &types[key];
            got.push(format!(
                "OK|ST|{}|{}|{:.9}|{:.9}|{}|{}|{}|{}|{}",
                key,
                row["staticField"].as_str().unwrap(),
                row["volume"].as_f64().unwrap(),
                row["pitch"].as_f64().unwrap(),
                row["breakSound"].as_str().unwrap(),
                row["stepSound"].as_str().unwrap(),
                row["placeSound"].as_str().unwrap(),
                row["hitSound"].as_str().unwrap(),
                row["fallSound"].as_str().unwrap(),
            ));
        }
        for row in blocks {
            got.push(format!(
                "OK|BLOCK|{}|{}|{}",
                row["id"],
                row["name"].as_str().unwrap(),
                row["soundType"].as_str().unwrap(),
            ));
        }
        assert_eq!(got.len(), expected.len(), "oracle line count");
        for (index, (left, right)) in got.iter().zip(expected.iter()).enumerate() {
            assert_eq!(left, right, "block sound oracle mismatch at line {}", index + 1);
        }
    }
}

#[cfg(test)]
mod entity_dimension_tests {
    use super::*;

    #[test]
    fn entity_dimensions_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_entity_dimensions(Path::new(&jar_path)).expect("entity dimensions");
        assert_eq!(data["entities"], 83);
        assert_eq!(data["count"], 83, "failures: {}", data["failures"]);
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let rows = data["data"].as_array().expect("dimension rows");
        assert_eq!(rows.len(), 83);
        let entity = |name: &str| rows.iter().find(|row| row["name"] == name).unwrap_or_else(|| panic!("missing entity {name}"));
        let pig = entity("pig");
        assert_eq!(pig["width"], 0.8999999761581421);
        assert_eq!(pig["height"], 0.8999999761581421);
        assert_eq!(pig["eyeHeight"], 0.7649999856948853);
        assert_eq!(pig["stepHeight"], 0.6000000238418579);
        assert_eq!(pig["fireImmune"], false);
        let cow = entity("cow");
        assert_eq!(cow["width"], 0.8999999761581421);
        assert_eq!(cow["height"], 1.399999976158142);
        assert_eq!(cow["eyeHeight"], 1.2999999523162842);
        let horse = entity("horse");
        assert_eq!(horse["height"], 1.600000023841858);
        assert_eq!(horse["eyeHeight"], 1.600000023841858);
        assert_eq!(horse["stepHeight"], 1.0);
        let dragon = entity("ender_dragon");
        assert_eq!(dragon["width"], 16.0);
        assert_eq!(dragon["height"], 8.0);
        assert_eq!(dragon["eyeHeight"], 6.800000190734863);
        assert_eq!(dragon["fireImmune"], true);
        let wither = entity("wither");
        assert_eq!(wither["width"], 0.8999999761581421);
        assert_eq!(wither["height"], 3.5);
        assert_eq!(wither["eyeHeight"], 2.9750001430511475);
        assert_eq!(wither["fireImmune"], true);
        let items = entity("item");
        assert_eq!(items["width"], 0.25);
        assert_eq!(items["height"], 0.25);
        assert_eq!(items["stepHeight"], 0.0);

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_ENTITY_DIMENSIONS") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read entity dimensions oracle");
        let expected: Vec<String> = text.lines().filter(|line| !line.is_empty()).map(str::to_string).collect();
        let mut got: Vec<String> = rows
            .iter()
            .map(|row| format!(
                "OK|{}|{}|{}|{:.9}|{:.9}|{:.9}|{:.9}|{}",
                row["id"],
                row["name"].as_str().unwrap(),
                row["class"].as_str().unwrap(),
                row["width"].as_f64().unwrap(),
                row["height"].as_f64().unwrap(),
                row["eyeHeight"].as_f64().unwrap(),
                row["stepHeight"].as_f64().unwrap(),
                row["fireImmune"].as_bool().unwrap(),
            ))
            .collect();
        got.sort_by_key(|line| line.split('|').nth(1).unwrap().parse::<i64>().unwrap_or(0));
        assert_eq!(got.len(), expected.len(), "entity dimension rows");
        for (index, (left, right)) in got.iter().zip(expected.iter()).enumerate() {
            assert_eq!(left, right, "entity dimension row {index}");
        }
    }
}

#[cfg(test)]
mod world_profile_tests {
    use super::*;

    #[test]
    fn world_profile_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_world_profile(Path::new(&jar_path)).expect("world profile");
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        assert_eq!(data["worldDefaults"]["seaLevel"], 63);
        let dimensions = data["dimensions"].as_array().expect("dimensions");
        assert_eq!(dimensions.len(), 3);
        let dimension = |name: &str| dimensions.iter().find(|row| row["name"] == name).unwrap_or_else(|| panic!("missing dimension {name}"));
        assert_eq!(dimension("overworld")["id"], 0);
        assert_eq!(dimension("overworld")["providerClass"], "ayp");
        assert_eq!(dimension("overworld")["provider"]["isSurfaceWorld"], true);
        assert_eq!(dimension("overworld")["provider"]["isSkyColored"], true);
        assert_eq!(dimension("overworld")["provider"]["cloudHeight"], 128.0);
        assert_eq!(dimension("the_nether")["id"], -1);
        assert_eq!(dimension("the_nether")["providerClass"], "ayo");
        assert_eq!(dimension("the_nether")["provider"]["isSurfaceWorld"], false);
        assert_eq!(dimension("the_nether")["provider"]["canRespawnHere"], false);
        assert_eq!(dimension("the_nether")["provider"]["isSkyColored"], true);
        assert_eq!(dimension("the_nether")["provider"]["flatVoidFogYFactor"], 1.0);
        assert_eq!(dimension("the_nether")["provider"]["defaultVoidFogYFactor"], 0.03125);
        assert_eq!(dimension("the_end")["id"], 1);
        assert_eq!(dimension("the_end")["providerClass"], "ays");
        assert_eq!(dimension("the_end")["provider"]["cloudHeight"], 8.0);
        assert_eq!(dimension("the_end")["provider"]["isSkyColored"], false);
        let world_types = data["worldTypes"].as_array().expect("world types");
        assert_eq!(world_types.len(), 7);
        let world_type = |name: &str| world_types.iter().find(|row| row["name"] == name).unwrap_or_else(|| panic!("missing world type {name}"));
        assert_eq!(world_type("default")["id"], 0);
        assert_eq!(world_type("default")["generatorVersion"], 1);
        assert_eq!(world_type("default")["versioned"], true);
        assert_eq!(world_type("default")["amplified"], false);
        assert_eq!(world_type("flat")["canBeCreated"], true);
        assert_eq!(world_type("amplified")["amplified"], true);
        assert_eq!(world_type("debug_all_block_states")["id"], 5);
        assert_eq!(world_type("default_1_1")["id"], 8);
        assert_eq!(world_type("default_1_1")["canBeCreated"], false);
        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_WORLD_PROFILE") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read world profile oracle");
        let expected: Vec<String> = text.lines().filter(|line| !line.is_empty()).map(str::to_string).collect();
        let mut got = Vec::new();
        for row in dimensions {
            let p = &row["provider"];
            got.push(format!(
                "OK|DIM|{}|{}|{}|{}|{}|{}|{}|{}|{:.5}|{:.5}|{:.5}",
                row["enum"].as_str().unwrap(),
                row["id"],
                row["name"].as_str().unwrap(),
                row["suffix"].as_str().unwrap(),
                row["providerClass"].as_str().unwrap(),
                p["isSurfaceWorld"].as_bool().unwrap(),
                p["canRespawnHere"].as_bool().unwrap(),
                p["isSkyColored"].as_bool().unwrap(),
                p["cloudHeight"].as_f64().unwrap(),
                p["flatVoidFogYFactor"].as_f64().unwrap(),
                p["defaultVoidFogYFactor"].as_f64().unwrap(),
            ));
        }
        for row in world_types {
            got.push(format!(
                "OK|WT|{}|{}|{}|{}|{}|{}",
                row["id"],
                row["name"].as_str().unwrap(),
                row["generatorVersion"],
                row["canBeCreated"].as_bool().unwrap(),
                row["versioned"].as_bool().unwrap(),
                row["amplified"].as_bool().unwrap(),
            ));
        }
        assert_eq!(got, expected);
    }
}

/// Export the configured BiomeDecorator generator instances (clay, sand,
/// gravel, flower, mushrooms, big mushroom, reeds, cactus, waterlily) and the
/// eleven WorldGenMinable ore generators built from the default overworld
/// ChunkGeneratorSettings, including their block states, vein sizes, counts
/// and height ranges / lapis center-spread placement.
pub fn export_biome_decorator_generators(jar: &Path) -> Result<Json, String> {
    use hzr_bytecode::classfile::Member;
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    vm.call_method("anh", None, "q", "()V", Vec::new(), 0)?;

    fn block_name(vm: &Vm, value: &Value) -> Option<String> {
        let Value::Object(object) = value else { return None; };
        vm.registered_blocks
            .iter()
            .find_map(|(_, name, candidate)| match candidate {
                Value::Object(registered) if Rc::ptr_eq(registered, object) => Some(name.clone()),
                _ => None,
            })
    }
    fn state_identity(vm: &mut Vm, state: &Value) -> Result<(String, i32), String> {
        let Value::State(state_obj) = state else {
            return Err(format!("expected block state, got {state:?}"));
        };
        let block_value = state_obj
            .block_object
            .clone()
            .ok_or_else(|| format!("block state has no block object ({})", state_obj.block))?;
        let block = block_name(vm, &block_value).ok_or_else(|| "block state block is not registered".to_string())?;
        let block_class = match &block_value {
            Value::Object(object) => object.borrow().class.clone(),
            _ => return Err("block state block is not an object".to_string()),
        };
        let meta = vm
            .call_method(&block_class, Some(block_value), "e", "(Lawt;)I", vec![state.clone()], 0)
            .map_err(|error| format!("state meta: {error}"))?
            .as_int()
            .ok_or_else(|| "state meta did not return int".to_string())?;
        Ok((block, meta))
    }
    fn describe_generator(vm: &mut Vm, instance: &Value) -> Result<Vec<Json>, String> {
        let class_name = match instance {
            Value::Object(object) => object.borrow().class.clone(),
            _ => return Err("generator is not an object".to_string()),
        };
        let mut result = Vec::new();
        let mut current = class_name.clone();
        let mut seen = HashSet::new();
        while !current.is_empty() && current != "java/lang/Object" && seen.insert(current.clone()) {
            let class = vm.classes.load(&current).map_err(|error| format!("load {current}: {error}"))?;
            let fields: Vec<Member> = class.fields.clone();
            for field in fields {
                if field.access & 0x0008 != 0 {
                    continue;
                }
                if current == "azu" && field.name == "a" {
                    continue;
                }
                let raw = match instance {
                    Value::Object(object) => object
                        .borrow()
                        .fields
                        .get(&format!("{current}.{}", field.name))
                        .cloned()
                        .unwrap_or(Value::Null),
                    _ => Value::Null,
                };
                let mut entry = Map::new();
                entry.insert("owner".to_string(), json!(current));
                entry.insert("name".to_string(), json!(field.name));
                match raw {
                    Value::Null => {
                        if matches!(field.descriptor.as_str(), "I" | "J" | "F" | "D" | "Z") {
                            let (kind, value) = match field.descriptor.as_str() {
                                "I" | "J" => ("int", json!(0)),
                                "F" | "D" => ("float", json!(0.0)),
                                _ => ("boolean", json!(false)),
                            };
                            entry.insert("type".to_string(), json!(kind));
                            entry.insert("value".to_string(), value);
                            result.push(Json::Object(entry));
                        }
                        continue;
                    }
                    ref value => {
                        if let Some(block) = block_name(vm, value) {
                            entry.insert("type".to_string(), json!("block"));
                            entry.insert("block".to_string(), json!(block));
                        } else if let Value::State(_) = value {
                            let (block, meta) = state_identity(vm, value)?;
                            entry.insert("type".to_string(), json!("state"));
                            entry.insert("block".to_string(), json!(block));
                            entry.insert("meta".to_string(), json!(meta));
                        } else if let Some(int) = value.as_int() {
                            entry.insert("type".to_string(), json!("int"));
                            entry.insert("value".to_string(), json!(int));
                        } else if let Some(boolean) = value.as_bool() {
                            entry.insert("type".to_string(), json!("boolean"));
                            entry.insert("value".to_string(), json!(boolean));
                        } else {
                            let number = match value {
                                Value::Float(v) => Some(*v as f64),
                                Value::Double(v) => Some(*v),
                                _ => None,
                            };
                            let Some(number) = number else {
                                return Err(format!("{class_name}.{} has unsupported value {value:?}", field.name));
                            };
                            entry.insert("type".to_string(), json!("float"));
                            entry.insert("value".to_string(), serde_json::Number::from_f64(number).map(Json::Number).unwrap());
                        }
                    }
                }
                result.push(Json::Object(entry));
            }
            current = class.super_name.clone();
        }
        Ok(result)
    }

    fn static_block(vm: &mut Vm, field: &str) -> Result<Value, String> {
        vm.get_static("aox", field, "Laow;").map_err(|error| format!("aox.{field}: {error}"))
    }
    fn default_state_of(vm: &mut Vm, block: Value) -> Result<Value, String> {
        let class = match &block {
            Value::Object(object) => object.borrow().class.clone(),
            _ => return Err("block is not an object".to_string()),
        };
        vm.call_method(&class, Some(block), "t", "()Lawt;", Vec::new(), 0)
            .map_err(|error| format!("block default state: {error}"))
    }
    fn stone_variant_state(vm: &mut Vm, variant: &str) -> Result<Value, String> {
        let base = static_block(vm, "b")?;
        let state = default_state_of(vm, base)?;
        let key = vm.get_static("auh", "a", "Laxh;").map_err(|error| format!("auh.a: {error}"))?;
        let value = vm.get_static("auh$a", variant, "Lauh$a;").map_err(|error| format!("auh$a.{variant}: {error}"))?;
        if !matches!(state, Value::State(_)) {
            return Err("stone default state is not a block state".to_string());
        }
        vm.call_method("awt", Some(state), "a", "(Laxj;Ljava/lang/Comparable;)Lawt;", vec![key, value], 0)
            .map_err(|error| format!("stone variant {variant}: {error}"))
    }

    let factory = Value::Object(Rc::new(RefCell::new(Object {
        class: "ayx$a".to_string(),
        fields: BTreeMap::new(),
    })));
    vm.construct("ayx$a", "()V", factory.clone(), Vec::new(), 0)?;
    let settings = vm.call_method("ayx$a", Some(factory), "b", "()Layx;", Vec::new(), 0)?;
    let setting = |name: &str| -> Result<i32, String> {
        // Field letters are the same as the stage30 ChunkGeneratorSettings table.
        let field = match name {
            "dirtSize" => "J", "dirtCount" => "K", "dirtMinHeight" => "L", "dirtMaxHeight" => "M",
            "gravelSize" => "N", "gravelCount" => "O", "gravelMinHeight" => "P", "gravelMaxHeight" => "Q",
            "graniteSize" => "R", "graniteCount" => "S", "graniteMinHeight" => "T", "graniteMaxHeight" => "U",
            "dioriteSize" => "V", "dioriteCount" => "W", "dioriteMinHeight" => "X", "dioriteMaxHeight" => "Y",
            "andesiteSize" => "Z", "andesiteCount" => "aa", "andesiteMinHeight" => "ab", "andesiteMaxHeight" => "ac",
            "coalSize" => "ad", "coalCount" => "ae", "coalMinHeight" => "af", "coalMaxHeight" => "ag",
            "ironSize" => "ah", "ironCount" => "ai", "ironMinHeight" => "aj", "ironMaxHeight" => "ak",
            "goldSize" => "al", "goldCount" => "am", "goldMinHeight" => "an", "goldMaxHeight" => "ao",
            "redstoneSize" => "ap", "redstoneCount" => "aq", "redstoneMinHeight" => "ar", "redstoneMaxHeight" => "as",
            "diamondSize" => "at", "diamondCount" => "au", "diamondMinHeight" => "av", "diamondMaxHeight" => "aw",
            "lapisSize" => "ax", "lapisCount" => "ay", "lapisCenterHeight" => "az", "lapisSpread" => "aA",
            _ => return Err(format!("unknown setting {name}")),
        };
        Vm::field_of(&settings, field).as_int().ok_or_else(|| format!("setting {name} missing"))
    };

    let mut failures = Vec::new();
    let mut ores = Vec::new();
    let ore_specs: [(&str, &str, &str, &str, bool); 11] = [
        ("g", "dirt", "d", "dirt", false),
        ("h", "gravel", "n", "gravel", false),
        ("i", "granite", "variant:b", "granite", false),
        ("j", "diorite", "variant:d", "diorite", false),
        ("k", "andesite", "variant:f", "andesite", false),
        ("l", "coal", "q", "coal", false),
        ("m", "iron", "p", "iron", false),
        ("n", "gold", "o", "gold", false),
        ("o", "redstone", "aC", "redstone", false),
        ("p", "diamond", "ag", "diamond", false),
        ("q", "lapis", "x", "lapis", true),
    ];
    for (field, ore, block_spec, setting_prefix, centered) in ore_specs {
        let state = if let Some(variant) = block_spec.strip_prefix("variant:") {
            stone_variant_state(&mut vm, variant)
        } else {
            match static_block(&mut vm, block_spec) {
                Ok(block) => default_state_of(&mut vm, block),
                Err(error) => Err(error),
            }
        };
        let state = match state {
            Ok(state) => state,
            Err(error) => {
                failures.push(format!("{ore}: {error}"));
                continue;
            }
        };
        let (block, meta) = match state_identity(&mut vm, &state) {
            Ok(pair) => pair,
            Err(error) => {
                failures.push(format!("{ore}: {error}"));
                continue;
            }
        };
        let size = match setting(&format!("{setting_prefix}Size")) {
            Ok(value) => value,
            Err(error) => {
                failures.push(error);
                continue;
            }
        };
        // Build the real WorldGenMinable object to verify the class and fields.
        let minable = Value::Object(Rc::new(RefCell::new(Object {
            class: "bal".to_string(),
            fields: BTreeMap::new(),
        })));
        if let Err(error) = vm.construct("bal", "(Lawt;I)V", minable.clone(), vec![state.clone(), Value::Int(size as i32)], 0) {
            failures.push(format!("{ore} WorldGenMinable: {error}"));
            continue;
        }
        let count = setting(&format!("{setting_prefix}Count"));
        if centered {
            let center = setting(&format!("{setting_prefix}CenterHeight"));
            let spread = setting(&format!("{setting_prefix}Spread"));
            match (count, center, spread) {
                (Ok(count), Ok(center), Ok(spread)) => ores.push(json!({
                    "field": field,
                    "ore": ore,
                    "class": "bal",
                    "block": block,
                    "meta": meta,
                    "size": size,
                    "count": count,
                    "placement": "center",
                    "centerHeight": center,
                    "spread": spread,
                })),
                _ => failures.push(format!("{ore}: missing lapis placement settings")),
            }
        } else {
            let min = setting(&format!("{setting_prefix}MinHeight"));
            let max = setting(&format!("{setting_prefix}MaxHeight"));
            match (count, min, max) {
                (Ok(count), Ok(min), Ok(max)) => ores.push(json!({
                    "field": field,
                    "ore": ore,
                    "class": "bal",
                    "block": block,
                    "meta": meta,
                    "size": size,
                    "count": count,
                    "placement": "range",
                    "minHeight": min,
                    "maxHeight": max,
                })),
                _ => failures.push(format!("{ore}: missing height settings")),
            }
        }
    }

    let decorator = Value::Object(Rc::new(RefCell::new(Object {
        class: "ank".to_string(),
        fields: BTreeMap::new(),
    })));
    vm.construct("ank", "()V", decorator.clone(), Vec::new(), 0)?;
    let generator_specs: [(&str, &str, &str); 10] = [
        ("d", "clay", "azn"),
        ("e", "sand", "baq"),
        ("f", "gravel", "baq"),
        ("r", "flower", "azv"),
        ("s", "brown_mushroom", "azl"),
        ("t", "red_mushroom", "azl"),
        ("u", "big_mushroom", "bab"),
        ("v", "reeds", "bao"),
        ("w", "cactus", "azm"),
        ("x", "waterlily", "baz"),
    ];
    let mut generators = Vec::new();
    for (field, kind, expected_class) in generator_specs {
        let value = Vm::field_of(&decorator, field);
        let class_name = match &value {
            Value::Object(object) => object.borrow().class.clone(),
            _ => {
                failures.push(format!("generator {field} ({kind}) is missing"));
                continue;
            }
        };
        if class_name != expected_class {
            failures.push(format!("generator {field} ({kind}): class {class_name} != {expected_class}"));
            continue;
        }
        match describe_generator(&mut vm, &value) {
            Ok(fields) => generators.push(json!({
                "field": field,
                "kind": kind,
                "class": class_name,
                "fields": fields,
            })),
            Err(error) => failures.push(format!("generator {field} ({kind}): {error}")),
        }
    }

    Ok(json!({
        "oreCount": ores.len(),
        "generatorCount": generators.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "ores": ores,
        "generators": generators,
    }))
}

#[cfg(test)]
mod biome_decorator_generator_tests {
    use super::*;
    #[test]
    fn biome_decorator_generators_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_biome_decorator_generators(Path::new(&jar_path)).expect("biome decorator generators");
        assert_eq!(data["oreCount"], 11, "data: {data}");
        assert_eq!(data["generatorCount"], 10, "data: {data}");
        assert_eq!(data["failureCount"], 0, "failures: {}", data["failures"]);
        let ores = data["ores"].as_array().expect("ores");
        let generators = data["generators"].as_array().expect("generators");
        assert_eq!(ores.len(), 11);
        assert_eq!(generators.len(), 10);
        let ore = |name: &str| -> &Json {
            ores.iter().find(|row| row["ore"] == name).unwrap_or_else(|| panic!("missing ore {name}"))
        };
        let dirt = ore("dirt");
        assert_eq!(dirt["block"], "dirt");
        assert_eq!(dirt["meta"], 0);
        assert_eq!(dirt["size"], 33);
        assert_eq!(dirt["count"], 10);
        assert_eq!(dirt["placement"], "range");
        assert_eq!(dirt["minHeight"], 0);
        assert_eq!(dirt["maxHeight"], 256);
        let granite = ore("granite");
        assert_eq!(granite["block"], "stone");
        assert_eq!(granite["meta"], 1);
        assert_eq!(granite["maxHeight"], 80);
        let coal = ore("coal");
        assert_eq!(coal["block"], "coal_ore");
        assert_eq!(coal["size"], 17);
        assert_eq!(coal["count"], 20);
        assert_eq!(coal["maxHeight"], 128);
        let redstone = ore("redstone");
        assert_eq!(redstone["block"], "redstone_ore");
        assert_eq!(redstone["size"], 8);
        assert_eq!(redstone["count"], 8);
        assert_eq!(redstone["maxHeight"], 16);
        let lapis = ore("lapis");
        assert_eq!(lapis["block"], "lapis_ore");
        assert_eq!(lapis["size"], 7);
        assert_eq!(lapis["count"], 1);
        assert_eq!(lapis["placement"], "center");
        assert_eq!(lapis["centerHeight"], 16);
        assert_eq!(lapis["spread"], 16);
        let generator = |kind: &str| -> &Json {
            generators.iter().find(|row| row["kind"] == kind).unwrap_or_else(|| panic!("missing generator {kind}"))
        };
        let field = |row: &Json, key: &str| -> Option<Json> {
            row["fields"].as_array().and_then(|fields| fields.iter().find(|field| {
                format!("{}.{}:{}", field["owner"].as_str().unwrap(), field["name"].as_str().unwrap(), field["type"].as_str().unwrap()) == key
            })).cloned()
        };
        let clay = generator("clay");
        assert_eq!(clay["class"], "azn");
        assert_eq!(field(clay, "azn.a:block").unwrap()["block"], "clay");
        assert_eq!(field(clay, "azn.b:int").unwrap()["value"], 4);
        let flower = generator("flower");
        assert_eq!(flower["class"], "azv");
        assert_eq!(field(flower, "azv.a:block").unwrap()["block"], "yellow_flower");
        let flower_state = field(flower, "azv.b:state").unwrap();
        assert_eq!(flower_state["block"], "yellow_flower");
        assert_eq!(flower_state["meta"], 0);
        let brown = generator("brown_mushroom");
        assert_eq!(brown["class"], "azl");
        assert_eq!(field(brown, "azl.a:block").unwrap()["block"], "brown_mushroom");
        let big = generator("big_mushroom");
        assert_eq!(big["class"], "bab");
        assert_eq!(big["fields"].as_array().unwrap().len(), 0);
        let reeds = generator("reeds");
        assert_eq!(reeds["class"], "bao");
        assert_eq!(reeds["fields"].as_array().unwrap().len(), 0);

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_BIOME_DECORATOR_GENERATORS") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read decorator generator oracle");
        let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(lines.len(), 21);
        let mut seen_ores = std::collections::HashSet::new();
        let mut seen_generators = std::collections::HashSet::new();
        for line in lines {
            let parts: Vec<&str> = line.split('|').collect();
            match parts[1] {
                "GENERATOR" => {
                    assert_eq!(parts.len(), 6, "bad generator oracle {line}");
                    let row = generators.iter().find(|row| row["field"].as_str() == Some(parts[2]))
                        .unwrap_or_else(|| panic!("missing generator field {}", parts[2]));
                    assert_eq!(row["kind"].as_str(), Some(parts[3]));
                    assert_eq!(row["class"].as_str(), Some(parts[4]));
                    assert!(seen_generators.insert(parts[2].to_string()));
                    let expected: Vec<&str> = if parts[5].is_empty() { Vec::new() } else { parts[5].split(';').collect() };
                    let fields = row["fields"].as_array().unwrap();
                    assert_eq!(fields.len(), expected.len(), "field count for {}", parts[2]);
                    for spec in expected {
                        let (key, want) = spec.split_once('=').unwrap();
                        let (key, type_name) = key.split_once(':').unwrap();
                        let (owner, name) = key.split_once('.').unwrap();
                        let got = fields.iter().find(|field| {
                            field["owner"].as_str() == Some(owner)
                                && field["name"].as_str() == Some(name)
                                && field["type"].as_str() == Some(type_name)
                        }).unwrap_or_else(|| panic!("missing field {key} on {}", parts[2]));
                        match type_name {
                            "block" => assert_eq!(got["block"].as_str(), Some(want)),
                            "state" => assert_eq!(format!("{}:{}", got["block"].as_str().unwrap(), got["meta"].as_i64().unwrap()), want),
                            "boolean" => assert_eq!(got["value"].as_bool().map(|v| v.to_string()).as_deref(), Some(want)),
                            "int" | "long" => assert_eq!(got["value"].as_i64().map(|v| v.to_string()).as_deref(), Some(want)),
                            "float" | "double" => {
                                let want: f64 = want.parse().unwrap();
                                assert!((got["value"].as_f64().unwrap() - want).abs() < 1e-6);
                            }
                            other => panic!("unexpected field type {other}"),
                        }
                    }
                }
                "ORE" => {
                    assert_eq!(parts.len(), 11, "bad ore oracle {line}");
                    let row = ores.iter().find(|row| row["field"].as_str() == Some(parts[2]))
                        .unwrap_or_else(|| panic!("missing ore field {}", parts[2]));
                    assert_eq!(row["ore"].as_str(), Some(parts[3]));
                    assert_eq!(row["class"].as_str(), Some(parts[4]));
                    let (block, meta) = parts[5].split_once(':').unwrap();
                    assert_eq!(row["block"].as_str(), Some(block));
                    assert_eq!(row["meta"].as_i64().map(|v| v.to_string()).as_deref(), Some(meta));
                    assert_eq!(row["size"].as_i64().map(|v| v.to_string()).as_deref(), Some(parts[6]));
                    assert_eq!(row["count"].as_i64().map(|v| v.to_string()).as_deref(), Some(parts[7]));
                    assert_eq!(row["placement"].as_str(), Some(parts[8]));
                    if parts[8] == "center" {
                        assert_eq!(row["centerHeight"].as_i64().map(|v| v.to_string()).as_deref(), Some(parts[9]));
                        assert_eq!(row["spread"].as_i64().map(|v| v.to_string()).as_deref(), Some(parts[10]));
                    } else {
                        assert_eq!(row["minHeight"].as_i64().map(|v| v.to_string()).as_deref(), Some(parts[9]));
                        assert_eq!(row["maxHeight"].as_i64().map(|v| v.to_string()).as_deref(), Some(parts[10]));
                    }
                    assert!(seen_ores.insert(parts[2].to_string()));
                }
                other => panic!("unexpected oracle line kind {other}"),
            }
        }
        assert_eq!(seen_ores.len(), 11);
        assert_eq!(seen_generators.len(), 10);
    }
}

/// Export weighted structure-piece tables: the 11 stronghold piece weights,
/// the 8-9 village piece weights for each of the three village sizes, and the
/// Nether fortress structure mob spawn list.
pub fn export_structure_piece_weights(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;

    fn field_by_name(value: &Value, suffix: &str) -> Option<Value> {
        let Value::Object(object) = value else { return None; };
        let borrowed = object.borrow();
        borrowed
            .fields
            .iter()
            .find(|(key, _)| key.as_str() == suffix || key.ends_with(&format!(".{suffix}")))
            .map(|(_, value)| value.clone())
    }
    fn class_field(value: &Value) -> Option<String> {
        match &field_by_name(value, "a")? {
            Value::Class(name) => Some(name.clone()),
            Value::Str(name) => Some(name.clone()),
            Value::Object(object) => match object.borrow().fields.get("name") {
                Some(Value::Str(name)) => Some(name.clone()),
                _ => None,
            },
            _ => None,
        }
    }
    fn stronghold_name(class: &str) -> String {
        match class {
            "bbt$n" => "straight".to_string(),
            "bbt$h" => "prison".to_string(),
            "bbt$d" => "left_turn".to_string(),
            "bbt$i" => "right_turn".to_string(),
            "bbt$j" => "room_crossing".to_string(),
            "bbt$o" => "stairs_straight".to_string(),
            "bbt$l" => "stairs".to_string(),
            "bbt$c" => "crossing".to_string(),
            "bbt$a" => "chest_corridor".to_string(),
            "bbt$e" => "library".to_string(),
            "bbt$g" => "portal_room".to_string(),
            other => other.to_string(),
        }
    }
    fn village_name(class: &str) -> String {
        match class {
            "bcb$a" => "house1".to_string(),
            "bcb$b" => "field1".to_string(),
            "bcb$c" => "field2".to_string(),
            "bcb$d" => "torch".to_string(),
            "bcb$f" => "hall".to_string(),
            "bcb$g" => "house4_garden".to_string(),
            "bcb$h" => "wood_hut".to_string(),
            "bcb$i" => "church".to_string(),
            "bcb$j" => "house2".to_string(),
            "bcb$k" => "start".to_string(),
            "bcb$l" => "path".to_string(),
            "bcb$m" => "house3".to_string(),
            "bcb$n" => "village".to_string(),
            "bcb$o" => "road".to_string(),
            "bcb$p" => "well".to_string(),
            other => other.to_string(),
        }
    }
    let weight_row = |item: &Value, name: &str, row_class: &str| -> Result<Json, String> {
        let class = class_field(item).ok_or_else(|| format!("{row_class}: missing piece class"))?;
        let weight = field_by_name(item, "b").and_then(|v| v.as_int()).ok_or_else(|| format!("{row_class}: missing weight"))?;
        let placed = field_by_name(item, "c").and_then(|v| v.as_int()).unwrap_or(0);
        let max_place = field_by_name(item, "d").and_then(|v| v.as_int()).ok_or_else(|| format!("{row_class}: missing max place count"))?;
        Ok(json!({
            "class": class,
            "piece": name,
            "weight": weight,
            "placedCount": placed,
            "maxPlaceCount": max_place,
        }))
    };

    let mut failures = Vec::new();
    let mut stronghold_pieces = Vec::new();
    match vm.get_static("bbt", "b", "[Lbbt$f;") {
        Ok(Value::Array(items)) => {
            for item in items.borrow().iter() {
                let class = class_field(item).unwrap_or_default();
                match weight_row(item, &stronghold_name(&class), "stronghold piece") {
                    Ok(row) => stronghold_pieces.push(row),
                    Err(error) => failures.push(error),
                }
            }
        }
        Ok(other) => failures.push(format!("stronghold piece array has wrong type: {other:?}")),
        Err(error) => failures.push(format!("stronghold piece array: {error}")),
    }

    let mut village_sizes = Vec::new();
    for size in 0i32..=2 {
        let village_random = Value::Object(Rc::new(RefCell::new(Object {
            class: "java/util/Random".to_string(),
            fields: BTreeMap::from([("random.seed".to_string(), Value::Long(0x5DEECE66D))]),
        })));
        let list = vm.call_static(
            "bcb",
            "a",
            "(Ljava/util/Random;I)Ljava/util/List;",
            vec![village_random, Value::Int(size)],
            0,
        );
        let items = match list {
            Ok(Value::Array(items)) => items.borrow().clone(),
            Ok(other) => {
                failures.push(format!("village size {size}: result is not a list: {other:?}"));
                continue;
            }
            Err(error) => {
                failures.push(format!("village size {size}: {error}"));
                continue;
            }
        };
        let mut pieces = Vec::new();
        for item in &items {
            let class = class_field(item).unwrap_or_default();
            match weight_row(item, &village_name(&class), "village piece") {
                Ok(row) => pieces.push(row),
                Err(error) => failures.push(error),
            }
        }
        village_sizes.push(json!({"size": size, "pieces": pieces}));
    }

    // Entity class -> registry name for the Nether fortress spawn list.
    let entity_class = vm.classes.load("vi")?;
    let method = entity_class
        .methods
        .iter()
        .find(|method| method.name == "c" && method.descriptor == "()V")
        .cloned()
        .ok_or_else(|| "EntityList.registerEntities (vi.c()V) not found".to_string())?;
    vm.exec_method(entity_class, &method, None, Vec::new(), 0)?;
    let entity_names: BTreeMap<String, String> = vm
        .captured_entities
        .iter()
        .map(|(_, name, class_name, _)| (class_name.clone(), name.clone()))
        .collect();

    let mut fortress_spawns = Vec::new();
    let fortress = Value::Object(Rc::new(RefCell::new(Object {
        class: "bbm".to_string(),
        fields: BTreeMap::new(),
    })));
    if let Err(error) = vm.construct("bbm", "()V", fortress.clone(), Vec::new(), 0) {
        failures.push(format!("nether bridge constructor: {error}"));
    } else {
        match field_by_name(&fortress, "a") {
            Some(Value::Array(items)) => {
                for item in items.borrow().iter() {
                    let class = match field_by_name(item, "b") {
                        Some(Value::Class(name)) => name.clone(),
                        other => {
                            failures.push(format!("fortress spawn: bad entity class {other:?}"));
                            continue;
                        }
                    };
                    let weight = field_by_name(item, "a").and_then(|v| v.as_int());
                    let min_group = field_by_name(item, "c").and_then(|v| v.as_int());
                    let max_group = field_by_name(item, "d").and_then(|v| v.as_int());
                    match (weight, min_group, max_group) {
                        (Some(weight), Some(min_group), Some(max_group)) => {
                            let entity = entity_names.get(&class).cloned().unwrap_or_default().to_ascii_lowercase();
                            fortress_spawns.push(json!({
                                "class": class,
                                "entity": entity,
                                "weight": weight,
                                "minGroup": min_group,
                                "maxGroup": max_group,
                            }));
                        }
                        _ => failures.push(format!("fortress spawn {class}: missing weight/group fields")),
                    }
                }
            }
            Some(other) => failures.push(format!("nether bridge field a is not a list: {other:?}")),
            None => failures.push("nether bridge field a missing".to_string()),
        }
    }

    Ok(json!({
        "strongholdPieceCount": stronghold_pieces.len(),
        "villageSizes": village_sizes.len(),
        "fortressSpawnCount": fortress_spawns.len(),
        "failureCount": failures.len(),
        "failures": failures,
        "strongholdPieces": stronghold_pieces,
        "villagePieces": village_sizes,
        "fortressSpawns": fortress_spawns,
    }))
}

#[cfg(test)]
mod structure_piece_weight_tests {
    use super::*;
    #[test]
    fn structure_piece_weights_export_and_match_oracle_when_available() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_structure_piece_weights(Path::new(&jar_path)).expect("structure piece weights");
        assert_eq!(data["failureCount"], 0, "data: {data}");
        assert_eq!(data["strongholdPieceCount"], 11, "data: {data}");
        assert_eq!(data["villageSizes"], 3);
        assert_eq!(data["fortressSpawnCount"], 5);
        let stronghold = data["strongholdPieces"].as_array().expect("stronghold pieces");
        let villages = data["villagePieces"].as_array().expect("village pieces");
        let fortress = data["fortressSpawns"].as_array().expect("fortress spawns");
        assert_eq!(stronghold.len(), 11);
        assert_eq!(villages.len(), 3);
        assert_eq!(fortress.len(), 5);
        assert_eq!(stronghold[0]["class"], "bbt$n");
        assert_eq!(stronghold[0]["piece"], "straight");
        assert_eq!(stronghold[0]["weight"], 40);
        assert_eq!(stronghold[0]["maxPlaceCount"], 0);
        assert!(stronghold.iter().any(|row| row["class"] == "bbt$g" && row["piece"] == "portal_room" && row["weight"] == 20 && row["maxPlaceCount"] == 1));
        assert!(stronghold.iter().any(|row| row["class"] == "bbt$j" && row["piece"] == "room_crossing" && row["weight"] == 10 && row["maxPlaceCount"] == 6));
        let v0 = villages[0]["pieces"].as_array().unwrap();
        let v1 = villages[1]["pieces"].as_array().unwrap();
        let v2 = villages[2]["pieces"].as_array().unwrap();
        assert_eq!((v0.len(), v1.len(), v2.len()), (8, 8, 8), "village data: {data}");
        assert!(v0.iter().any(|row| row["class"] == "bcb$g" && row["piece"] == "house4_garden" && row["weight"] == 4 && row["maxPlaceCount"] == 2));
        assert!(v1.iter().any(|row| row["class"] == "bcb$g" && row["maxPlaceCount"] == 5));
        assert!(v2.iter().any(|row| row["class"] == "bcb$h" && row["piece"] == "wood_hut" && row["maxPlaceCount"] == 8));
        assert!(fortress.iter().any(|row| row["class"] == "acq" && row["entity"] == "blaze" && row["weight"] == 10 && row["minGroup"] == 2 && row["maxGroup"] == 3));
        assert!(fortress.iter().any(|row| row["class"] == "add" && row["entity"] == "magma_cube" && row["weight"] == 3));
        assert!(fortress.iter().any(|row| row["class"] == "ads" && row["entity"] == "wither_skeleton" && row["weight"] == 8 && row["minGroup"] == 5 && row["maxGroup"] == 5));

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_STRUCTURE_PIECE_WEIGHTS") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read structure piece weight oracle");
        let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(lines.len(), 40);
        let mut seen_stronghold = std::collections::HashSet::new();
        let mut seen_village = std::collections::HashSet::new();
        let mut seen_fortress = std::collections::HashSet::new();
        for line in lines {
            let parts: Vec<&str> = line.split('|').collect();
            assert_eq!(parts[0], "OK");
            match parts[1] {
                "STRONGHOLD" => {
                    assert_eq!(parts.len(), 6, "bad stronghold oracle {line}");
                    let row = stronghold.iter().find(|row| row["class"].as_str() == Some(parts[2]))
                        .unwrap_or_else(|| panic!("missing stronghold piece {}", parts[2]));
                    assert_eq!(row["weight"].as_i64().unwrap().to_string(), parts[3]);
                    assert_eq!(row["placedCount"].as_i64().unwrap().to_string(), parts[4]);
                    assert_eq!(row["maxPlaceCount"].as_i64().unwrap().to_string(), parts[5]);
                    assert!(row["piece"].as_str().map(|s| !s.is_empty() && s != parts[2]).unwrap_or(false), "missing semantic name for {}", parts[2]);
                    assert!(seen_stronghold.insert(parts[2].to_string()));
                }
                "VILLAGE" => {
                    assert_eq!(parts.len(), 7, "bad village oracle {line}");
                    let size: usize = parts[2].parse().unwrap();
                    let pieces = villages[size]["pieces"].as_array().unwrap();
                    let row = pieces.iter().find(|row| row["class"].as_str() == Some(parts[3]))
                        .unwrap_or_else(|| panic!("missing village piece {} size {size}", parts[3]));
                    assert_eq!(row["weight"].as_i64().unwrap().to_string(), parts[4]);
                    assert_eq!(row["placedCount"].as_i64().unwrap().to_string(), parts[5]);
                    assert_eq!(row["maxPlaceCount"].as_i64().unwrap().to_string(), parts[6]);
                    assert!(row["piece"].as_str().map(|s| !s.is_empty() && s != parts[3]).unwrap_or(false), "missing semantic name for {}", parts[3]);
                    assert!(seen_village.insert(format!("{size}:{}", parts[3])));
                }
                "FORTRESS" => {
                    assert_eq!(parts.len(), 6, "bad fortress oracle {line}");
                    let row = fortress.iter().find(|row| row["class"].as_str() == Some(parts[2]))
                        .unwrap_or_else(|| panic!("missing fortress spawn {}", parts[2]));
                    assert_eq!(row["weight"].as_i64().unwrap().to_string(), parts[3]);
                    assert_eq!(row["minGroup"].as_i64().unwrap().to_string(), parts[4]);
                    assert_eq!(row["maxGroup"].as_i64().unwrap().to_string(), parts[5]);
                    assert!(row["entity"].as_str().map(|s| !s.is_empty()).unwrap_or(false), "missing entity name for {}", parts[2]);
                    assert!(seen_fortress.insert(parts[2].to_string()));
                }
                other => panic!("unexpected oracle kind {other}"),
            }
        }
        assert_eq!(seen_stronghold.len(), 11);
        assert_eq!(seen_village.len(), 24);
        assert_eq!(seen_fortress.len(), 5);
    }
}

/// Export the 1.12.2 villager trade template table from EntityVillager's
/// static DEFAULT_TRADE_LIST_MAP (`ady.bP`). The table is indexed by
/// profession, career and career level, and each entry records the canonical
/// trade kind with its item, stack and price ranges.
pub fn export_villager_trades(jar: &Path) -> Result<Json, String> {
    use std::collections::BTreeMap;
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    fn obj_field(value: &Value, suffix: &str) -> Option<Value> {
        let Value::Object(object) = value else { return None; };
        let borrowed = object.borrow();
        borrowed.fields.iter()
            .find(|(key, _)| key.as_str() == suffix || key.ends_with(&format!(".{suffix}")))
            .map(|(_, value)| value.clone())
    }
    fn value_array(value: &Value, context: &str) -> Result<Vec<Value>, String> {
        match value {
            Value::Array(items) => Ok(items.borrow().clone()),
            other => Err(format!("{context}: expected array, got {other:?}")),
        }
    }
    fn int_value(value: &Value, context: &str) -> Result<i32, String> {
        if let Some(number) = value.as_int() {
            return Ok(number);
        }
        if let Value::Object(object) = value {
            let borrowed = object.borrow();
            if let Some(number) = borrowed.fields.get("value").and_then(Value::as_int) {
                return Ok(number);
            }
        }
        Err(format!("{context}: expected int, got {value:?}"))
    }
    fn item_name(vm: &Vm, value: &Value, context: &str) -> Result<String, String> {
        match value {
            Value::Object(target) => vm.captured_items.iter()
                .find(|(_, _, item)| matches!(item, Value::Object(o) if Rc::ptr_eq(o, target)))
                .map(|(_, name, _)| name.clone())
                .ok_or_else(|| {
                    let target_class = target.borrow().class.clone();
                    let candidates: Vec<String> = vm.captured_items.iter().filter(|(_, _, item)| matches!(item, Value::Object(o) if o.borrow().class == target_class)).map(|(id, name, _)| format!("{id}:{name}")).collect();
                    format!("{context}: unknown item object class={target_class} candidates={candidates:?}")
                }),
            other => Err(format!("{context}: expected item object, got {other:?}")),
        }
    }
    fn price_json(value: &Value, context: &str) -> Result<Json, String> {
        let min = obj_field(value, "a").ok_or_else(|| format!("{context}: price missing min"))?;
        let max = obj_field(value, "b").ok_or_else(|| format!("{context}: price missing max"))?;
        Ok(json!({
            "min": int_value(&min, &format!("{context}.min"))?,
            "max": int_value(&max, &format!("{context}.max"))?,
        }))
    }
    fn stack_json(vm: &Vm, value: &Value, context: &str) -> Result<Json, String> {
        let first = obj_field(value, "first").ok_or_else(|| format!("{context}: stack missing first"))?;
        let count = obj_field(value, "count").ok_or_else(|| format!("{context}: stack missing count"))?;
        let meta = obj_field(value, "meta").ok_or_else(|| format!("{context}: stack missing meta"))?;
        Ok(json!({
            "item": item_name(vm, &first, context)?,
            "count": int_value(&count, &format!("{context}.count"))?,
            "meta": int_value(&meta, &format!("{context}.meta"))?,
        }))
    }
    const PROFESSION_NAMES: [(&str, &[&str]); 6] = [
        ("farmer", &["farmer", "fisherman", "shepherd", "fletcher"]),
        ("librarian", &["librarian", "cartographer"]),
        ("cleric", &["cleric"]),
        ("smith", &["armor", "weapon", "tool"]),
        ("butcher", &["butcher", "leather"]),
        ("nitwit", &["nitwit"]),
    ];
    let table = vm.get_static("ady", "bP", "[[[[Lady$f;")
        .map_err(|error| format!("ady.bP: {error}"))?;
    let profession_values = value_array(&table, "ady.bP")?;
    if profession_values.len() != PROFESSION_NAMES.len() {
        return Err(format!("villager professions {} != {}", profession_values.len(), PROFESSION_NAMES.len()));
    }
    let mut professions = Vec::new();
    let mut kind_counts = BTreeMap::<String, usize>::new();
    let mut total_careers = 0usize;
    let mut total_levels = 0usize;
    let mut total_trades = 0usize;
    for (profession_index, profession_value) in profession_values.iter().enumerate() {
        let (profession_name, career_names) = PROFESSION_NAMES[profession_index];
        let career_values = value_array(profession_value, &format!("profession {profession_index}"))?;
        if career_values.len() != career_names.len() {
            return Err(format!("profession {profession_name} careers {} != {}", career_values.len(), career_names.len()));
        }
        let mut careers = Vec::new();
        let mut profession_trades = 0usize;
        for (career_index, career_value) in career_values.iter().enumerate() {
            let level_values = value_array(career_value, &format!("career {profession_name}.{}", career_names[career_index]))?;
            let mut levels = Vec::new();
            for (level_index, level_value) in level_values.iter().enumerate() {
                let trade_values = value_array(level_value, &format!("level {profession_name}.{}.{level_index}", career_names[career_index]))?;
                let mut trades = Vec::new();
                for (trade_index, trade) in trade_values.iter().enumerate() {
                    let context = format!("trade {profession_name}.{}.{level_index}.{trade_index}", career_names[career_index]);
                    let Value::Object(object) = trade else {
                        return Err(format!("{context}: expected trade object"));
                    };
                    let class = object.borrow().class.clone();
                    let context = format!("{context}[{class}]");
                    let row = match class.as_str() {
                        "ady$a" => {
                            let item = obj_field(trade, "a").ok_or_else(|| format!("{context}: missing item"))?;
                            let price = obj_field(trade, "b").ok_or_else(|| format!("{context}: missing price"))?;
                            json!({
                                "kind": "emerald_for_items",
                                "item": item_name(&vm, &item, &context)?,
                                "price": price_json(&price, &context)?,
                            })
                        }
                        "ady$b" => json!({"kind": "enchanted_book_for_emeralds"}),
                        "ady$c" => {
                            let stack = obj_field(trade, "a").ok_or_else(|| format!("{context}: missing stack"))?;
                            let price = obj_field(trade, "b").ok_or_else(|| format!("{context}: missing price"))?;
                            json!({
                                "kind": "enchanted_item_for_emeralds",
                                "stack": stack_json(&vm, &stack, &context)?,
                                "price": price_json(&price, &context)?,
                            })
                        }
                        "ady$d" => {
                            let buy = obj_field(trade, "a").ok_or_else(|| format!("{context}: missing buy stack"))?;
                            let buy_price = obj_field(trade, "b").ok_or_else(|| format!("{context}: missing buy price"))?;
                            let sell = obj_field(trade, "c").ok_or_else(|| format!("{context}: missing sell stack"))?;
                            let sell_price = obj_field(trade, "d").ok_or_else(|| format!("{context}: missing sell price"))?;
                            json!({
                                "kind": "item_and_emerald_to_item",
                                "buy": stack_json(&vm, &buy, &format!("{context}.buy"))?,
                                "buyPrice": price_json(&buy_price, &context)?,
                                "sell": stack_json(&vm, &sell, &format!("{context}.sell"))?,
                                "sellPrice": price_json(&sell_price, &context)?,
                            })
                        }
                        "ady$e" => {
                            let stack = obj_field(trade, "a").ok_or_else(|| format!("{context}: missing stack"))?;
                            let price = obj_field(trade, "b").ok_or_else(|| format!("{context}: missing price"))?;
                            json!({
                                "kind": "item_for_emeralds",
                                "stack": stack_json(&vm, &stack, &context)?,
                                "price": price_json(&price, &context)?,
                            })
                        }
                        "ady$h" => {
                            let price = obj_field(trade, "a").ok_or_else(|| format!("{context}: missing price"))?;
                            let map = obj_field(trade, "b").ok_or_else(|| format!("{context}: missing map name"))?;
                            let icon = obj_field(trade, "c").ok_or_else(|| format!("{context}: missing map icon"))?;
                            let map_name = match map { Value::Str(text) => text, other => return Err(format!("{context}: map name not string: {other:?}")) };
                            let icon_name = match obj_field(&icon, "name") {
                                Some(Value::Str(name)) => name,
                                other => return Err(format!("{context}: map icon name missing: {other:?}")),
                            };
                            json!({
                                "kind": "treasure_map_for_emeralds",
                                "price": price_json(&price, &context)?,
                                "map": map_name,
                                "icon": icon_name,
                            })
                        }
                        other => return Err(format!("{context}: unknown trade class {other}")),
                    };
                    let kind = row["kind"].as_str().unwrap().to_string();
                    *kind_counts.entry(kind).or_default() += 1;
                    profession_trades += 1;
                    total_trades += 1;
                    trades.push(row);
                }
                total_levels += 1;
                levels.push(Json::Array(trades));
            }
            total_careers += 1;
            careers.push(json!({
                "id": career_index,
                "name": career_names[career_index],
                "levelCount": levels.len(),
                "levels": levels,
            }));
        }
        professions.push(json!({
            "id": profession_index,
            "name": profession_name,
            "careerCount": careers.len(),
            "tradeCount": profession_trades,
            "careers": careers,
        }));
    }
    kind_counts.remove("careers");
    Ok(json!({
        "professions": professions.len(),
        "careers": total_careers,
        "levels": total_levels,
        "trades": total_trades,
        "kinds": Json::Object(kind_counts.into_iter().map(|(key, value)| (key, json!(value))).collect()),
        "data": professions,
    }))
}

#[cfg(test)]
mod villager_trade_tests {
    use super::*;
    #[test]
    fn villager_trades_export_with_oracle_match() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_villager_trades(Path::new(&jar_path)).expect("villager trades");
        assert_eq!(data["professions"], 6);
        assert_eq!(data["careers"], 13);
        assert_eq!(data["levels"], 39);
        assert_eq!(data["trades"], 91);
        assert_eq!(data["kinds"], json!({
            "emerald_for_items": 29,
            "enchanted_book_for_emeralds": 3,
            "enchanted_item_for_emeralds": 9,
            "item_and_emerald_to_item": 2,
            "item_for_emeralds": 46,
            "treasure_map_for_emeralds": 2,
        }));
        let professions = data["data"].as_array().expect("professions");
        let farmer = &professions[0];
        assert_eq!(farmer["name"], "farmer");
        assert_eq!(farmer["careerCount"], 4);
        assert_eq!(farmer["tradeCount"], 36);
        assert_eq!(farmer["careers"][0]["name"], "farmer");
        assert_eq!(farmer["careers"][0]["levels"][0][0]["kind"], "emerald_for_items");
        assert_eq!(farmer["careers"][0]["levels"][0][0]["item"], "wheat");
        assert_eq!(farmer["careers"][0]["levels"][0][0]["price"], json!({"min": 18, "max": 22}));
        assert_eq!(farmer["careers"][0]["levels"][0][3]["kind"], "item_for_emeralds");
        assert_eq!(farmer["careers"][0]["levels"][0][3]["stack"], json!({"item": "bread", "count": 1, "meta": 0}));
        assert_eq!(farmer["careers"][0]["levels"][0][3]["price"], json!({"min": -4, "max": -2}));
        let fisherman = &farmer["careers"][1];
        assert_eq!(fisherman["name"], "fisherman");
        assert_eq!(fisherman["levels"][0][2]["kind"], "item_and_emerald_to_item");
        assert_eq!(fisherman["levels"][0][2]["buy"], json!({"item": "fish", "count": 1, "meta": 0}));
        assert_eq!(fisherman["levels"][0][2]["sell"], json!({"item": "cooked_fish", "count": 1, "meta": 0}));
        assert_eq!(fisherman["levels"][0][2]["buyPrice"], json!({"min": 6, "max": 6}));
        assert_eq!(fisherman["levels"][0][2]["sellPrice"], json!({"min": 6, "max": 6}));
        let shepherd = &farmer["careers"][2];
        assert_eq!(shepherd["levels"][1].as_array().map(Vec::len), Some(16));
        assert_eq!(shepherd["levels"][1][0]["stack"]["meta"], 0);
        assert_eq!(shepherd["levels"][1][15]["stack"]["meta"], 15);
        let librarian = &professions[1];
        assert_eq!(librarian["name"], "librarian");
        assert_eq!(librarian["careerCount"], 2);
        assert_eq!(librarian["careers"][1]["name"], "cartographer");
        assert_eq!(librarian["careers"][1]["levels"][3][0]["kind"], "treasure_map_for_emeralds");
        assert_eq!(librarian["careers"][1]["levels"][3][0]["map"], "Monument");
        assert_eq!(librarian["careers"][1]["levels"][3][0]["icon"], "MONUMENT");
        assert_eq!(librarian["careers"][1]["levels"][3][1]["map"], "Mansion");
        assert_eq!(librarian["careers"][1]["levels"][3][1]["icon"], "MANSION");
        assert_eq!(professions[5]["name"], "nitwit");
        assert_eq!(professions[5]["tradeCount"], 0);

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_VILLAGER_TRADES") else { return; };
        let oracle_text = std::fs::read_to_string(&oracle_path).expect("read villager trade oracle");
        let mut got = Vec::new();
        for (p_index, profession) in professions.iter().enumerate() {
            for (c_index, career) in profession["careers"].as_array().unwrap().iter().enumerate() {
                for (level_index, level) in career["levels"].as_array().unwrap().iter().enumerate() {
                    for (trade_index, trade) in level.as_array().unwrap().iter().enumerate() {
                        let prefix = format!("OK|{p_index}|{c_index}|{level_index}|{trade_index}|");
                        let kind = trade["kind"].as_str().unwrap();
                        let line = match kind {
                            "emerald_for_items" => format!("{prefix}emerald_for_items|{}|{}|{}", trade["item"].as_str().unwrap(), trade["price"]["min"], trade["price"]["max"]),
                            "enchanted_book_for_emeralds" => format!("{prefix}enchanted_book_for_emeralds"),
                            "enchanted_item_for_emeralds" | "item_for_emeralds" => {
                                let stack = &trade["stack"];
                                format!("{prefix}{kind}|{}|{}|{}|{}|{}", stack["item"].as_str().unwrap(), stack["count"], stack["meta"], trade["price"]["min"], trade["price"]["max"])
                            }
                            "item_and_emerald_to_item" => {
                                let buy = &trade["buy"];
                                let sell = &trade["sell"];
                                format!("{prefix}item_and_emerald_to_item|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                                    buy["item"].as_str().unwrap(), buy["count"], buy["meta"], trade["buyPrice"]["min"], trade["buyPrice"]["max"],
                                    sell["item"].as_str().unwrap(), sell["count"], sell["meta"], trade["sellPrice"]["min"], trade["sellPrice"]["max"])
                            }
                            "treasure_map_for_emeralds" => format!("{prefix}treasure_map_for_emeralds|{}|{}|{}|{}", trade["price"]["min"], trade["price"]["max"], trade["map"].as_str().unwrap(), trade["icon"].as_str().unwrap()),
                            other => panic!("unexpected trade kind {other}"),
                        };
                        got.push(line);
                    }
                }
            }
        }
        let want: Vec<String> = oracle_text.lines().map(str::to_string).collect();
        for (index, (left, right)) in got.iter().zip(want.iter()).enumerate() {
            assert_eq!(left, right, "villager trade mismatch at row {index}");
        }
        assert_eq!(got.len(), 91);
        assert_eq!(want.len(), 91);
    }
}

/// Export the 1.12.2 Nether fortress piece-weight tables from
/// StructureNetherBridgePieces (`bbn.a` primary and `bbn.b` secondary).
pub fn export_nether_bridge_piece_weights(jar: &Path) -> Result<Json, String> {
    let mut classes = Classes::open(jar)?;
    let specs = parse_property_specs(&mut classes)?;
    let mut vm = Vm::new(classes, &specs);
    vm.resolve_properties(&specs)?;
    vm.run_register_blocks()?;
    vm.run_register_items()?;
    fn field_by_name(value: &Value, suffix: &str) -> Option<Value> {
        let Value::Object(object) = value else { return None; };
        let borrowed = object.borrow();
        borrowed.fields.iter()
            .find(|(key, _)| key.as_str() == suffix || key.ends_with(&format!(".{suffix}")))
            .map(|(_, value)| value.clone())
    }
    fn class_field(value: &Value, suffix: &str) -> Result<String, String> {
        match field_by_name(value, suffix) {
            Some(Value::Class(name)) | Some(Value::Str(name)) => Ok(name),
            Some(Value::Object(object)) => match object.borrow().fields.get("name") {
                Some(Value::Str(name)) => Ok(name.clone()),
                _ => Err(format!("piece class field {suffix} object missing name")),
            },
            other => Err(format!("piece class field {suffix} invalid: {other:?}")),
        }
    }
    fn piece_name(class: &str) -> &str {
        match class {
            "bbn$c" => "straight",
            "bbn$a" => "crossing3",
            "bbn$o" => "crossing",
            "bbn$p" => "stairs",
            "bbn$l" => "throne",
            "bbn$f" => "entrance",
            "bbn$i" => "corridor5",
            "bbn$g" => "crossing2",
            "bbn$j" => "corridor2",
            "bbn$h" => "corridor",
            "bbn$d" => "corridor3",
            "bbn$e" => "corridor4",
            "bbn$k" => "nether_stalk_room",
            other => other,
        }
    }
    fn group(vm: &mut Vm, field: &str, ordinal: &str) -> Result<Vec<Json>, String> {
        let array = vm.get_static("bbn", field, "[Lbbn$n;")
            .map_err(|error| format!("bbn.{field}: {error}"))?;
        let items = match array {
            Value::Array(items) => items.borrow().clone(),
            other => return Err(format!("bbn.{field}: expected array, got {other:?}")),
        };
        let mut rows = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let class = class_field(item, "a").map_err(|error| format!("{ordinal}[{index}]: {error}"))?;
            let weight = field_by_name(item, "b").and_then(|v| v.as_int()).unwrap_or(0);
            let placed = field_by_name(item, "c").and_then(|v| v.as_int()).unwrap_or(0);
            let max = field_by_name(item, "d").and_then(|v| v.as_int()).unwrap_or(0);
            let flag = field_by_name(item, "e").and_then(|v| v.as_bool()).unwrap_or(false);
            rows.push(json!({
                "class": class,
                "piece": piece_name(&class),
                "weight": weight,
                "placedCount": placed,
                "maxPlaceCount": max,
                "allowInRow": flag,
            }));
        }
        Ok(rows)
    }
    let primary = group(&mut vm, "a", "primary")?;
    let secondary = group(&mut vm, "b", "secondary")?;
    let total = primary.len() + secondary.len();
    Ok(json!({
        "primaryCount": primary.len(),
        "secondaryCount": secondary.len(),
        "pieceCount": total,
        "failureCount": 0,
        "primary": primary,
        "secondary": secondary,
    }))
}

#[cfg(test)]
mod nether_bridge_piece_weight_tests {
    use super::*;
    #[test]
    fn nether_bridge_piece_weights_match_oracle() {
        let Ok(jar_path) = std::env::var("MC_1122_JAR") else { return; };
        let data = export_nether_bridge_piece_weights(Path::new(&jar_path)).expect("nether bridge piece weights");
        assert_eq!(data["primaryCount"], 6);
        assert_eq!(data["secondaryCount"], 7);
        assert_eq!(data["pieceCount"], 13);
        assert_eq!(data["failureCount"], 0);
        let primary = data["primary"].as_array().unwrap();
        let secondary = data["secondary"].as_array().unwrap();
        assert!(primary.iter().any(|row| row["class"] == "bbn$c" && row["piece"] == "straight" && row["weight"] == 30 && row["placedCount"] == 0 && row["maxPlaceCount"] == 0 && row["allowInRow"] == true));
        assert!(primary.iter().any(|row| row["class"] == "bbn$a" && row["piece"] == "crossing3" && row["weight"] == 10 && row["maxPlaceCount"] == 4));
        assert!(primary.iter().any(|row| row["class"] == "bbn$l" && row["piece"] == "throne" && row["weight"] == 5 && row["maxPlaceCount"] == 2));
        assert!(secondary.iter().any(|row| row["class"] == "bbn$i" && row["piece"] == "corridor5" && row["weight"] == 25 && row["allowInRow"] == true));
        assert!(secondary.iter().any(|row| row["class"] == "bbn$g" && row["piece"] == "crossing2" && row["weight"] == 15 && row["maxPlaceCount"] == 5));
        assert!(secondary.iter().any(|row| row["class"] == "bbn$k" && row["piece"] == "nether_stalk_room" && row["weight"] == 5 && row["maxPlaceCount"] == 2));
        assert!(primary.iter().all(|row| row["piece"].as_str().unwrap() != row["class"].as_str().unwrap()));
        assert!(secondary.iter().all(|row| row["piece"].as_str().unwrap() != row["class"].as_str().unwrap()));

        let Ok(oracle_path) = std::env::var("MC_1122_ORACLE_NETHER_BRIDGE_PIECES") else { return; };
        let text = std::fs::read_to_string(&oracle_path).expect("read nether bridge oracle");
        let mut got = Vec::new();
        for (group_name, rows) in [("PRIMARY", primary), ("SECONDARY", secondary)] {
            for row in rows {
                got.push(format!(
                    "OK|{}|{}|{}|{}|{}|{}|{}",
                    group_name,
                    row["class"].as_str().unwrap(),
                    row["piece"].as_str().unwrap(),
                    row["weight"].as_i64().unwrap(),
                    row["placedCount"].as_i64().unwrap(),
                    row["maxPlaceCount"].as_i64().unwrap(),
                    row["allowInRow"].as_bool().unwrap(),
                ));
            }
        }
        let want: Vec<String> = text.lines().filter(|line| !line.is_empty()).map(str::to_string).collect();
        for (index, (left, right)) in got.iter().zip(want.iter()).enumerate() {
            assert_eq!(left, right, "nether bridge piece mismatch at row {index}");
        }
        assert_eq!(got.len(), 13);
        assert_eq!(want.len(), 13);
    }
}
