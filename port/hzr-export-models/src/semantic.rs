//! Evidence for local Fabric UI translations. No guest code is loaded. A
//! declaration joins a registration, a factory and a menu, never file order.
use crate::{
    classfile::{self as cf, ClassFile, Constant, Member},
    flow::{self, Op},
    screens::StaticScreen,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod displays;
mod messages;
pub use messages::{EditForm, FormPart, FormValue};
mod slots;

type Field = (String, String, String);
type Index = BTreeMap<String, ClassFile>;

const MENU: &[&str] = &[
    "net/minecraft/class_1703",
    "net/minecraft/class_1729",
    "net/minecraft/world/inventory/AbstractContainerMenu",
    "net/minecraft/world/inventory/RecipeBookMenu",
];
const SCREEN: &[&str] = &[
    "net/minecraft/class_465",
    "net/minecraft/client/gui/screens/inventory/AbstractContainerScreen",
];
const PLAYER: &[&str] = &[
    "Lnet/minecraft/class_1661;",
    "Lnet/minecraft/world/entity/player/Inventory;",
];
const MENU_TYPE: &[&str] = &[
    "Lnet/minecraft/class_3917;",
    "Lnet/minecraft/world/inventory/MenuType;",
];
const SLOT: &[&str] = &[
    "net/minecraft/class_1735",
    "net/minecraft/world/inventory/Slot",
];
const CODEC: &[&str] = &[
    "Lnet/minecraft/class_9139;",
    "Lnet/minecraft/network/codec/StreamCodec;",
];
const MAX_MENUS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meter {
    pub read: [u8; 2],
    pub scale: u16,
    pub method: String,
    /// x, y, texture u, v, height, extra width.
    pub sprite: Option<[u16; 6]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scalar {
    Uuid,
    Identifier,
    Text,
    VarInt,
    Int,
    Byte,
    Boolean,
    Long,
    Position,
    String(u16),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub format: Scalar,
    pub getter: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceList {
    pub fields: Vec<Column>,
    pub prefix_record: bool,
    pub suffix_item: bool,
    pub key: usize,
    pub channel: String,
    pub callback: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Menu {
    pub class: String,
    pub panel: StaticScreen,
    pub meters: Vec<Meter>,
    pub textures: Vec<String>,
    pub list: Option<ChoiceList>,
    #[serde(default)]
    pub form: Option<EditForm>,
    pub steps: usize,
    pub extended: bool,
}

#[derive(Default, Debug, Serialize, Deserialize)]
pub struct Analysis {
    pub menus: BTreeMap<String, Menu>,
    pub unresolved: BTreeMap<String, String>,
    pub channels: BTreeSet<String>,
    pub classes: usize,
    pub mixins: usize,
    #[serde(default)]
    pub uses_service_loader: bool,
    pub state_mixins: BTreeSet<String>,
    pub failed: usize,
}

fn method(c: &ClassFile, op: Op) -> Option<Field> {
    if !(0xb6..=0xb9).contains(&op.code) {
        return None;
    }
    cf::method_ref(&c.constants, op.arg as usize)
}
fn field(c: &ClassFile, op: Op) -> Option<Field> {
    if !(0xb2..=0xb5).contains(&op.code) {
        return None;
    }
    cf::field_ref(&c.constants, op.arg as usize)
}
fn text(c: &ClassFile, op: Op) -> Option<String> {
    if !matches!(op.code, 0x12 | 0x13)
        || !matches!(c.constants.get(op.arg as usize)?, Constant::String(_))
    {
        return None;
    }
    cf::string_constant(&c.constants, op.arg as usize).filter(|s| s.len() <= 256)
}
fn integer(c: &ClassFile, op: Op) -> Option<i32> {
    match op.code {
        0x02..=0x08 => Some(i32::from(op.code) - 3),
        0x10 | 0x11 => Some(op.arg),
        0x12 | 0x13 => match c.constants.get(op.arg as usize)? {
            Constant::Integer(i) => Some(*i),
            _ => None,
        },
        _ => None,
    }
}
fn ops(m: &Member) -> Option<Vec<Op>> {
    Some(flow::decode(m.code.as_ref()?, &[]).ok()?.ops)
}
fn indy(c: &ClassFile, op: Op) -> Option<Field> {
    if op.code != 0xba {
        return None;
    }
    let Constant::InvokeDynamic { bootstrap, .. } = c.constants.get(op.arg as usize)? else {
        return None;
    };
    let b = c.bootstraps.get(*bootstrap)?;
    let get = |i: usize| {
        let Constant::MethodHandle { reference } = c.constants.get(i)? else {
            return None;
        };
        cf::method_ref(&c.constants, *reference)
    };
    if get(b.method)?.0 != "java/lang/invoke/LambdaMetafactory" {
        return None;
    }
    get(*b.arguments.get(1)?)
}
fn member<'a>(index: &'a Index, key: &Field) -> Option<(&'a ClassFile, &'a Member)> {
    let c = index.get(&key.0)?;
    Some((
        c,
        c.methods
            .iter()
            .find(|m| m.name == key.1 && m.descriptor == key.2)?,
    ))
}
fn extends<'a>(classes: &'a Index, mut name: &'a str, bases: &[&str]) -> bool {
    for _ in 0..16 {
        if bases.contains(&name) {
            return true;
        }
        let Some(c) = classes.get(name) else {
            return false;
        };
        name = &c.super_name;
    }
    false
}
fn resource(ns: &str, path: &str) -> Option<String> {
    let (ns, path) = path.split_once(':').unwrap_or((ns, path));
    if ns.is_empty()
        || ns == "minecraft"
        || ns.len() > 128
        || path.is_empty()
        || path.len() > 256
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || !ns
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b))
        || !path
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_./-".contains(&b))
    {
        return None;
    }
    Some(format!("{ns}:{path}"))
}
fn unique<K: Ord, V: PartialEq>(map: &mut BTreeMap<K, Option<V>>, key: K, value: V) {
    map.entry(key)
        .and_modify(|old| {
            if old.as_ref() != Some(&value) {
                *old = None
            }
        })
        .or_insert(Some(value));
}

