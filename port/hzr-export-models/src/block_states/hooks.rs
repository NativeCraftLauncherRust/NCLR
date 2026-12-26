//! Bounded data flow for state-definition patches. No classes are executed.
//! Symbol bindings are generated once from the unmodified version ABI. Neither
//! mod IDs nor the state numbers of any installation are part of that ABI.
use super::{classfile as cf, insert, vanilla, ClassFile, Constant, Field, Scan};
use crate::flow::{self, Op};
use std::collections::{BTreeMap, BTreeSet};

type Domains = BTreeMap<String, Vec<String>>;
const PROPS: &str = "net/minecraft/class_2741";
const BUILDER: &str = "Lnet/minecraft/class_2689$class_2690;";
const SETTINGS: &str = "net/minecraft/class_4970$class_2251";
const BUILD: &str = "method_9515";
const LIMIT: usize = 4096;

#[derive(Default)]
struct Symbols {
    prototypes: BTreeMap<&'static str, &'static str>,
    classes: BTreeMap<&'static str, &'static str>,
    properties: BTreeMap<&'static str, (&'static str, usize)>,
    uses: BTreeSet<(&'static str, &'static str)>,
    aliases: BTreeMap<&'static str, &'static str>,
    settings: BTreeMap<(&'static str, &'static str), &'static str>,
    calls_super: BTreeSet<&'static str>,
}
fn symbols() -> &'static Symbols {
    static TABLE: std::sync::OnceLock<Symbols> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut s = Symbols::default();
        for line in include_str!("../vanilla-symbols-1.21.1.txt").lines() {
            let words: Vec<_> = line.split_ascii_whitespace().collect();
            match words.as_slice() {
                ["prototype", field, id] => {
                    s.prototypes.insert(field, id);
                }
                ["instance", ty, ids @ ..] => {
                    for id in ids {
                        s.classes.insert(id, ty);
                    }
                }
                ["setting", name, value, ids @ ..] => {
                    for id in ids {
                        s.settings.insert((id, name), value);
                    }
                }
                ["property", field, key, size] => {
                    s.properties.insert(field, (key, size.parse().unwrap()));
                }
                ["uses", ty, field] => {
                    s.uses.insert((ty, field));
                }
                ["alias", field, name] => {
                    s.aliases.insert(field, name);
                }
                ["super", ty] => {
                    s.calls_super.insert(ty);
                }
                _ => unreachable!("malformed version symbols"),
            }
        }
        s
    })
}

#[derive(Clone, Debug, PartialEq)]
enum BoolSource {
    Literal(bool),
    Field(Field),
    EmptyArguments,
}
#[derive(Clone, Debug, PartialEq)]
enum Guard {
    Bool(Field, bool),
    Setting(String, String, bool),
    Unknown,
}
#[derive(Clone, Debug, PartialEq)]
struct Effect {
    fields: Vec<Field>,
    calls: Vec<Field>,
    guards: Vec<Guard>,
    targets: Vec<String>,
    action: String,
    owner: String,
    swap: Option<(String, String)>,
}
#[derive(Default)]
pub(super) struct Index {
    effects: BTreeMap<Field, Option<Effect>>,
    bools: BTreeMap<Field, Option<BoolSource>>,
    // The block class and settings type are kept separate. Only use
    // unambiguous allocations. Do not transfer a setting between mod IDs.
    settings: BTreeMap<(String, String, String), Option<String>>,
    configs: BTreeMap<String, Option<String>>,
    filters: BTreeSet<String>,
    pub(super) overrides: BTreeMap<String, bool>,
}
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub owner: String,
    pub class: String,
    pub target: String,
    pub method: String,
    pub action: String,
    pub config: Option<String>,
    pub calls: Vec<String>,
    pub guards: Vec<String>,
    pub missing: Vec<String>,
    pub affected: Domains,
    pub active: bool,
    pub conditional: bool,
    pub replacement: bool,
}

