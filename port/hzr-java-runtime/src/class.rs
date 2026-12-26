use super::{Error, Result, ir};
use hzr_bytecode::classfile::{self as cf, ClassFile, Constant, Execution};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, OnceLock},
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Method {
    pub owner: String,
    pub name: String,
    pub desc: String,
}
impl Method {
    pub fn new(owner: &str, name: &str, desc: &str) -> Self {
        Self {
            owner: owner.into(),
            name: name.into(),
            desc: desc.into(),
        }
    }
    pub fn signature(&self) -> Result<Signature<'_>> {
        Signature::parse(&self.desc)
    }
}

pub struct Signature<'a> {
    pub args: Vec<&'a str>,
    pub ret: &'a str,
}
fn field_type<'a>(s: &mut &'a str) -> Result<&'a str> {
    let orig = *s;
    let t = s.trim_start_matches('[');
    if orig.len() - t.len() > 255 {
        return Err("array rank".into());
    }
    *s = match t.as_bytes().first() {
        Some(b'B' | b'S' | b'I' | b'J' | b'F' | b'D' | b'Z' | b'C') => &t[1..],
        Some(b'L') => {
            t.split_once(';')
                .filter(|(kind, _)| kind.len() > 1)
                .ok_or("invalid reference descriptor")?
                .1
        }
        _ => return Err("invalid field descriptor".into()),
    };
    Ok(&orig[..orig.len() - s.len()])
}
impl<'a> Signature<'a> {
    pub fn parse(desc: &'a str) -> Result<Self> {
        let mut s = desc.strip_prefix('(').ok_or("method descriptor")?;
        let mut args = Vec::new();
        let mut slots = 0;
        while !s.starts_with(')') {
            let a = field_type(&mut s)?;
            slots += if matches!(a, "J" | "D") { 2 } else { 1 };
            if slots > 255 {
                return Err("too many parameters".into());
            }
            args.push(a);
        }
        s = &s[1..];
        let ret = if s == "V" {
            s
        } else {
            let r = field_type(&mut s)?;
            if !s.is_empty() {
                return Err("invalid return type".into());
            }
            r
        };
        Ok(Self { args, ret })
    }
}
pub(crate) struct Class {
    pub file: ClassFile,
    pub info: Execution,
    pub interfaces: Vec<String>,
    methods: HashMap<(String, String), usize>,
    bodies: Vec<OnceLock<Result<ir::Body>>>,
    refs: Vec<OnceLock<Result<Method>>>,
}
impl Class {
    fn load(bytes: &[u8]) -> Result<Self> {
        let (file, info) = cf::parse_executable(bytes).map_err(|e| Error::new(e.0))?;
        if file.name.len() > 512
            || file.name.starts_with('[')
            || file.name.contains(['.', ';', '\0'])
            || file.name.split('/').any(str::is_empty)
        {
            return Err("invalid class name".into());
        }
        let interfaces = info
            .interfaces
            .iter()
            .map(|i| cf::class_name(&file.constants, *i))
            .collect();
        let mut methods = HashMap::new();
        for (index, m) in file.methods.iter().enumerate() {
            Signature::parse(&m.descriptor)?;
            if methods
                .insert((m.name.clone(), m.descriptor.clone()), index)
                .is_some()
            {
                return Err("duplicate method".into());
            }
        }
        let bodies = (0..file.methods.len()).map(|_| OnceLock::new()).collect();
        let refs = (0..file.constants.len()).map(|_| OnceLock::new()).collect();
        Ok(Self {
            file,
            info,
            interfaces,
            methods,
            bodies,
            refs,
        })
    }
    pub fn index(&self, m: &Method) -> Option<usize> {
        self.methods.get(&(m.name.clone(), m.desc.clone())).copied()
    }
    pub fn body(&self, index: usize) -> Result<&ir::Body> {
        self.bodies[index]
            .get_or_init(|| {
                let code = self.file.methods[index]
                    .code
                    .as_ref()
                    .ok_or("no executable body")?;
                ir::decode(
                    code,
                    self.info
                        .handlers
                        .get(&index)
                        .map(Vec::as_slice)
                        .unwrap_or_default(),
                )
            })
            .as_ref()
            .map_err(Clone::clone)
    }
    pub fn annotations(&self) -> &cf::Annotations {
        &self.info.annotations
    }
    pub fn class_signature(&self) -> Option<&str> {
        self.info.class_signature.as_deref()
    }
    pub fn field_signature(&self, index: usize) -> Option<&str> {
        self.info.field_signatures.get(&index).map(String::as_str)
    }
    pub fn method_signature(&self, index: usize) -> Option<&str> {
        self.info.method_signatures.get(&index).map(String::as_str)
    }
    pub fn interfaces(&self) -> &[String] {
        &self.interfaces
    }
    pub fn class(&self, n: usize) -> Result<String> {
        let name = cf::class_name(&self.file.constants, n);
        if name.is_empty() {
            return Err("expected class".into());
        }
        Ok(name)
    }
    pub fn reference(&self, n: usize) -> Result<&Method> {
        self.refs
            .get(n)
            .ok_or("invalid reference")?
            .get_or_init(|| {
                let cp = &self.file.constants;
                let (owner, name, desc) = cf::method_ref(cp, n)
                    .or_else(|| cf::field_ref(cp, n))
                    .ok_or("invalid member reference")?;
                if owner.is_empty() || name.is_empty() || desc.is_empty() {
                    return Err("empty member reference".into());
                }
                Ok(Method { owner, name, desc })
            })
            .as_ref()
            .map_err(Clone::clone)
    }
    pub fn handle(&self, n: usize) -> Result<(u8, &Method)> {
        let Some(Constant::MethodHandle { reference }) = self.file.constants.get(n) else {
            return Err("invalid handle".into());
        };
        Ok((
            *self.info.handles.get(&n).ok_or("missing handle")?,
            self.reference(*reference)?,
        ))
    }
    pub fn method_type(&self, n: usize) -> Result<String> {
        cf::method_type(&self.file.constants, n).ok_or("invalid method type".into())
    }
    pub fn dynamic(&self, n: usize) -> Result<(String, String, &cf::Bootstrap)> {
        let cp = &self.file.constants;
        let Some(Constant::InvokeDynamic {
            name,
            kind,
            bootstrap,
        }) = cp.get(n)
        else {
            return Err("invalid invokedynamic".into());
        };
        if kind != "I" {
            return Err("unexpected dynamic constant".into());
        }
        let num = |s: &str| {
            s.strip_prefix('#')
                .and_then(|x| x.parse::<usize>().ok())
                .ok_or("invalid constant index")
        };
        let Some(Constant::NameAndType { name, kind }) = cp.get(num(name)?) else {
            return Err("invalid name and type".into());
        };
        Ok((
            cf::utf8(cp, num(name)?),
            cf::utf8(cp, num(kind)?),
            self.file
                .bootstraps
                .get(*bootstrap)
                .ok_or("missing bootstrap")?,
        ))
    }
}