#[derive(Default)]
pub struct Scan {
    classes: Index,
    rejected: BTreeSet<String>,
    result: Analysis,
    bytes: usize,
}
impl Scan {
    pub fn scan(&mut self, data: &[u8]) {
        if data.len() > 256 * 1024
            || self.result.classes >= 4096
            || self.bytes.saturating_add(data.len()) > 16 * 1024 * 1024
        {
            self.result.failed += 1;
            return;
        }
        self.bytes += data.len();
        self.result.classes += 1;
        let Ok(c) = cf::parse_limited(data) else {
            self.result.failed += 1;
            return;
        };
        self.result.uses_service_loader |= c
            .constants
            .iter()
            .any(|v| matches!(v, Constant::Utf8(s) if s=="java/util/ServiceLoader"));
        if crate::block_states::is_mixin(&c) {
            self.result.mixins += 1;
            if crate::block_states::changes_states(&c) {
                self.result.state_mixins.insert(c.name.clone());
            }
        }
        if c.name.len() > 512 || c.super_name.len() > 512 || self.rejected.contains(&c.name) {
            self.result.failed += 1;
            return;
        }
        // Retain classes with references to the ABI, their nested classes
        // and custom helper types. Class files are already budgeted per JAR.
        let name = c.name.clone();
        if self.classes.insert(name.clone(), c).is_some() {
            self.classes.remove(&name);
            self.rejected.insert(name);
            self.result.failed += 1;
        }
    }

