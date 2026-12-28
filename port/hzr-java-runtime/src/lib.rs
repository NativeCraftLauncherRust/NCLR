//! An interpreter for bounded mod callbacks, without JNI, OS access, code
//! generation or a dynamic linker. The embedding supplies typed native calls.
#![forbid(unsafe_code)]
mod class;
mod execute;
mod extras;
mod fs;
mod ir;
mod locale_names;
mod math;
mod nio;
mod regex;
mod standard;
pub mod timezone;
mod timezone_names;
mod timezone_windows;
mod vm;
mod zip;
pub use class::{Classes, Method, Signature};
pub use fs::VirtualFs;
pub use hzr_bytecode::classfile::{Annotation, AnnotationValue, Annotations};
pub use hzr_bytecode::mixin;
pub use vm::{Bindings, Lambda, Limits, Object, Value, Vm, java_double_string, java_float_string};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone)]
pub struct Error {
    message: String,
    pub exception: Option<Value>,
    trace: Vec<(Method, usize)>,
}
impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exception: None,
            trace: Vec::new(),
        }
    }
    pub fn thrown(value: Value, class: &str) -> Self {
        Self {
            message: class.into(),
            exception: Some(value),
            trace: Vec::new(),
        }
    }
    pub fn stopped_at(&self, method: &Method) -> Option<usize> {
        self.trace
            .iter()
            .rev()
            .find(|(m, _)| m == method)
            .map(|(_, pc)| *pc)
    }
    fn at(mut self, method: &Method, pc: usize) -> Self {
        if self.trace.len() < 14 {
            self.trace.push((method.clone(), pc));
        }
        self
    }
}
impl From<&str> for Error {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}
impl std::error::Error for Error {}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)?;
        for (method, pc) in &self.trace {
            write!(f, " <- {}.{}@{pc}", method.owner, method.name)?;
        }
        Ok(())
    }
}
