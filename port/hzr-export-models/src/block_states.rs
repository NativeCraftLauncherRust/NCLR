//! Extract and resolve 1.21.1 state declarations from locally
//! indexed intermediary classes. No bytecode is executed. Model selectors
//! can omit a property entirely, and their order has no wire significance.
use crate::classfile::{self, ClassFile, Constant};
use crate::components::instructions;
use std::collections::{BTreeMap, BTreeSet};

#[path = "block_states/behavior.rs"]
pub mod behavior;
#[path = "block_states/bind.rs"]
mod bind;
#[path = "block_states/hooks.rs"]
pub mod hooks;
type Op = (u8, usize);
type Field = (String, String, String);
type Domain = (String, Vec<String>);

pub struct LayoutEvidence {
    pub registration_class: String,
    pub hierarchy: Vec<String>,
    pub fields: Vec<PropertyEvidence>,
}

pub struct PropertyEvidence {
    pub owner: String,
    pub field: String,
    pub descriptor: String,
    pub declaration: Option<String>,
    pub property: Option<String>,
    pub values: Vec<String>,
}

#[derive(PartialEq)]
enum Declaration {
    Alias(Field),
    Values(Domain),
    Enum(String, String),
}

#[derive(Default)]
pub struct Scan {
    /// Classes that can add an axis or replace its property after registration.
    pub state_hooks: BTreeSet<String>,
    hooks: hooks::Index,
    behavior: behavior::Index,
    vanilla: BTreeMap<String, Domain>,
    domains: BTreeMap<String, BTreeSet<Vec<String>>>,
    observed: BTreeMap<Field, Option<Domain>>,
    registrations: BTreeMap<(String, String), Option<String>>,
    definitions: BTreeMap<String, Option<Vec<Field>>>,
    parents: BTreeMap<String, Option<String>>,
    inherits: BTreeSet<String>,
    overrides: BTreeSet<(String, String)>,
    binders: BTreeMap<String, bind::Index>,
    properties: BTreeMap<Field, Option<Declaration>>,
    enums: BTreeMap<String, Option<Vec<String>>>,
}

// A conflicting definition must stay unresolved, regardless of import order.
fn insert<K: Ord, V: PartialEq>(map: &mut BTreeMap<K, Option<V>>, key: K, value: Option<V>) {
    map.entry(key)
        .and_modify(|v| {
            if *v != value {
                *v = None;
            }
        })
        .or_insert(value);
}

fn literal(c: &ClassFile, (op, index): Op) -> Option<String> {
    let Constant::String(_) = c.constants.get(index)? else {
        return None;
    };
    let s = classfile::string_constant(&c.constants, index)?;
    (matches!(op, 0x12 | 0x13) && s.len() <= 256).then_some(s)
}

fn integer(c: &ClassFile, (op, i): Op) -> Option<i32> {
    match op {
        0x03..=0x08 => Some(i32::from(op - 3)),
        0x10 => Some(i as i8 as i32),
        0x11 => Some(i as i16 as i32),
        0x12 | 0x13 => match c.constants.get(i)? {
            Constant::Integer(n) => Some(*n),
            _ => None,
        },
        _ => None,
    }
}

fn method(c: &ClassFile, name: &str) -> Option<Vec<Op>> {
    let ops = instructions(&c.method(name)?.code.as_ref()?.bytes)?;
    (!ops
        .iter()
        .any(|(op, _)| matches!(op, 0x99..=0xab | 0xbf | 0xc6..=0xc9)))
    .then_some(ops)
}

fn declaration(c: &ClassFile, before: &[Op]) -> Option<Declaration> {
    let &(op, index) = before.last()?;
    if op == 0xb2 {
        return Some(Declaration::Alias(classfile::field_ref(
            &c.constants,
            index,
        )?));
    }
    if op != 0xb8 {
        return None;
    }
    let (class, name, desc) = classfile::method_ref(&c.constants, index)?;
    match (class.as_str(), name.as_str(), desc.as_str()) {
        (
            "net/minecraft/class_2754",
            "method_11850",
            "(Ljava/lang/String;Ljava/lang/Class;)Lnet/minecraft/class_2754;",
        ) => {
            let [.., key, (0x12 | 0x13, ty), _] = before else {
                return None;
            };
            let Constant::Class(_) = c.constants.get(*ty)? else {
                return None;
            };
            Some(Declaration::Enum(
                literal(c, *key)?,
                classfile::class_name(&c.constants, *ty),
            ))
        }
        (
            "net/minecraft/class_2746",
            "method_11825",
            "(Ljava/lang/String;)Lnet/minecraft/class_2746;",
        ) => {
            let [.., key, _] = before else { return None };
            Some(Declaration::Values((
                literal(c, *key)?,
                vec!["true".into(), "false".into()],
            )))
        }
        (
            "net/minecraft/class_2758",
            "method_11867",
            "(Ljava/lang/String;II)Lnet/minecraft/class_2758;",
        ) => {
            let [.., key, lo, hi, _] = before else {
                return None;
            };
            let (lo, hi) = (integer(c, *lo)?, integer(c, *hi)?);
            if lo < 0 || !(1..256).contains(&(hi.checked_sub(lo)?)) {
                return None;
            }
            Some(Declaration::Values((
                literal(c, *key)?,
                (lo..=hi).map(|n| n.to_string()).collect(),
            )))
        }
        _ => None,
    }
}