fn as_field(c: &ClassFile, op: Op) -> Option<Field> {
    matches!(op.code, 0xb2..=0xb5).then(|| cf::field_ref(&c.constants, op.arg as usize))?
}
fn as_call(c: &ClassFile, op: Op) -> Option<Field> {
    matches!(op.code, 0xb6..=0xb9).then(|| cf::method_ref(&c.constants, op.arg as usize))?
}
fn reference(f: &Field) -> String {
    format!("{}.{}", f.0, f.1)
}
fn targets(meta: &cf::Annotations) -> Vec<String> {
    let mut targets = BTreeSet::new();
    for ann in meta
        .class
        .iter()
        .filter(|v| v.kind == "Lorg/spongepowered/asm/mixin/Mixin;")
    {
        for (kind, values) in &ann.values {
            if !matches!(kind.as_str(), "value" | "targets") {
                continue;
            }
            for name in values.iter().take(64) {
                let name = name
                    .strip_prefix('L')
                    .and_then(|n| n.strip_suffix(';'))
                    .unwrap_or(name);
                if name.len() <= 512 && !name.is_empty() {
                    targets.insert(name.replace('.', "/"));
                }
            }
        }
    }
    targets.into_iter().collect()
}

// A guard is usable only when one successor bypasses the mutation and
// the other leads to it. Arbitrary branches are retained as unresolved.
fn can_reach(ops: &[Op], start: usize, goal: usize) -> bool {
    let mut pending = vec![start];
    let mut seen = BTreeSet::new();
    while let Some(i) = pending.pop() {
        if i == goal {
            return true;
        }
        if i > goal || !seen.insert(i) {
            continue;
        }
        let Some(op) = ops.get(i) else { continue };
        if matches!(op.code,0x99..=0xa7|0xc6..=0xc8) {
            pending.push(op.arg as usize);
        }
        if !matches!(op.code, 0xa7 | 0xac..=0xb1 | 0xbf | 0xc8) {
            pending.push(i + 1)
        }
    }
    false
}

fn guards(c: &ClassFile, ops: &[Op], goal: usize) -> Vec<Guard> {
    let mut out = vec![];
    for (i, op) in ops[..goal]
        .iter()
        .enumerate()
        .filter(|(_, o)| matches!(o.code, 0x99..=0xa6 | 0xaa | 0xab | 0xc6 | 0xc7))
    {
        if out.len() >= 16 || matches!(op.code, 0xaa | 0xab) || (op.arg as usize) <= i {
            out.push(Guard::Unknown);
            break;
        }
        let yes = can_reach(ops, op.arg as usize, goal);
        let no = can_reach(ops, i + 1, goal);
        if yes == no {
            continue;
        }
        let Some(last) = i.checked_sub(1).and_then(|p| as_field(c, ops[p])) else {
            out.push(Guard::Unknown);
            continue;
        };
        match op.code {
            0x99 | 0x9a if last.2 == "Z" => out.push(Guard::Bool(last, yes == (op.code == 0x9a))),
            0xa5 | 0xa6 if i >= 2 && ops[i - 1].code == 0xb2 && ops[i - 2].code == 0xb4 => {
                if let Some(first) =
                    as_field(c, ops[i - 2]).filter(|f| f.0 == SETTINGS && f.2 == last.2)
                {
                    out.push(Guard::Setting(
                        first.1,
                        reference(&last),
                        yes == (op.code == 0xa5),
                    ));
                } else {
                    out.push(Guard::Unknown)
                }
            }
            _ => out.push(Guard::Unknown),
        }
    }
    out
}