/// Class images are shared by all sessions. Fields and initialization state
/// live in the Vm and never leak across connections.
#[derive(Default, Clone)]
pub struct Classes {
    pub(crate) services: BTreeMap<String, Vec<String>>,
    pub(crate) loaded: BTreeMap<String, Arc<Class>>,
    overlays: BTreeMap<String, HashSet<(String, String)>>,
    size: usize,
}
impl Classes {
    pub fn insert(&mut self, bytes: &[u8]) -> Result<String> {
        if self.loaded.len() >= 4096 || self.size + bytes.len() > 16 * 1024 * 1024 {
            return Err("class pool limit".into());
        }
        let cl = Class::load(bytes)?;
        let name = cl.file.name.clone();
        if self.loaded.contains_key(&name) {
            return Err("duplicate class".into());
        }
        self.loaded.insert(name.clone(), Arc::new(cl));
        self.size += bytes.len();
        Ok(name)
    }
    pub fn uses_service_loader(&self) -> bool {
        self.loaded.values().any(|c| {
            c.file
                .constants
                .iter()
                .any(|k| matches!(k, Constant::Utf8(s) if s == "java/util/ServiceLoader"))
        })
    }
    /// Provider names are internal names, scoped to this admitted class pool.
    pub fn register_service(&mut self, service: &str, provider: &str) -> Result<()> {
        let cl = self
            .loaded
            .get(provider)
            .ok_or("unavailable service provider")?;
        if service.len() > 512
            || provider.len() > 512
            || service == provider
            || !self.contains(service)
            || !self.is_a(provider, service)
            || cl.info.access & 0x601 != 1
            || !cl.file.methods.iter().any(|m| {
                m.name == "<init>" && m.descriptor == "()V" && m.access & 9 == 1 && m.code.is_some()
            })
        {
            return Err("invalid service provider".into());
        }
        if self.services.len() >= 256 && !self.services.contains_key(service) {
            return Err("service limit".into());
        }
        let providers = self.services.entry(service.to_owned()).or_default();
        if !providers.iter().any(|v| v == provider) {
            if providers.len() >= 64 {
                return Err("provider limit".into());
            }
            providers.push(provider.to_owned());
        }
        Ok(())
    }
    pub fn len(&self) -> usize {
        self.loaded.len()
    }
    pub fn is_empty(&self) -> bool {
        self.loaded.is_empty()
    }
    pub fn contains(&self, name: &str) -> bool {
        self.loaded.contains_key(name)
    }
    pub fn set_overlay_methods(&mut self, class: &str, methods: Vec<(String, String)>) {
        self.overlays
            .insert(class.to_owned(), methods.into_iter().collect());
    }
    pub fn is_overlay_unmodified(&self, class: &str, name: &str, desc: &str) -> bool {
        self.overlays
            .get(class)
            .is_some_and(|methods| !methods.contains(&(name.to_owned(), desc.to_owned())))
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.loaded.keys().map(String::as_str)
    }
    pub fn file(&self, name: &str) -> Option<&ClassFile> {
        Some(&self.loaded.get(name)?.file)
    }
    pub fn class_annotations(&self, name: &str) -> Option<&[cf::Annotation]> {
        Some(self.loaded.get(name)?.annotations().class.as_slice())
    }
    pub fn class_signature(&self, name: &str) -> Option<&str> {
        self.loaded.get(name)?.class_signature()
    }
    pub fn field_index(&self, name: &str, field: &str) -> Option<usize> {
        self.loaded
            .get(name)?
            .file
            .fields
            .iter()
            .position(|f| f.name == field)
    }
    pub fn method_index(&self, name: &str, method: &str, desc: &str) -> Option<usize> {
        self.loaded
            .get(name)?
            .file
            .methods
            .iter()
            .position(|m| m.name == method && m.descriptor == desc)
    }
    pub fn field_annotations(&self, name: &str, index: usize) -> Option<&[cf::Annotation]> {
        Some(
            self.loaded
                .get(name)?
                .annotations()
                .fields
                .get(&index)?
                .as_slice(),
        )
    }
    pub fn field_signature(&self, name: &str, index: usize) -> Option<&str> {
        self.loaded.get(name)?.field_signature(index)
    }
    pub fn method_annotations(&self, name: &str, index: usize) -> Option<&[cf::Annotation]> {
        Some(
            self.loaded
                .get(name)?
                .annotations()
                .methods
                .get(&index)?
                .as_slice(),
        )
    }
    pub fn method_signature(&self, name: &str, index: usize) -> Option<&str> {
        self.loaded.get(name)?.method_signature(index)
    }
    pub fn class_access(&self, name: &str) -> Option<u16> {
        let file = &self.loaded.get(name)?.file;
        Some(file.inner_access.unwrap_or(file.access))
    }
    pub fn enclosing_class(&self, name: &str) -> Option<&str> {
        self.loaded.get(name)?.file.enclosing_class.as_deref()
    }
    pub fn interfaces(&self, name: &str) -> Option<&[String]> {
        Some(self.loaded.get(name)?.interfaces())
    }
    pub fn methods(&self, owner: &str) -> impl Iterator<Item = Method> + '_ {
        self.loaded.get(owner).into_iter().flat_map(|cl| {
            cl.file
                .methods
                .iter()
                .map(|m| Method::new(&cl.file.name, &m.name, &m.descriptor))
        })
    }
    /// Isolated static registration helpers reachable from the straight
    /// line prefix of a Fabric entrypoint. Never speculate through a branch
    /// or exception handler when extracting declarations.
    pub fn direct_initializers(&self, m: &Method) -> Result<Vec<Method>> {
        self.remaining_initializers(m, None)
    }
    pub fn remaining_initializers(&self, m: &Method, after: Option<usize>) -> Result<Vec<Method>> {
        let cl = self.loaded.get(&m.owner).ok_or("missing owner")?;
        let body = cl.body(cl.index(m).ok_or("missing method")?)?;
        let mut calls = Vec::new();
        for (i, op) in body.ops.iter().enumerate() {
            if matches!(op.code,0x99..=0xb1|0xbf|0xc6..=0xc8)
                || body.handlers.iter().any(|(lo, _, _, _)| *lo <= i)
            {
                break;
            }
            if op.code == 0xb8 && after.is_none_or(|pc| i > pc) {
                let target = cl.reference(op.arg as usize)?;
                if target.desc == "()V" && self.contains(&target.owner) && !calls.contains(target) {
                    calls.push(target.clone());
                    if calls.len() >= 64 {
                        break;
                    }
                }
            }
        }
        Ok(calls)
    }
    pub fn calls(&self, m: &Method) -> Result<Vec<Method>> {
        let cl = self.loaded.get(&m.owner).ok_or("missing owner")?;
        let body = cl.body(cl.index(m).ok_or("missing method")?)?;
        body.ops
            .iter()
            .filter(|op| matches!(op.code, 0xb6..=0xb9))
            .map(|op| cl.reference(op.arg as usize).cloned())
            .collect()
    }
    pub fn is_a(&self, name: &str, parent: &str) -> bool {
        self.is_a_with(name, parent, |_, _| false)
    }
    pub(super) fn is_a_with(
        &self,
        name: &str,
        parent: &str,
        external: impl Fn(&str, &str) -> bool,
    ) -> bool {
        if parent == "java/lang/Object" || name == parent {
            return true;
        }
        let mut queue = vec![name];
        let mut seen = std::collections::HashSet::new();
        while let Some(n) = queue.pop() {
            if n == parent || external(n, parent) {
                return true;
            }
            if seen.len() >= 128 || !seen.insert(n) {
                continue;
            }
            if let Some(cl) = self.loaded.get(n) {
                queue.push(cl.file.super_name.as_str());
                queue.extend(cl.interfaces.iter().map(String::as_str));
            }
        }
        false
    }
}