// Enum order comes from the verified name + ordinal constructor pairs.
// Additional constructor data (colours, directions, sound references, etc.)
// is immaterial when the serializer is proven to read one literal field.
fn enum_values(c: &ClassFile, mut init: &[Op]) -> Option<Vec<String>> {
    let fields: Vec<_> = c.fields.iter().filter(|f| f.access & 0x4000 != 0).collect();
    if !(2..=256).contains(&fields.len()) {
        return None;
    }
    let getter = method(c, "method_15434")?;
    let wanted = match getter.as_slice() {
        [(0x2a, _), (0xb6, name), (0xb2, locale), (0xb6, lower), (0xb0, _)] => {
            let name = classfile::method_ref(&c.constants, *name)?;
            let locale = classfile::field_ref(&c.constants, *locale)?;
            let lower = classfile::method_ref(&c.constants, *lower)?;
            if (name.0 != c.name && name.0 != "java/lang/Enum")
                || name.1 != "name"
                || name.2 != "()Ljava/lang/String;"
                || locale.0 != "java/util/Locale"
                || locale.1 != "ROOT"
                || locale.2 != "Ljava/util/Locale;"
                || lower.0 != "java/lang/String"
                || lower.1 != "toLowerCase"
                || lower.2 != "(Ljava/util/Locale;)Ljava/lang/String;"
            {
                return None;
            }
            None
        }
        [(0x2a, _), (0xb4, field), (0xb0, _)] => Some(classfile::field_ref(&c.constants, *field)?),
        _ => return None,
    };
    let mut ctors = c.methods.iter().filter(|m| m.name == "<init>");
    let ctor = ctors.next()?;
    if ctors.next().is_some() || !ctor.descriptor.starts_with("(Ljava/lang/String;I") {
        return None;
    }
    let types = classfile::descriptor_types(&ctor.descriptor);
    let args = types.len().checked_sub(1)?;
    let ops = method(c, "<init>")?;
    let [(0x2a, _), (0x2b, _), (0x1c, _), (0xb7, base), body @ .., (0xb1, _)] = ops.as_slice()
    else {
        return None;
    };
    let base = classfile::method_ref(&c.constants, *base)?;
    if base.0 != "java/lang/Enum" || base.1 != "<init>" || base.2 != "(Ljava/lang/String;I)V" {
        return None;
    }
    let arg = if let Some(ref field) = wanted {
        if field.0 != c.name || field.2 != "Ljava/lang/String;" {
            return None;
        }
        let mut stores = Vec::new();
        for (i, &(op, n)) in body.iter().enumerate() {
            if op == 0xb5 && classfile::field_ref(&c.constants, n)? == *field {
                let [(0x2a, _), load] = body.get(i.checked_sub(2)?..i)? else {
                    return None;
                };
                let slot = match *load {
                    (0x2b..=0x2d, _) => usize::from(load.0 - 0x2a),
                    (0x19, n) => n,
                    _ => return None,
                };
                if body[..i - 2]
                    .iter()
                    .any(|(op, _)| matches!(*op, 0x36..=0x4e | 0x84 | 0xc4))
                {
                    return None;
                }
                let mut at = 1;
                for (idx, ty) in types.iter().take(args).enumerate() {
                    if at == slot && ty == "Ljava/lang/String;" {
                        stores.push(idx);
                    }
                    at += if matches!(ty.as_str(), "D" | "J") {
                        2
                    } else {
                        1
                    };
                }
            }
        }
        let [idx] = stores.as_slice() else {
            return None;
        };
        *idx
    } else {
        0
    };
    let mut values = Vec::new();
    for (i, f) in fields.iter().enumerate() {
        let [(0xbb, ty), (0x59, _), nm, ord, rest @ ..] = init else {
            return None;
        };
        if classfile::class_name(&c.constants, *ty) != c.name
            || literal(c, *nm)? != f.name
            || integer(c, *ord)? != i as i32
            || !f.name.is_ascii()
        {
            return None;
        }
        let mut stack = vec![Some(f.name.clone()), None];
        init = rest;
        loop {
            let [op, tail @ ..] = init else { return None };
            init = tail;
            match *op {
                (0x01..=0x11 | 0x14 | 0xb2, _) => stack.push(None),
                (0x12 | 0x13, _) => stack.push(literal(c, *op)),
                (0xb8, call) => {
                    let (_, _, desc) = classfile::method_ref(&c.constants, call)?;
                    let mut signature = classfile::descriptor_types(&desc);
                    let ret = signature.pop()?;
                    let keep = stack.len().checked_sub(signature.len())?;
                    if keep < 2 || ret == "V" {
                        return None;
                    }
                    stack.truncate(keep);
                    stack.push(None);
                }
                (0xb7, call) => {
                    let (owner, name, desc) = classfile::method_ref(&c.constants, call)?;
                    if owner != c.name
                        || name != "<init>"
                        || desc != ctor.descriptor
                        || stack.len() != args
                    {
                        return None;
                    }
                    break;
                }
                _ => return None,
            }
            if stack.len() > 128 {
                return None;
            }
        }
        let [(0xb3, dest), tail @ ..] = init else {
            return None;
        };
        let (owner, name, desc) = classfile::field_ref(&c.constants, *dest)?;
        if owner != c.name || name != f.name || desc != f.descriptor {
            return None;
        }
        init = tail;
        let value = stack.get(arg)?.as_ref()?;
        values.push(if wanted.is_some() {
            value.clone()
        } else {
            value.to_ascii_lowercase()
        });
    }
    (values.iter().collect::<BTreeSet<_>>().len() == fields.len()).then_some(values)
}