impl Index {
    pub(super) fn merge(&mut self, other: Self) {
        for (k, v) in other.effects {
            insert(&mut self.effects, k, v);
        }
        for (k, v) in other.bools {
            insert(&mut self.bools, k, v);
        }
        for (k, v) in other.settings {
            insert(&mut self.settings, k, v);
        }
        for (k, v) in other.configs {
            insert(&mut self.configs, k, v);
        }
        self.filters.extend(other.filters);
    }
    pub(super) fn dependencies(&self, mut add: impl FnMut(&str)) {
        for e in self.effects.values().flatten() {
            for f in e.fields.iter().chain(&e.calls) {
                add(&f.0);
            }
            for g in &e.guards {
                if let Guard::Bool(f, _) = g {
                    add(&f.0)
                }
            }
        }
        for value in self.bools.values().flatten() {
            if let BoolSource::Field(f) = value {
                add(&f.0);
            }
        }
    }
    pub(super) fn scan(
        &mut self,
        c: &ClassFile,
        owner: Option<&str>,
        annotations: Option<&cf::Annotations>,
    ) -> bool {
        let targets = annotations.map(targets).unwrap_or_default();
        let is_mixin = annotations.is_some();
        let mut changed = false;
        let mut empty_tests = BTreeSet::new();
        for m in &c.methods {
            if m.descriptor != "()Z" {
                continue;
            }
            let Some(ops) = super::method(c, &m.name) else {
                continue;
            };
            let calls: Vec<_> = ops
                .iter()
                .filter_map(|&(op, i)| {
                    matches!(op, 0xb6..=0xb9)
                        .then(|| cf::method_ref(&c.constants, i))
                        .flatten()
                })
                .collect();
            if matches!(ops.last(), Some((0xac, _)))
                && calls.first().is_some_and(|f| {
                    f.0 == "net/fabricmc/loader/api/FabricLoader" && f.1 == "getInstance"
                })
                && calls.get(1).is_some_and(|f| f.1 == "getLaunchArguments")
                && calls
                    .last()
                    .is_some_and(|f| f.0 == "java/util/stream/Stream" && f.1 == "anyMatch")
                && calls[2..calls.len() - 1]
                    .iter()
                    .all(|f| matches!(f.1.as_str(), "stream" | "toList"))
            {
                empty_tests.insert(m.name.clone());
            }
        }
        let has_settings = c
            .constants
            .iter()
            .any(|v| matches!(v,Constant::Utf8(s) if s==SETTINGS));
        for (ix, m) in c.methods.iter().enumerate() {
            let builder = m.descriptor.contains(BUILDER);
            let init = matches!(m.name.as_str(), "<init>" | "<clinit>");
            if !builder && !init && !has_settings {
                continue;
            }
            let Some(body) = m
                .code
                .as_ref()
                .and_then(|code| flow::decode(code, &[]).ok())
            else {
                continue;
            };
            let ops = &body.ops;
            if ops.len() > 8192 {
                continue;
            }
            let mut pending_settings = BTreeMap::new();
            let mut settings_start = None;
            let mut fields = vec![];
            let mut calls = vec![];
            let mut mutation = None;
            let mut swap = None;
            // Capture a constructor wrapped inside a registration slice. A
            // string literal anywhere else in the class cannot select a block.
            if targets.iter().any(|v| v == "net/minecraft/class_2246") {
                if let Some(ann) = annotations.and_then(|a| a.methods.get(&ix)).and_then(|v| {
                    v.iter().find(|a| {
                        (a.kind.ends_with("/WrapOperation;") || a.kind.ends_with("/Redirect;"))
                            && a.values
                                .get("method")
                                .is_some_and(|v| v.iter().any(|t| t == "<clinit>"))
                            && a.values
                                .get("at")
                                .is_some_and(|v| v.iter().any(|t| t == "NEW"))
                    })
                }) {
                    let ids: Vec<_> = ann
                        .values
                        .get("slice")
                        .into_iter()
                        .flatten()
                        .filter_map(|s| s.strip_prefix("stringValue="))
                        .map(|name| {
                            if name.contains(':') {
                                name.to_string()
                            } else {
                                format!("minecraft:{name}")
                            }
                        })
                        .filter(|id| symbols().classes.contains_key(id.as_str()))
                        .collect();
                    let new: Vec<_> = ops
                        .iter()
                        .enumerate()
                        .filter(|(_, op)| op.code == 0xbb)
                        .map(|(i, op)| (i, cf::class_name(&c.constants, op.arg as usize)))
                        .filter(|(_, ty)| vanilla().classes.contains_key(ty))
                        .collect();
                    if let ([id], [(i, ty)]) = (ids.as_slice(), new.as_slice()) {
                        mutation = Some(*i);
                        swap = Some((id.clone(), ty.clone()));
                    }
                }
            }
            for (i, &op) in ops.iter().enumerate() {
                if let Some(f) = as_field(c, op).filter(|f| {
                    init && matches!(op.code, 0xb3 | 0xb5)
                        && i > 0
                        && self.bools.len() < 16384
                        && f.0 == c.name
                        && f.2 == "Z"
                }) {
                    let prev = ops[i - 1];
                    let value = match prev.code {
                        3 | 4 => Some(BoolSource::Literal(prev.code == 4)),
                        0xb2 | 0xb4 => as_field(c, prev).map(BoolSource::Field),
                        0xb8 if as_call(c, prev)
                            .is_some_and(|v| v.0 == c.name && empty_tests.contains(&v.1)) =>
                        {
                            Some(BoolSource::EmptyArguments)
                        }
                        _ => None,
                    };
                    insert(&mut self.bools, f, value);
                }
                if let Some(f) = as_field(c, op).filter(|f| {
                    is_mixin
                        && op.code == 0xb3
                        && init
                        && f.0 == c.name
                        && f.2.starts_with("Lnet/minecraft/class_27")
                }) {
                    if targets.iter().any(|t| {
                        t == PROPS && symbols().properties.contains_key(f.1.as_str())
                            || symbols()
                                .aliases
                                .contains_key(format!("{t}.{}", f.1).as_str())
                    }) {
                        fields.push(f);
                        mutation = Some(i);
                    }
                }
                let Some(call) = as_call(c, op) else { continue };
                if let Some(ns) = owner.filter(|_| has_settings) {
                    if call.0 == SETTINGS && call.1 == "method_9637" {
                        settings_start = Some(i);
                        pending_settings.clear();
                        for ((id, name), value) in symbols()
                            .settings
                            .range(("*", "")..)
                            .take_while(|((id, _), _)| *id == "*")
                        {
                            let _ = id;
                            pending_settings.insert(name.to_string(), value.to_string());
                        }
                    } else if call.0 == SETTINGS
                        && call.2.starts_with("(Lnet/minecraft/class_4970;)")
                        && i > 0
                    {
                        if let Some(id) = as_field(c, ops[i - 1])
                            .filter(|v| v.0 == "net/minecraft/class_2246")
                            .and_then(|f| symbols().prototypes.get(f.1.as_str()).copied())
                        {
                            settings_start = Some(i);
                            pending_settings.clear();
                            for ((_, name), value) in symbols()
                                .settings
                                .range((id, "")..)
                                .take_while(|((key, _), _)| *key == id)
                            {
                                pending_settings.insert(name.to_string(), value.to_string());
                            }
                        }
                    } else if call.0 == SETTINGS && settings_start.is_some() && i > 0 {
                        if let Some(f) = as_field(c, ops[i - 1])
                            .filter(|f| call.2.starts_with(&format!("({})", f.2)))
                        {
                            for ((_, name), value) in symbols()
                                .settings
                                .range(("*", "")..)
                                .take_while(|((id, _), _)| *id == "*")
                            {
                                if value.split_once('.').map(|p| p.0) == Some(f.0.as_str()) {
                                    pending_settings.insert(name.to_string(), reference(&f));
                                }
                            }
                        }
                    } else if call.1 == "<init>"
                        && call.2.contains(SETTINGS)
                        && settings_start.take().is_some_and(|at| i - at <= 96)
                    {
                        for (k, v) in std::mem::take(&mut pending_settings) {
                            if self.settings.len() < LIMIT {
                                insert(
                                    &mut self.settings,
                                    (ns.to_owned(), call.0.clone(), k),
                                    Some(v),
                                );
                            }
                        }
                    }
                }
                if !builder {
                    continue;
                }
                if call.0 == "net/minecraft/class_2689$class_2690" && call.1 == "method_11667" {
                    let mut pos = i;
                    while pos >= 4
                        && ops[pos - 1].code == 0x53
                        && ops[pos - 2].code == 0xb2
                        && ops[pos - 4].code == 0x59
                    {
                        if let Some(f) = as_field(c, ops[pos - 2]) {
                            fields.push(f);
                        }
                        pos -= 4;
                    }
                    mutation = Some(i);
                } else if op.code == 0xb8 && call.2.contains(BUILDER) {
                    calls.push(call);
                    mutation = Some(i);
                }
            }
            if let Some(goal) = mutation.filter(|&goal| {
                goal <= 512 && self.effects.len() < LIMIT && fields.len() <= 12 && calls.len() <= 16
            }) {
                let injected = annotations
                    .and_then(|a| a.methods.get(&ix))
                    .and_then(|list| {
                        list.iter().find(|a| {
                            a.kind
                                .starts_with("Lorg/spongepowered/asm/mixin/injection/")
                                && a.values.get("method").is_some_and(|v| {
                                    v.iter().any(|t| t.split('(').next() == Some(BUILD))
                                })
                        })
                    });
                if is_mixin && m.name != BUILD && !init && injected.is_none() && swap.is_none() {
                    continue;
                }
                let action = if swap.is_some() {
                    "constructor".to_owned()
                } else if init {
                    "field_write".to_owned()
                } else if let Some(a) = injected {
                    a.kind.clone()
                } else {
                    "builder".to_owned()
                };
                let e = Effect {
                    swap,
                    owner: owner.unwrap_or("").to_owned(),
                    targets: targets.clone(),
                    fields,
                    calls,
                    guards: guards(c, ops, goal),
                    action,
                };
                insert(
                    &mut self.effects,
                    (c.name.clone(), m.name.clone(), m.descriptor.clone()),
                    Some(e),
                );
                changed |= is_mixin;
            }
        }
        changed
    }
}