    pub fn finish(mut self, ns: &str) -> Analysis {
        let classes = &self.classes;
        let mut registrations = BTreeMap::new();
        let mut panels = BTreeMap::new();
        let mut factories = BTreeMap::new();
        let mut messages = messages::Messages::default();
        for c in classes.values() {
            let screen = extends(classes, &c.super_name, SCREEN);
            if screen {
                for m in &c.methods {
                    if m.name != "<init>" {
                        continue;
                    }
                    if let Some((target, _)) = m
                        .descriptor
                        .strip_prefix("(L")
                        .and_then(|s| s.split_once(';'))
                    {
                        if extends(classes, target, MENU) {
                            panels
                                .entry(target.to_owned())
                                .or_insert_with(BTreeSet::new)
                                .insert(c.name.clone());
                        }
                    }
                }
            }
            for m in &c.methods {
                let Some(body) = ops(m) else { continue };
                messages.observe(c, m, &body, screen);
                for (i, op) in body.iter().enumerate() {
                    if op.code == 0xb3 && i > 0 {
                        if let Some((key, value)) = registration(c, &body[..=i], ns) {
                            unique(&mut registrations, key, value);
                        }
                    }
                }
                if let Some((key, class, codec)) = messages::factory(c, m, &body, classes) {
                    let factory = (c.name.clone(), m.name.clone(), m.descriptor.clone());
                    unique(&mut factories, key, (class, codec, factory));
                }
            }
        }
        self.result.channels = messages.channels();
        let mut seen = BTreeSet::new();
        let mut insert = |id: String, plan: Menu| {
            if !seen.insert(id.clone()) && self.result.menus.get(&id) != Some(&plan) {
                self.result.menus.remove(&id);
                self.result.unresolved.insert(id, "菜单注册存在冲突".into());
            } else if seen.len() <= MAX_MENUS {
                self.result.menus.insert(id, plan);
            } else {
                self.result.failed += 1;
            }
        };
        let mut errors = BTreeMap::new();
        for c in classes
            .values()
            .filter(|c| extends(classes, &c.super_name, MENU))
            .take(MAX_MENUS)
        {
            if let Some(layout) = slots::extract(classes, c) {
                if let Some(Some(reg)) = registrations.get(&layout.field) {
                    let ids = panels.get(&c.name);
                    let panel = ids
                        .filter(|s| s.len() == 1)
                        .and_then(|s| classes.get(s.first()?));
                    let (mut screen, textures, meters) = displays::extract(c, panel, ns);
                    screen.slots = layout.slots;
                    screen.inventory = layout.inventory;
                    if screen.valid_geometry() {
                        insert(
                            reg.id.clone(),
                            Menu {
                                class: c.name.clone(),
                                panel: screen,
                                meters,
                                textures,
                                list: None,
                                form: None,
                                steps: layout.steps,
                                extended: reg.extended,
                            },
                        );
                        continue;
                    }
                }
            }
            let mut identified = false;
            for (key, entry) in &factories {
                let Some((class, codec, factory)) = entry else {
                    continue;
                };
                if class != &c.name {
                    continue;
                }
                let Some(Some(reg)) = registrations.get(key) else {
                    continue;
                };
                identified = true;
                let form = panels
                    .get(class)
                    .filter(|p| p.len() == 1 && reg.factory.as_ref() == Some(&factory.0))
                    .and_then(|p| classes.get(p.first()?))
                    .ok_or("无法唯一关联菜单工厂和客户端界面")
                    .and_then(|panel| messages.form(classes, c, panel, factory, codec, &reg.id));
                let reason = match form {
                    Err(reason) => reason,
                    Ok(form) => {
                        insert(
                            reg.id.clone(),
                            Menu {
                                class: class.clone(),
                                panel: StaticScreen::selection(),
                                meters: vec![],
                                textures: vec![],
                                list: None,
                                form: Some(form),
                                steps: 0,
                                extended: true,
                            },
                        );
                        continue;
                    }
                };
                let Some(list) = messages.choices(classes, c, codec, &reg.id) else {
                    errors.insert(
                        reg.id.clone(),
                        format!("列表转换条件不足。编辑表单{reason}。"),
                    );
                    continue;
                };
                insert(
                    reg.id.clone(),
                    Menu {
                        class: class.clone(),
                        panel: StaticScreen::selection(),
                        meters: vec![],
                        textures: vec![],
                        list: Some(list),
                        form: None,
                        steps: 0,
                        extended: true,
                    },
                );
            }
            if !identified {
                errors.insert(
                    c.name.clone(),
                    "槽位依赖运行时条件，或菜单注册、构造参数未闭合".into(),
                );
            }
        }
        self.result.unresolved.extend(errors);
        self.result
    }
}