// The only class-specific data is the unmodified game's ABI. Abstract
// classes without their own builder inherit the nearest concrete definition.
#[derive(Default)]
struct Vanilla {
    fields: BTreeMap<String, Domain>,
    factories: BTreeMap<Field, String>,
    classes: BTreeMap<String, (String, bool, Option<Vec<Domain>>)>,
    enums: BTreeMap<String, Vec<String>>,
    guarded: BTreeMap<String, (String, String)>,
}
fn vanilla() -> &'static Vanilla {
    static ABI: std::sync::OnceLock<Vanilla> = std::sync::OnceLock::new();
    ABI.get_or_init(|| {
        let mut abi = Vanilla::default();
        fn domain(raw: &str) -> Domain {
            let (k, v) = raw.split_once('=').unwrap();
            (k.into(), v.split(',').map(str::to_owned).collect())
        }
        for line in include_str!("vanilla-classes-1.21.1.txt").lines() {
            let words = line.split_ascii_whitespace().collect::<Vec<_>>();
            match words.as_slice() {
                ["class", name, parent, defines, values @ ..] => {
                    let domains =
                        (values != ["?"]).then(|| values.iter().map(|v| domain(v)).collect());
                    abi.classes
                        .insert((*name).into(), ((*parent).into(), *defines == "+", domains));
                }
                ["guard", class, method, desc] => {
                    abi.guarded
                        .insert((*class).into(), ((*method).into(), (*desc).into()));
                }
                ["field", name, value] => {
                    abi.fields.insert((*name).into(), domain(value));
                }
                ["factory", owner, name, desc, class] => {
                    abi.factories.insert(
                        ((*owner).into(), (*name).into(), (*desc).into()),
                        (*class).into(),
                    );
                }
                ["enum", name, _, value] => abi
                    .enums
                    .entry((*name).into())
                    .or_default()
                    .push((*value).into()),
                _ => unreachable!("invalid vanilla class report"),
            }
        }
        abi
    })
}