impl Scan {
    // Clients with a full import know exactly which config declared each
    // mixin. Legacy imports still have annotated bytecode for review.
    pub fn mixin_configs(&mut self, owner: &str, configs: BTreeMap<String, String>) {
        self.hooks.filters.insert(owner.into());
        for (class, source) in configs {
            insert(&mut self.hooks.configs, class, Some(source));
        }
    }
    pub fn configure_states(&mut self, values: BTreeMap<String, bool>) {
        self.hooks.overrides = values;
    }
    pub fn link_properties(&mut self) {
        // The game ABI provides a symbol, name and arity. Obtain values and
        // their order from the installed game's protocol rows, never an
        // embedded table of state IDs. Multiple matching domains stay open.
        for (field, (name, n)) in &symbols().properties {
            let Some(all) = self.domains.get(*name) else {
                continue;
            };
            let mut matching = all.iter().filter(|values| values.len() == *n);
            if let Some(values) = matching.next().filter(|_| matching.next().is_none()) {
                self.vanilla
                    .entry(field.to_string())
                    .or_insert((name.to_string(), values.clone()));
            }
        }
    }

    fn guards_for(&self, id: &str, ty: &str, owner: &str, change: &mut Change, e: &Effect) {
        for guard in &e.guards {
            let result = match guard {
                Guard::Unknown => {
                    change.guards.push("dynamic branch".into());
                    None
                }
                Guard::Bool(field, wanted) => {
                    let mut field = field;
                    let mut answer = None;
                    for _ in 0..12 {
                        let key = reference(field);
                        let local = self
                            .hooks
                            .overrides
                            .get(&format!("{}/{}", e.owner, field.1))
                            .or_else(|| self.hooks.overrides.get(&key));
                        if let Some(value) = local {
                            change
                                .guards
                                .push(format!("config {key}={value}, requires {wanted}"));
                            answer = Some(value == wanted);
                            break;
                        }
                        match self.hooks.bools.get(field).and_then(Option::as_ref) {
                            Some(BoolSource::Field(f)) => {
                                change.guards.push(format!("{key} <- {}", reference(f)));
                                field = f;
                            }
                            Some(BoolSource::Literal(v)) => {
                                change
                                    .guards
                                    .push(format!("default {key}={v}, requires {wanted}"));
                                change.conditional = true;
                                answer = Some(v == wanted);
                                break;
                            }
                            Some(BoolSource::EmptyArguments) => {
                                change
                                    .guards
                                    .push(format!("{key}=false (no launch arguments)"));
                                answer = Some(!wanted);
                                break;
                            }
                            None => {
                                change.guards.push(format!("{key} requires {wanted}"));
                                break;
                            }
                        }
                    }
                    answer
                }
                Guard::Setting(name, expected, same) => {
                    let value = symbols()
                        .settings
                        .get(&(id, name.as_str()))
                        .copied()
                        .or_else(|| {
                            self.hooks
                                .settings
                                .get(&(owner.to_owned(), ty.to_owned(), name.clone()))
                                .and_then(Option::as_deref)
                        });
                    change.guards.push(format!(
                        "settings.{name} {} {expected}, observed {}",
                        if *same { "==" } else { "!=" },
                        value.unwrap_or("unknown")
                    ));
                    value.map(|v| (v == expected) == *same)
                }
            };
            match result {
                Some(false) => change.active = false,
                None => {
                    change.conditional = true;
                    change
                        .missing
                        .push(change.guards.last().cloned().unwrap_or_default());
                }
                _ => (),
            }
        }
    }
    fn trace_change(
        &self,
        id: &str,
        ty: &str,
        owner: &str,
        e: &Effect,
        change: &mut Change,
        depth: usize,
    ) {
        if depth > 8 || change.calls.len() >= 24 {
            change.missing.push("method traversal limit".into());
            return;
        }
        self.guards_for(id, ty, owner, change, e);
        for f in &e.fields {
            change.calls.push(reference(f));
            if let Some((k, v)) = self.property(f) {
                if change
                    .affected
                    .insert(k.clone(), v.clone())
                    .is_some_and(|prior| prior != v)
                {
                    change.missing.push(format!("conflicting declaration {k}"));
                }
            } else {
                change.missing.push(format!("field:{}", reference(f)));
            }
        }
        for call in &e.calls {
            if change.calls.len() >= 24 {
                change.missing.push("method traversal limit".into());
                break;
            }
            change.calls.push(reference(call));
            if let Some(Some(helper)) = self.hooks.effects.get(call) {
                self.trace_change(id, ty, owner, helper, change, depth + 1);
            } else {
                change.missing.push(format!("method:{}", reference(call)));
            }
        }
    }
    pub fn state_changes(&self, owner: &str, id: &str) -> Vec<Change> {
        let Some(ty) = symbols()
            .classes
            .get(id)
            .copied()
            .or_else(|| self.registered_class(owner, id))
        else {
            return vec![];
        };
        let mut chain = BTreeSet::new();
        let mut current = ty;
        for _ in 0..32 {
            if !chain.insert(current) {
                break;
            }
            if let Some((parent, defines, _)) = vanilla().classes.get(current) {
                if *defines && !symbols().calls_super.contains(current) {
                    break;
                }
                current = parent;
            } else if self.inherits.contains(current) {
                let Some(parent) = self.parent(current) else {
                    break;
                };
                current = parent;
            } else {
                break;
            }
        }
        let mut result = Vec::new();
        for ((class, method, _), effect) in &self.hooks.effects {
            let Some(e) = effect else { continue };
            let config = self.hooks.configs.get(class).and_then(Option::as_ref);
            if !e.targets.is_empty() && self.hooks.filters.contains(&e.owner) && config.is_none() {
                continue;
            }
            let regular = e.targets.is_empty()
                && method == BUILD
                && !e.calls.is_empty()
                && chain.contains(class.as_str());
            if !regular && e.targets.is_empty() {
                continue;
            }
            let replace = e.action == "field_write";
            let target = if let Some((block, new)) = &e.swap {
                (block == id).then_some(new)
            } else if regular {
                Some(class)
            } else {
                e.targets.iter().find(|t| {
                    if replace {
                        e.fields.iter().any(|f| {
                            let key = format!("{t}.{}", f.1);
                            let field = if t.as_str() == PROPS {
                                Some(f.1.as_str())
                            } else {
                                symbols().aliases.get(key.as_str()).copied()
                            };
                            field.is_some_and(|name| {
                                chain
                                    .iter()
                                    .any(|cls| symbols().uses.contains(&(cls, name)))
                            })
                        })
                    } else {
                        chain.contains(t.as_str())
                    }
                })
            };
            let Some(target) = target else { continue };
            let mut change = Change {
                owner: e.owner.clone(),
                class: class.clone(),
                target: target.clone(),
                method: method.clone(),
                action: e.action.clone(),
                config: config.cloned(),
                active: true,
                replacement: replace,
                ..Default::default()
            };
            if regular {
                // Direct fields are handled by the ordinary definition parser.
                let mut helper = e.clone();
                helper.fields.clear();
                self.trace_change(id, ty, owner, &helper, &mut change, 0);
            } else {
                self.trace_change(id, ty, owner, e, &mut change, 0);
            }
            if let Some((_, new)) = &e.swap {
                if let Some((_, _, Some(domains))) = vanilla().classes.get(new) {
                    change.affected.extend(domains.iter().cloned());
                    change.calls.push(format!("{new}.<init>"));
                }
            }
            if change.affected.is_empty() && change.missing.is_empty() {
                change.missing.push("unresolved builder arguments".into());
            }
            if !change.missing.is_empty() {
                change.conditional = true
            }
            result.push(change);
            if result.len() >= 32 {
                break;
            }
        }
        result
    }
}