#[derive(PartialEq)]
struct Registration {
    factory: Option<String>,
    id: String,
    extended: bool,
}
fn registration(c: &ClassFile, body: &[Op], ns: &str) -> Option<(Field, Registration)> {
    let (&dest, before) = body.split_last()?;
    let key = field(c, dest)?;
    if key.0 != c.name {
        return None;
    }
    let (&call, args) = before.split_last()?;
    let (_, _, desc) = method(c, call)?;
    let (path, extended) = match args {
        [.., name, indy_op]
            if indy_op.code == 0xba
                && desc.starts_with("(Ljava/lang/String;Ljava/util/function/Supplier;)") =>
        {
            let target = indy(c, *indy_op)?;
            if target.0 != c.name || !MENU_TYPE.iter().any(|ty| target.2.ends_with(ty)) {
                return None;
            }
            let factory = c
                .methods
                .iter()
                .find(|m| m.name == target.1 && m.descriptor == target.2)?;
            let body = ops(factory)?;
            let extended = body.iter().any(|op| {
                op.code == 0xbb
                    && cf::class_name(&c.constants, op.arg as usize)
                        == "net/fabricmc/fabric/api/screenhandler/v1/ExtendedScreenHandlerType"
            });
            (text(c, *name)?, extended)
        }
        [.., name, create, new, dup, init]
            if new.code == 0xbb
                && dup.code == 0x59
                && method(c, *init)?.1 == "<init>"
                && method(c, *create)?.2.starts_with("(Ljava/lang/String;)")
                && desc.starts_with("(Lnet/minecraft/class_2960;L") =>
        {
            let path = text(c, *name)?;
            let (owner, function, sig) = method(c, *create)?;
            if owner != c.name {
                return None;
            }
            let f = c
                .methods
                .iter()
                .find(|m| m.name == function && m.descriptor == sig)?;
            let id = ops(f)?;
            let [namespace, load, call, ret] = id.as_slice() else {
                return None;
            };
            if load.code != 0x19
                || load.arg != 0
                || ret.code != 0xb0
                || method(c, *call)?.0 != "net/minecraft/class_2960"
            {
                return None;
            }
            (format!("{}:{path}", text(c, *namespace)?), true)
        }
        _ => return None,
    };
    let id = resource(ns, &path)?;
    if id.split_once(':')?.0 != ns {
        return None;
    }
    let factory = match args {
        [.., new, dup, init] if new.code == 0xbb && dup.code == 0x59 => {
            let name = cf::class_name(&c.constants, new.arg as usize);
            if method(c, *init)?.0 != name {
                return None;
            }
            Some(name)
        }
        _ => None,
    };
    Some((
        key,
        Registration {
            id,
            extended,
            factory,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn rejects_cross_namespace_paths_and_conflicts() {
        for s in [
            "",
            "/path",
            "../a",
            "a//b",
            "a/./b",
            "minecraft:foo",
            "A",
            "example:b:c",
        ] {
            assert!(resource("demo", s).is_none());
        }
        let mut m = BTreeMap::new();
        for value in [1, 2, 1] {
            unique(&mut m, "a", value);
        }
        assert_eq!(m["a"], None);
    }
    #[test]
    #[ignore = "requires user-supplied local JARs"]
    fn local_semantic_jar() {
        for path in std::env::split_paths(&std::env::var_os("NCLR_SEMANTIC_JARS").unwrap()) {
            let f = std::fs::File::open(&path).unwrap();
            let mut jar = zip::ZipArchive::new(f).unwrap();
            let metadata: serde_json::Value =
                serde_json::from_reader(jar.by_name("fabric.mod.json").unwrap()).unwrap();
            let ns = metadata["id"].as_str().unwrap();
            let mut scan = Scan::default();
            for i in (0..jar.len()).rev() {
                let entry = jar.by_index(i).unwrap();
                if entry.name().unwrap().ends_with(".class") {
                    let mut bytes = Vec::new();
                    entry.take(256 * 1024 + 1).read_to_end(&mut bytes).unwrap();
                    scan.scan(&bytes);
                }
            }
            let found = scan.finish(ns);
            println!("{ns} {}", serde_json::to_string(&found).unwrap());
            if std::env::var_os("NCLR_EXPECT_MENU").is_some() {
                assert!(!found.menus.is_empty());
            }
        }
    }
}