fn definition(c: &ClassFile) -> Option<(bool, Vec<Field>)> {
    let ops = method(c, "method_9515")?;
    let mut ops = ops.as_slice();
    let mut fields = vec![];
    let mut inherits = false;
    while !matches!(ops, [(0xb1, _)]) {
        if let [(0x2a, _), (0x2b, _), (0xb7, parent), tail @ ..] = ops {
            let (class, name, desc) = classfile::method_ref(&c.constants, *parent)?;
            if inherits
                || class != c.super_name
                || name != "method_9515"
                || desc != "(Lnet/minecraft/class_2689$class_2690;)V"
            {
                return None;
            }
            inherits = true;
            ops = tail;
            continue;
        }
        // Follow forwarded builders in the hook graph, preserving this
        // class's own property declarations independently.
        if let [(0x2b,_),(0xb8,call),tail @ ..] = ops {
            if classfile::method_ref(&c.constants,*call).is_some_and(|(_,_,desc)|desc=="(Lnet/minecraft/class_2689$class_2690;)V") {
                ops=tail;
                continue;
            }
        }
        let [(0x2b, _), tail @ ..] = ops else {
            return None;
        };
        ops = tail;
        loop {
            let [length, (0xbd, ty), rest @ ..] = ops else {
                return None;
            };
            let n = usize::try_from(integer(c, *length)?).ok()?;
            if n == 0
                || n + fields.len() > 12
                || classfile::class_name(&c.constants, *ty) != "net/minecraft/class_2769"
            {
                return None;
            }
            let (items, rest) = rest.split_at_checked(4 * n)?;
            for (i, row) in items.chunks_exact(4).enumerate() {
                let [(0x59, _), ord, (0xb2, field), (0x53, _)] = row else {
                    return None;
                };
                if integer(c, *ord)? != i as i32 {
                    return None;
                }
                fields.push(classfile::field_ref(&c.constants, *field)?);
            }
            let [(0xb6, call), rest @ ..] = rest else {
                return None;
            };
            let (owner, name, desc) = classfile::method_ref(&c.constants, *call)?;
            if owner != "net/minecraft/class_2689$class_2690"
                || name != "method_11667"
                || desc != "([Lnet/minecraft/class_2769;)Lnet/minecraft/class_2689$class_2690;"
            {
                return None;
            }
            if let [(0x57, _), tail @ ..] = rest {
                ops = tail;
                break;
            }
            ops = rest;
        }
    }
    Some((inherits, fields))
}

pub(crate) fn is_mixin(c: &ClassFile) -> bool {
    c.constants.iter().any(|v| matches!(v, Constant::Utf8(s)
        if s == "Lorg/spongepowered/asm/mixin/Mixin;"))
}

// A model selector cannot represent extra states injected into vanilla blocks.
// Require bytecode evidence of a property write or builder mutation. A method
// receiving a builder for observation alone is not a mutation.
pub(crate) fn changes_states(c: &ClassFile) -> bool {
    c.methods.iter().filter_map(|m| m.code.as_ref())
        .filter_map(|code| crate::flow::decode(code, &[]).ok())
        .flat_map(|body| body.ops)
        .any(|op| match op.code {
            0xb3 => classfile::field_ref(&c.constants, op.arg as usize)
                .is_some_and(|(_, _, ty)| matches!(ty.as_str(),
                    "Lnet/minecraft/class_2754;" | "Lnet/minecraft/class_2758;"
                    | "Lnet/minecraft/class_2746;" | "Lnet/minecraft/class_2753;"
                    | "Lnet/minecraft/class_2769;")
                    || ty.starts_with("Lnet/minecraft/world/level/block/state/properties/")),
            0xb6..=0xb9 => classfile::method_ref(&c.constants, op.arg as usize)
                .is_some_and(|(owner, _, desc)| matches!(owner.as_str(),
                    "net/minecraft/class_2689$class_2690"
                    | "net/minecraft/world/level/block/state/StateDefinition$Builder")
                    && desc.starts_with("([L")),
            _ => false,
        })
}

pub fn state_hook(bytes: &[u8]) -> bool {
    bytes.len() <= 256 * 1024
        && classfile::parse_limited(bytes).is_ok_and(|c| is_mixin(&c) && changes_states(&c))
}

impl Scan {
    pub fn new(vanilla: BTreeMap<String, Domain>) -> Self {
        Self {
            vanilla,
            ..Self::default()
        }
    }

    pub fn merge(&mut self, other: Self) {
        self.state_hooks.extend(other.state_hooks);
        self.hooks.merge(other.hooks);
        self.behavior.merge(other.behavior);
        self.inherits.extend(other.inherits);
        self.overrides.extend(other.overrides);
        for (owner, index) in other.binders {
            self.binders.entry(owner).or_default().merge(index);
        }
        for (k, v) in other.parents {
            insert(&mut self.parents, k, v);
        }
        for (k, v) in other.registrations {
            insert(&mut self.registrations, k, v)
        }
        for (k, v) in other.definitions {
            insert(&mut self.definitions, k, v)
        }
        for (k, v) in other.properties {
            insert(&mut self.properties, k, v)
        }
        for (k, v) in other.enums {
            insert(&mut self.enums, k, v)
        }
    }

    pub fn scan(&mut self, owner: &str, binary: &str, bytes: &[u8]) -> Result<(), String> {
        self.scan_class(Some(owner), binary, bytes)
    }

    pub fn scan_dependency(&mut self, binary: &str, bytes: &[u8]) -> Result<(), String> {
        self.scan_class(None, binary, bytes)
    }

    /// Class names needed to complete registration, property and inheritance
    /// graphs. Newly loaded parents can themselves introduce more references.
    pub fn dependencies(&self) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        let mut add = |name: &str| {
            if !self.parents.contains_key(name)
                && !name.starts_with("java/")
                && !name.starts_with("net/minecraft/class_")
                && !name.is_empty()
            {
                names.insert(name.to_owned());
            }
        };
        self.hooks.dependencies(&mut add);
        for binder in self.binders.values() {
            binder.candidates().for_each(&mut add);
        }
        for parent in self.parents.values().flatten() {
            add(parent);
        }
        for (owner, _, _) in self.definitions.values().flatten().flatten() {
            add(owner);
        }
        for property in self.properties.values().flatten() {
            match property {
                Declaration::Alias((owner, _, _)) => add(owner),
                Declaration::Enum(_, name) => add(name),
                Declaration::Values(_) => {}
            }
        }
        names
    }

    fn scan_class(
        &mut self,
        owner: Option<&str>,
        binary: &str,
        bytes: &[u8],
    ) -> Result<(), String> {
        if bytes.len() > 256 * 1024 || binary.len() > 512 {
            return Err("oversized class".into());
        }
        let c = classfile::parse_limited(bytes).map_err(|e| e.to_string())?;
        if c.name != binary {
            return Err("class index name mismatch".into());
        }
        let metadata = if is_mixin(&c) {
            classfile::parse_annotated(bytes).ok().map(|(_,a)|a)
        } else { None };
        if self.hooks.scan(&c, owner, metadata.as_ref()) || (is_mixin(&c) && changes_states(&c)) {
            self.state_hooks.insert(c.name.clone());
        }
        insert(
            &mut self.parents,
            c.name.clone(),
            Some(c.super_name.clone()),
        );
        for (base, (name, desc)) in &vanilla().guarded {
            if c.methods
                .iter()
                .any(|m| &m.name == name && &m.descriptor == desc)
            {
                self.overrides.insert((c.name.clone(), base.clone()));
            }
        }
        if c.method("method_9515").is_some() {
            let result = definition(&c);
            if result.as_ref().is_some_and(|(inherit, _)| *inherit) {
                self.inherits.insert(c.name.clone());
            }
            insert(
                &mut self.definitions,
                c.name.clone(),
                result.map(|(_, f)| f),
            );
        } else {
            self.inherits.insert(c.name.clone());
            insert(&mut self.definitions, c.name.clone(), Some(vec![]));
        }
        if let Some(owner) = owner {
            self.binders
                .entry(owner.into())
                .or_default()
                .scan(owner, &c);
        }
        self.behavior.index(&c);
        let Some(init) = method(&c, "<clinit>") else {
            return Ok(());
        };
        if c.super_name == "java/lang/Enum" {
            insert(&mut self.enums, c.name.clone(), enum_values(&c, &init));
        }
        for (i, &(op, dest)) in init.iter().enumerate() {
            if op != 0xb3 {
                continue;
            }
            if let Some(field) = classfile::field_ref(&c.constants, dest) {
                if field.0 == c.name
                    && matches!(
                        field.2.as_str(),
                        "Lnet/minecraft/class_2746;"
                            | "Lnet/minecraft/class_2753;"
                            | "Lnet/minecraft/class_2754;"
                            | "Lnet/minecraft/class_2758;"
                            | "Lnet/minecraft/class_2769;"
                    )
                {
                    insert(&mut self.properties, field, declaration(&c, &init[..i]));
                }
            }
        }
        Ok(())
    }

    pub fn resolve(&mut self) {
        // Keep registration budgets separate. Parent and enum definitions
        // remain shared, but an unrelated oversized factory cannot erase them.
        for index in std::mem::take(&mut self.binders).into_values() {
            index.resolve(self);
        }
    }

    fn parent<'a>(&'a self, class: &str) -> Option<&'a str> {
        if let Some((parent, _, _)) = vanilla().classes.get(class) {
            return Some(parent);
        }
        self.parents.get(class)?.as_deref()
    }

    fn block_class<'a>(&'a self, mut class: &'a str) -> bool {
        for _ in 0..32 {
            if vanilla().classes.contains_key(class) {
                return true;
            }
            let Some(parent) = self.parent(class) else {
                return false;
            };
            class = parent;
        }
        false
    }

    /// Collected from the installed game resources in protocol order.
    pub fn observe_domains(&mut self, domains: &BTreeMap<String, Vec<String>>) {
        for (key, values) in domains {
            self.domains
                .entry(key.clone())
                .or_default()
                .insert(values.clone());
        }
    }

    // Intermediary singleton IDs carry no property name. Combine the local
    // alias and JVM descriptor with selector evidence. Only accept an enum
    // order attested by the current version's state rows, never JSON iteration.
    fn resource_alias(
        &self,
        root: &Field,
        field: &Field,
        hints: &BTreeMap<String, Vec<String>>,
        used: &BTreeSet<String>,
    ) -> Option<Domain> {
        let alias = root.1.to_ascii_lowercase();
        let kind = field.2.as_str();
        let named = |key: &str| {
            alias == key
                || alias.strip_suffix(key).is_some_and(|s| s.ends_with('_'))
                || key.strip_suffix(&alias).is_some_and(|s| s.ends_with('_'))
        };
        let mut candidates = BTreeSet::new();
        for (key, values) in hints {
            if used.contains(key) || values.is_empty() {
                continue;
            }
            match kind {
                "Lnet/minecraft/class_2746;"
                    if values
                        .iter()
                        .all(|v| matches!(v.as_str(), "true" | "false")) =>
                {
                    candidates.insert((key.clone(), vec!["true".into(), "false".into()]));
                }
                "Lnet/minecraft/class_2758;" => {
                    if let Some(mut ints) = values
                        .iter()
                        .map(|s| s.parse::<u32>().ok())
                        .collect::<Option<Vec<_>>>()
                    {
                        ints.sort_unstable();
                        if ints.len() > 1
                            && ints.windows(2).all(|w| w[1].checked_sub(w[0]) == Some(1))
                        {
                            candidates
                                .insert((key.clone(), ints.iter().map(u32::to_string).collect()));
                        }
                    }
                }
                "Lnet/minecraft/class_2753;" | "Lnet/minecraft/class_2754;" if named(key) => {
                    for order in self.domains.get(key).into_iter().flatten() {
                        if order.len() == values.len()
                            && order.iter().all(|v| values.contains(v))
                            && !order.iter().any(|v| {
                                matches!(v.as_str(), "true" | "false") || v.parse::<i32>().is_ok()
                            })
                        {
                            candidates.insert((key.clone(), order.clone()));
                        }
                    }
                }
                _ => {}
            }
        }
        // Model selectors commonly omit properties that do not change the
        // rendered mesh. Require an exact alias and a unique typed domain.
        if !hints.contains_key(&alias) && !used.contains(&alias) {
            for order in self.domains.get(&alias).into_iter().flatten() {
                if match kind {
                    "Lnet/minecraft/class_2746;" => order == &["true", "false"],
                    "Lnet/minecraft/class_2758;" => order.iter().all(|v| v.parse::<u32>().is_ok()),
                    _ => false,
                } {
                    candidates.insert((alias.clone(), order.clone()));
                }
            }
        }
        if candidates.iter().any(|(k, _)| named(k)) {
            candidates.retain(|(k, _)| named(k));
        }
        (candidates.len() == 1).then(|| candidates.pop_first().unwrap())
    }

    fn property_with_hints(
        &self,
        root: &Field,
        hints: Option<&BTreeMap<String, Vec<String>>>,
        used: &BTreeSet<String>,
    ) -> Option<Domain> {
        let mut field = root.clone();
        for _ in 0..32 {
            if field.0 == "net/minecraft/class_2741" {
                if let Some(domain) = self.vanilla.get(&field.1) {
                    return Some(domain.clone());
                }
                if let Some(observation) = self.observed.get(&field) {
                    let domain = observation.as_ref()?;
                    if hints
                        .and_then(|h| h.get(&domain.0))
                        .is_some_and(|vs| vs.iter().any(|v| !domain.1.contains(v)))
                    {
                        return None;
                    }
                    return Some(domain.clone());
                }
                return self.resource_alias(root, &field, hints?, used);
            }
            if let Some(pair) = vanilla().fields.get(&format!("{}.{}", field.0, field.1)) {
                return Some(pair.clone());
            }
            let Some(value) = self.properties.get(&field) else {
                field.0 = self.parent(&field.0)?.to_owned();
                continue;
            };
            match value.as_ref()? {
                Declaration::Alias(next) => field = next.clone(),
                Declaration::Values(pair) => return Some(pair.clone()),
                Declaration::Enum(key, name) => {
                    return Some((key.clone(), self.enums.get(name)?.clone()?));
                }
            }
        }
        None
    }

    fn property(&self, root: &Field) -> Option<Domain> {
        self.property_with_hints(root, None, &BTreeSet::new())
    }

    pub fn layout(&self, owner: &str, id: &str) -> Option<BTreeMap<String, Vec<String>>> {
        self.layout_inner(owner, id, None)
    }

    /// Resolve a block layout with property names and domains extracted from
    /// the blockstate resource. This keeps the Java ABI scanner independent of
    /// a compiled BlockStateProperties state table.
    pub fn layout_with_hints(
        &self,
        owner: &str,
        id: &str,
        hints: &BTreeMap<String, Vec<String>>,
    ) -> Option<BTreeMap<String, Vec<String>>> {
        self.layout_inner(owner, id, Some(hints))
    }

    /// Explain the statically indexed registration and property declarations
    /// for an unresolved block. This is bounded, local evidence for semantic
    /// review. It does not execute Java or select a wire order.
    pub fn layout_evidence(&self, owner: &str, id: &str) -> Option<LayoutEvidence> {
        let class = self.registered_class(owner, id)?.to_owned();
        let mut hierarchy = Vec::new();
        let mut fields = Vec::new();
        let mut current = class.as_str();
        let mut seen = BTreeSet::new();
        for _ in 0..32 {
            if !seen.insert(current.to_owned()) { break; }
            hierarchy.push(current.to_owned());
            if let Some(Some(definitions)) = self.definitions.get(current) {
                for root in definitions {
                    let mut evidence = PropertyEvidence {
                        owner: root.0.clone(), field: root.1.clone(), descriptor: root.2.clone(),
                        declaration: None, property: None, values: Vec::new(),
                    };
                    if let Some(Some(declaration)) = self.properties.get(root) {
                        match declaration {
                            Declaration::Alias(target) => {
                                evidence.declaration = Some(format!("{}.{}", target.0, target.1));
                                if let Some((key, values)) = self.vanilla.get(&target.1)
                                    .or_else(|| self.observed.get(target).and_then(Option::as_ref))
                                {
                                    evidence.property = Some(key.clone());
                                    evidence.values = values.clone();
                                }
                            }
                            Declaration::Values((key, values)) => {
                                evidence.declaration = Some("literal_domain".into());
                                evidence.property = Some(key.clone());
                                evidence.values = values.clone();
                            }
                            Declaration::Enum(key, enum_class) => {
                                evidence.declaration = Some(format!("enum:{enum_class}"));
                                evidence.property = Some(key.clone());
                                evidence.values = self.enums.get(enum_class).and_then(Option::as_ref)
                                    .cloned().unwrap_or_default();
                            }
                        }
                    }
                    fields.push(evidence);
                }
            }
            if !self.inherits.contains(current) { break; }
            let Some(parent) = self.parent(current) else { break };
            current = parent;
        }
        Some(LayoutEvidence { registration_class: class, hierarchy, fields })
    }

    fn registered_class(&self, owner: &str, id: &str) -> Option<&str> {
        let (ns, path) = id.split_once(':')?;
        self.registrations
            .get(&(owner.to_owned(), id.to_owned()))
            .or_else(|| {
                (ns == owner)
                    .then(|| self.registrations.get(&(owner.to_owned(), path.to_owned())))
                    .flatten()
            })?
            .as_deref()
    }

    /// Learn shared Property singletons before resolving any layouts. Two
    /// different blocks may render different subsets of the same properties.
    /// Conflicting observations permanently invalidate the shared evidence.
    pub fn observe_layout(&mut self, owner: &str, id: &str, hints: &BTreeMap<String, Vec<String>>) {
        let Some(class) = self.registered_class(owner, id) else {
            return;
        };
        let mut current = class.to_owned();
        for _ in 0..32 {
            let Some(Some(fields)) = self.definitions.get(&current) else {
                break;
            };
            for root in fields {
                let Some(Some(Declaration::Alias(target))) = self.properties.get(root) else {
                    continue;
                };
                if target.0 != "net/minecraft/class_2741" || root.2 != target.2 {
                    continue;
                }
                let alias = root.1.to_ascii_lowercase();
                if !hints.contains_key(&alias) {
                    continue;
                }
                if let Some(domain) = self.resource_alias(root, target, hints, &BTreeSet::new()) {
                    if domain.0 == alias {
                        insert(&mut self.observed, target.clone(), Some(domain));
                    }
                }
            }
            if !self.inherits.contains(&current) {
                break;
            }
            let Some(parent) = self.parent(&current) else {
                break;
            };
            current = parent.to_owned();
        }
    }

    fn layout_inner(
        &self,
        owner: &str,
        id: &str,
        hints: Option<&BTreeMap<String, Vec<String>>>,
    ) -> Option<BTreeMap<String, Vec<String>>> {
        let class = self.registered_class(owner, id)?;
        let mut layout = BTreeMap::new();
        let mut current = class;
        let mut guarded = BTreeSet::new();
        for _ in 0..32 {
            if let Some((parent, defines, domains)) = vanilla().classes.get(current) {
                if guarded.contains(current) {
                    return None;
                }
                if let Some(domains) = domains {
                    for (key, values) in domains {
                        if layout.insert(key.clone(), values.clone()).is_some() {
                            return None;
                        }
                    }
                    return Some(layout);
                }
                if *defines {
                    return None;
                }
                current = parent;
                continue;
            }
            for base in vanilla().guarded.keys() {
                if self.overrides.contains(&(current.to_owned(), base.clone())) {
                    guarded.insert(base.as_str());
                }
            }
            for root in self.definitions.get(current)?.as_ref()? {
                let used = layout.keys().cloned().collect();
                let (key, values) = self.property_with_hints(root, hints, &used)?;
                if layout.insert(key, values).is_some() {
                    return None;
                }
            }
            if !self.inherits.contains(current) {
                return Some(layout);
            }
            current = self.parent(current)?;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_aliases_follow_runtime_order_and_reject_conflicting_evidence() {
        let mut scan = Scan::default();
        let descriptor = "Lnet/minecraft/class_2754;";
        let root = ("Fixture".into(), "MODE".into(), descriptor.into());
        let field = (
            "net/minecraft/class_2741".into(),
            "unknown".into(),
            descriptor.into(),
        );
        scan.properties
            .insert(root.clone(), Some(Declaration::Alias(field)));
        scan.definitions.insert("Fixture".into(), Some(vec![root]));
        for name in ["a", "b"] {
            scan.registrations
                .insert(("demo".into(), name.into()), Some("Fixture".into()));
        }
        let hint = |a: &str, b: &str| BTreeMap::from([("mode".into(), vec![a.into(), b.into()])]);
        let selector = hint("first", "second");
        assert!(scan
            .layout_with_hints("demo", "demo:a", &selector)
            .is_none());
        scan.observe_domains(&hint("second", "first"));
        scan.observe_layout("demo", "demo:a", &selector);
        assert_eq!(
            scan.layout("demo", "demo:b").unwrap()["mode"],
            ["second", "first"]
        );
        scan.observe_domains(&hint("one", "two"));
        scan.observe_layout("demo", "demo:b", &hint("one", "two"));
        assert!(scan
            .layout_with_hints("demo", "demo:a", &selector)
            .is_none());
    }

    #[test]
    fn same_path_is_scoped_and_conflicting_class_definitions_fail_closed() {
        let mut scan = Scan::default();
        let registration = ("example".to_owned(), "switch".to_owned());
        insert(
            &mut scan.registrations,
            registration.clone(),
            Some("Switch".to_owned()),
        );
        let f = (
            "Switch".into(),
            "MODE".into(),
            "Lnet/minecraft/class_2754;".into(),
        );
        insert(
            &mut scan.definitions,
            "Switch".into(),
            Some(vec![f.clone()]),
        );
        insert(
            &mut scan.properties,
            f,
            Some(Declaration::Enum("mode".into(), "Mode".into())),
        );
        let lookup = |s: &Scan| s.layout("example", "example:switch");
        assert!(lookup(&scan).is_none());
        let mut dependency = Scan::default();
        insert(
            &mut dependency.enums,
            "Mode".into(),
            Some(vec!["z".into(), "a".into()]),
        );
        scan.merge(dependency);
        assert_eq!(lookup(&scan).unwrap()["mode"], ["z", "a"]);
        assert!(scan.layout("example", "foreign:switch").is_none());
        assert!(scan.layout("other", "example:switch").is_none());
        let mut boolean = Scan::default();
        insert(
            &mut boolean.registrations,
            ("example".into(), "lamp".into()),
            Some("Lamp".into()),
        );
        let powered = (
            "net/minecraft/class_2741".into(),
            "missing_powered".into(),
            "Lnet/minecraft/class_2746;".into(),
        );
        insert(&mut boolean.definitions, "Lamp".into(), Some(vec![powered]));
        let hints = [("powered".into(), vec!["true".into(), "false".into()])]
            .into_iter()
            .collect();
        assert_eq!(
            boolean
                .layout_with_hints("example", "example:lamp", &hints)
                .unwrap()["powered"],
            ["true", "false"]
        );
        let mut unresolved_enum = Scan::default();
        insert(
            &mut unresolved_enum.registrations,
            ("example".into(), "enum".into()),
            Some("EnumBlock".into()),
        );
        let enum_field = (
            "net/minecraft/class_2741".into(),
            "missing_enum".into(),
            "Lnet/minecraft/class_2754;".into(),
        );
        insert(
            &mut unresolved_enum.definitions,
            "EnumBlock".into(),
            Some(vec![enum_field]),
        );
        let enum_hints = [("mode".into(), vec!["z".into(), "a".into()])]
            .into_iter()
            .collect();
        assert!(unresolved_enum
            .layout_with_hints("example", "example:enum", &enum_hints)
            .is_none());
        insert(
            &mut scan.registrations,
            registration.clone(),
            Some("Other".into()),
        );
        insert(&mut scan.registrations, registration, Some("Switch".into()));
        assert!(lookup(&scan).is_none());
    }
}
