use hzr_bytecode::mixin::{
    Annotation, AnnotationValue, Attribute, ClassFile, Code, MixinConfig, ReferenceMap, transform,
};
use hzr_java_runtime::{Bindings, Classes, Limits, Method, Value::*, Vm};
use std::collections::BTreeMap;

const MIXIN: &str = "org/spongepowered/asm/mixin/Mixin";
const SHADOW: &str = "org/spongepowered/asm/mixin/Shadow";
const ACCESSOR: &str = "org/spongepowered/asm/mixin/gen/Accessor";
const INVOKER: &str = "org/spongepowered/asm/mixin/gen/Invoker";
const INJECT: &str = "org/spongepowered/asm/mixin/injection/Inject";
const REDIRECT: &str = "org/spongepowered/asm/mixin/injection/Redirect";
const OVERWRITE: &str = "org/spongepowered/asm/mixin/Overwrite";
const FINAL: &str = "org/spongepowered/asm/mixin/Final";
const PSEUDO: &str = "org/spongepowered/asm/mixin/Pseudo";
const IMPLEMENTS: &str = "org/spongepowered/asm/mixin/Implements";
const INTERFACE: &str = "org/spongepowered/asm/mixin/Interface";
const AT: &str = "org/spongepowered/asm/mixin/injection/At";
const CALLBACK_INFO: &str = "org/spongepowered/asm/mixin/injection/callback/CallbackInfo";
const CALLBACK_RETURNABLE: &str =
    "org/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable";

fn code(bytes: &[u8], max_stack: u16, max_locals: u16) -> Code {
    Code {
        max_stack,
        max_locals,
        code: bytes.to_vec(),
        handlers: Vec::new(),
        attributes: Vec::new(),
    }
}

fn u2(value: u16) -> [u8; 2] {
    value.to_be_bytes()
}

fn build_target() -> ClassFile {
    let mut target = ClassFile::new("test/Target", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "value", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    let value_field = target.fieldref("test/Target", "value", "I").unwrap();
    target.add_method(
        0x0001,
        "get",
        "()I",
        Some(code(&[0x2a, 0xb4, u2(value_field)[0], u2(value_field)[1], 0xac], 1, 1)),
    );
    target.add_method(
        0x0001,
        "set",
        "(I)V",
        Some(code(&[0x2a, 0x1b, 0xb5, u2(value_field)[0], u2(value_field)[1], 0xb1], 2, 2)),
    );
    target.add_method(0x0001, "helper", "()I", Some(code(&[0x10, 7, 0xac], 1, 1)));
    let helper = target.methodref("test/Target", "helper", "()I", false).unwrap();
    target.add_method(
        0x0001,
        "run",
        "()I",
        Some(code(&[0x2a, 0xb6, u2(helper)[0], u2(helper)[1], 0xac], 1, 1)),
    );
    target.add_method(
        0x0001,
        "chain",
        "()I",
        Some(code(&[0x2a, 0xb6, u2(helper)[0], u2(helper)[1], 0x04, 0x60, 0xac], 2, 1)),
    );
    target.add_method(
        0x0001,
        "tail",
        "()I",
        Some(code(&[0x2a, 0xb6, u2(helper)[0], u2(helper)[1], 0xac], 1, 1)),
    );
    target.add_method(
        0x0001,
        "branchy",
        "(I)I",
        Some(code(&[0x1b, 0x99, 0x00, 0x06, 0x10, 0x01, 0xac, 0x10, 0x02, 0xac], 1, 2)),
    );
    target.add_method(0x0001, "ping", "()V", Some(code(&[0xb1], 0, 1)));
    target.add_method(0x0001, "sum", "(II)I", Some(code(&[0x1b, 0x1c, 0x60, 0xac], 2, 3)));
    let static_helper = target
        .methodref("test/Target", "staticHelper", "()I", false)
        .unwrap();
    target.add_method(
        0x0009,
        "callStatic",
        "()I",
        Some(code(&[0xb8, u2(static_helper)[0], u2(static_helper)[1], 0xac], 1, 0)),
    );
    target.add_method(0x0009, "staticHelper", "()I", Some(code(&[0x10, 3, 0xac], 1, 0)));
    target
}

fn build_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/TargetMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/Target;".into())]),
            ),
        )
        .unwrap();
    mixin.add_field(0x0002, "value", "I");
    mixin
        .annotate_field("value", "I", Annotation::new(SHADOW))
        .unwrap();
    mixin.add_method(0x0401, "getValue", "()I", None);
    mixin
        .annotate_method(
            "getValue",
            "()I",
            Annotation::new(ACCESSOR).value("value", AnnotationValue::String("value".into())),
        )
        .unwrap();
    mixin.add_method(0x0401, "setValue", "(I)V", None);
    mixin
        .annotate_method(
            "setValue",
            "(I)V",
            Annotation::new(ACCESSOR).value("value", AnnotationValue::String("value".into())),
        )
        .unwrap();
    mixin.add_method(0x0401, "callHelper", "()I", None);
    mixin
        .annotate_method(
            "callHelper",
            "()I",
            Annotation::new(INVOKER).value("value", AnnotationValue::String("helper".into())),
        )
        .unwrap();
    mixin.add_method(0x0401, "helper", "()I", None);
    mixin
        .annotate_method("helper", "()I", Annotation::new(SHADOW))
        .unwrap();
    let shadow_helper = mixin
        .methodref("test/TargetMixin", "helper", "()I", false)
        .unwrap();
    mixin.add_method(
        0x0002,
        "useShadow",
        "()I",
        Some(code(&[0x2a, 0xb6, u2(shadow_helper)[0], u2(shadow_helper)[1], 0xac], 1, 1)),
    );
    let mixin_value = mixin.fieldref("test/TargetMixin", "value", "I").unwrap();
    let on_ping_desc = "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfo;)V";
    mixin.add_method(
        0x0002,
        "onPing",
        on_ping_desc,
        Some(code(&[0x2a, 0x04, 0xb5, u2(mixin_value)[0], u2(mixin_value)[1], 0xb1], 2, 2)),
    );
    mixin
        .annotate_method(
            "onPing",
            on_ping_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("ping".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        Annotation::new(AT).value("value", AnnotationValue::String("HEAD".into())),
                    ),
                ),
        )
        .unwrap();
    let integer_value_of = mixin
        .methodref("java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;", false)
        .unwrap();
    let set_return = mixin
        .methodref(
            CALLBACK_RETURNABLE,
            "setReturnValue",
            "(Ljava/lang/Object;)V",
            false,
        )
        .unwrap();
    let cancel = mixin
        .methodref(CALLBACK_RETURNABLE, "cancel", "()V", false)
        .unwrap();
    let on_sum_desc = "(IILorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    let mut on_sum = vec![0x2d, 0x1b, 0x1c, 0x60, 0x04, 0x60, 0xb8];
    on_sum.extend_from_slice(&u2(integer_value_of));
    on_sum.push(0xb6);
    on_sum.extend_from_slice(&u2(set_return));
    on_sum.push(0x2d);
    on_sum.push(0xb6);
    on_sum.extend_from_slice(&u2(cancel));
    on_sum.push(0xb1);
    mixin.add_method(0x0002, "onSum", on_sum_desc, Some(code(&on_sum, 4, 4)));
    mixin
        .annotate_method(
            "onSum",
            on_sum_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("sum".into()))
                .value("cancellable", AnnotationValue::Boolean(true))
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        Annotation::new(AT)
                            .value("value", AnnotationValue::String("RETURN".into())),
                    ),
                ),
        )
        .unwrap();
    let callback_cancel = mixin
        .methodref(CALLBACK_RETURNABLE, "cancel", "()V", false)
        .unwrap();
    let on_chain_desc =
        "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    let mut on_chain = vec![0x2b, 0xb6];
    on_chain.extend_from_slice(&u2(callback_cancel));
    on_chain.push(0xb1);
    mixin.add_method(0x0002, "onChain", on_chain_desc, Some(code(&on_chain, 1, 2)));
    mixin
        .annotate_method(
            "onChain",
            on_chain_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("chain".into()))
                .value("cancellable", AnnotationValue::Boolean(true))
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        Annotation::new(AT)
                            .value("value", AnnotationValue::String("INVOKE".into()))
                            .value(
                                "target",
                                AnnotationValue::String("Ltest/Target;helper()I".into()),
                            ),
                    ),
                ),
        )
        .unwrap();
    let on_tail_desc =
        "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    let mut on_tail = vec![0x2b, 0x10, 77, 0xb8];
    on_tail.extend_from_slice(&u2(integer_value_of));
    on_tail.push(0xb6);
    on_tail.extend_from_slice(&u2(set_return));
    on_tail.push(0x2b);
    on_tail.push(0xb6);
    on_tail.extend_from_slice(&u2(cancel));
    on_tail.push(0xb1);
    mixin.add_method(0x0002, "onTail", on_tail_desc, Some(code(&on_tail, 3, 2)));
    mixin
        .annotate_method(
            "onTail",
            on_tail_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("tail".into()))
                .value("cancellable", AnnotationValue::Boolean(true))
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        Annotation::new(AT)
                            .value("value", AnnotationValue::String("TAIL".into())),
                    ),
                ),
        )
        .unwrap();
    let on_branchy_desc =
        "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    mixin.add_method(0x0002, "onBranchy", on_branchy_desc, Some(code(&[0xb1], 0, 2)));
    mixin
        .annotate_method(
            "onBranchy",
            on_branchy_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("branchy".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        Annotation::new(AT)
                            .value("value", AnnotationValue::String("HEAD".into())),
                    ),
                ),
        )
        .unwrap();
    let redirect_desc = "(Ltest/Target;)I";
    mixin.add_method(
        0x0002,
        "redirectHelper",
        redirect_desc,
        Some(code(&[0x10, 42, 0xac], 1, 2)),
    );
    mixin
        .annotate_method(
            "redirectHelper",
            redirect_desc,
            Annotation::new(REDIRECT)
                .value("method", AnnotationValue::String("run".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        Annotation::new(AT)
                            .value("value", AnnotationValue::String("INVOKE".into()))
                            .value(
                                "target",
                                AnnotationValue::String("Ltest/Target;helper()I".into()),
                            ),
                    ),
                ),
        )
        .unwrap();
    mixin.add_method(0x000a, "redirectStatic", "()I", Some(code(&[0x10, 99, 0xac], 1, 0)));
    mixin
        .annotate_method(
            "redirectStatic",
            "()I",
            Annotation::new(REDIRECT)
                .value("method", AnnotationValue::String("callStatic".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        Annotation::new(AT)
                            .value("value", AnnotationValue::String("INVOKE".into()))
                            .value(
                                "target",
                                AnnotationValue::String("Ltest/Target;staticHelper()I".into()),
                            ),
                    ),
                ),
        )
        .unwrap();
    mixin
}

struct Host;

impl Bindings for Host {
    fn call(
        &mut self,
        vm: &mut Vm,
        m: &Method,
        receiver: Option<hzr_java_runtime::Value>,
        args: &[hzr_java_runtime::Value],
    ) -> hzr_java_runtime::Result<Option<hzr_java_runtime::Value>> {
        let owner = m.owner.as_str();
        let o = receiver.unwrap_or(Null);
        match (owner, m.name.as_str(), args) {
            (CALLBACK_INFO | CALLBACK_RETURNABLE, "<init>", [_, _]) => {
                vm.set(o, "cancelled", I(0))?;
                vm.set(o, "returnValue", Null)?;
                Ok(Some(Void))
            }
            (CALLBACK_RETURNABLE, "<init>", [_, _, value]) => {
                vm.set(o, "cancelled", I(0))?;
                vm.set(o, "returnValue", *value)?;
                Ok(Some(Void))
            }
            (CALLBACK_INFO | CALLBACK_RETURNABLE, "cancel", []) => {
                vm.set(o, "cancelled", I(1))?;
                Ok(Some(Void))
            }
            (CALLBACK_INFO | CALLBACK_RETURNABLE, "isCancelled", []) => {
                let cancelled = vm.obj(o)?.get("cancelled").map_or(0, |v| v.int().unwrap_or(0));
                Ok(Some(I(cancelled)))
            }
            (CALLBACK_RETURNABLE, "setReturnValue", [value]) => {
                vm.set(o, "cancelled", I(1))?;
                vm.set(o, "returnValue", *value)?;
                Ok(Some(Void))
            }
            (CALLBACK_RETURNABLE, "getReturnValue", []) => {
                Ok(Some(vm.obj(o)?.get("returnValue").unwrap_or(Null)))
            }
            ("test/OverlayTarget", "hostOnly", []) => Ok(Some(I(99))),
            _ => Ok(None),
        }
    }
}

#[test]
fn transformed_mixin_methods_execute() {
    let mut classes = BTreeMap::new();
    classes.insert("test/Target".into(), build_target().to_bytes().unwrap());
    classes.insert("test/TargetMixin".into(), build_mixin().to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/TargetMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
    
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);

    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/Target", "()V", &[]).unwrap();
    vm.call(
        &mut host,
        obj,
        &Method::new("test/Target", "setValue", "(I)V"),
        &[I(5)],
    )
    .unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Target", "getValue", "()I"), &[])
            .unwrap(),
        I(5)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Target", "callHelper", "()I"), &[])
            .unwrap(),
        I(7)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/Target", "nclr$mixin$TargetMixin$useShadow", "()I"),
            &[]
        )
        .unwrap(),
        I(7)
    );
    vm.call(&mut host, obj, &Method::new("test/Target", "ping", "()V"), &[])
        .unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Target", "getValue", "()I"), &[])
            .unwrap(),
        I(1)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/Target", "sum", "(II)I"),
            &[I(2), I(3)]
        )
        .unwrap(),
        I(6)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Target", "branchy", "(I)I"), &[I(1)])
            .unwrap(),
        I(1)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Target", "branchy", "(I)I"), &[I(0)])
            .unwrap(),
        I(2)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Target", "chain", "()I"), &[])
            .unwrap(),
        I(0)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Target", "tail", "()I"), &[])
            .unwrap(),
        I(77)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Target", "run", "()I"), &[])
            .unwrap(),
        I(42)
    );
    assert_eq!(
        vm.call_static(
            &mut host,
            &Method::new("test/Target", "callStatic", "()I"),
            &[]
        )
        .unwrap(),
        I(99)
    );
}

fn add_lvt(
    class: &mut ClassFile,
    method_name: &str,
    descriptor: &str,
    entries: &[(&str, &str, u16, u16, u16)],
) {
    let mut data = Vec::new();
    data.extend_from_slice(&(entries.len() as u16).to_be_bytes());
    for (name, desc, slot, start, length) in entries {
        let name_index = class.utf8_index(name).unwrap();
        let desc_index = class.utf8_index(desc).unwrap();
        data.extend_from_slice(&start.to_be_bytes());
        data.extend_from_slice(&length.to_be_bytes());
        data.extend_from_slice(&name_index.to_be_bytes());
        data.extend_from_slice(&desc_index.to_be_bytes());
        data.extend_from_slice(&slot.to_be_bytes());
    }
    let method = class
        .methods
        .iter_mut()
        .find(|m| m.name == method_name && m.descriptor == descriptor)
        .unwrap();
    method
        .code
        .as_mut()
        .unwrap()
        .attributes
        .push(hzr_bytecode::mixin::Attribute {
            name: "LocalVariableTable".into(),
            data,
        });
}

fn at(value: &str, target: Option<&str>) -> Annotation {
    let mut annotation = Annotation::new(AT).value("value", AnnotationValue::String(value.into()));
    if let Some(target) = target {
        annotation = annotation.value("target", AnnotationValue::String(target.into()));
    }
    annotation
}

fn build_modify_target() -> ClassFile {
    let mut target = ClassFile::new("test/ModifyTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "value", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    target.add_method(0x0001, "overwriteMe", "()I", Some(code(&[0x04, 0xac], 1, 1)));
    target.add_method(0x0001, "addOne", "(I)I", Some(code(&[0x1b, 0xac], 1, 2)));
    target.add_method(
        0x0001,
        "localStore",
        "()I",
        Some(code(&[0x10, 5, 0x3c, 0x1b, 0xac], 1, 2)),
    );
    add_lvt(&mut target, "localStore", "()I", &[("x", "I", 1, 2, 3)]);
    target.add_method(0x0001, "ret", "()I", Some(code(&[0x10, 7, 0xac], 1, 1)));
    let helper = target
        .methodref("test/ModifyTarget", "helper", "()I", false)
        .unwrap();
    target.add_method(
        0x0001,
        "expr",
        "()I",
        Some(code(&[0x2a, 0xb6, u2(helper)[0], u2(helper)[1], 0xac], 1, 1)),
    );
    target.add_method(0x0001, "helper", "()I", Some(code(&[0x07, 0xac], 1, 1)));
    target.add_field(0x0009, "CONST", "I");
    let const_field = target
        .fieldref("test/ModifyTarget", "CONST", "I")
        .unwrap();
    target.add_method(
        0x0009,
        "fieldExpr",
        "()I",
        Some(code(&[0xb2, u2(const_field)[0], u2(const_field)[1], 0xac], 1, 0)),
    );
    target.add_method(
        0x0008,
        "<clinit>",
        "()V",
        Some(code(&[0x10, 9, 0xb3, u2(const_field)[0], u2(const_field)[1], 0xb1], 1, 0)),
    );
    target
}

fn build_modify_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/ModifyMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/ModifyTarget;".into())]),
            ),
        )
        .unwrap();
    mixin.add_method(0x0002, "overwriteMe", "()I", Some(code(&[0x10, 100, 0xac], 1, 1)));
    mixin
        .annotate_method("overwriteMe", "()I", Annotation::new("org/spongepowered/asm/mixin/Overwrite"))
        .unwrap();
    mixin.add_method(0x0002, "modifyAdd", "(I)I", Some(code(&[0x1b, 0x04, 0x60, 0xac], 2, 2)));
    mixin
        .annotate_method(
            "modifyAdd",
            "(I)I",
            Annotation::new("org/spongepowered/asm/mixin/injection/ModifyVariable")
                .value("method", AnnotationValue::String("addOne".into()))
                .value("at", AnnotationValue::Annotation(at("HEAD", None)))
                .value("argsOnly", AnnotationValue::Boolean(true)),
        )
        .unwrap();
    mixin.add_method(0x0002, "doubleLocal", "(I)I", Some(code(&[0x1b, 0x05, 0x68, 0xac], 2, 2)));
    mixin
        .annotate_method(
            "doubleLocal",
            "(I)I",
            Annotation::new("org/spongepowered/asm/mixin/injection/ModifyVariable")
                .value("method", AnnotationValue::String("localStore".into()))
                .value("at", AnnotationValue::Annotation(at("STORE", None)))
                .value("ordinal", AnnotationValue::Int(0)),
        )
        .unwrap();
    mixin.add_method(0x0002, "incReturn", "(I)I", Some(code(&[0x1b, 0x04, 0x60, 0xac], 2, 2)));
    mixin
        .annotate_method(
            "incReturn",
            "(I)I",
            Annotation::new("com/llamalad7/mixinextras/injector/ModifyReturnValue")
                .value("method", AnnotationValue::String("ret".into()))
                .value("at", AnnotationValue::Annotation(at("RETURN", None))),
        )
        .unwrap();
    mixin.add_method(0x0002, "doubleExpr", "(I)I", Some(code(&[0x1b, 0x05, 0x68, 0xac], 2, 2)));
    mixin
        .annotate_method(
            "doubleExpr",
            "(I)I",
            Annotation::new("com/llamalad7/mixinextras/injector/ModifyExpressionValue")
                .value("method", AnnotationValue::String("expr".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at(
                        "INVOKE",
                        Some("Ltest/ModifyTarget;helper()I"),
                    )),
                ),
        )
        .unwrap();
    mixin.add_method(0x000a, "incField", "(I)I", Some(code(&[0x1a, 0x04, 0x60, 0xac], 2, 1)));
    mixin
        .annotate_method(
            "incField",
            "(I)I",
            Annotation::new("com/llamalad7/mixinextras/injector/ModifyExpressionValue")
                .value("method", AnnotationValue::String("fieldExpr".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at(
                        "FIELD",
                        Some("Ltest/ModifyTarget;CONST:I"),
                    )),
                ),
        )
        .unwrap();
    mixin.add_field(0x000a, "extra", "I");
    let extra_field = mixin.fieldref("test/ModifyMixin", "extra", "I").unwrap();
    mixin.add_method(
        0x0008,
        "<clinit>",
        "()V",
        Some(code(&[0x10, 42, 0xb3, u2(extra_field)[0], u2(extra_field)[1], 0xb1], 1, 0)),
    );
    mixin.add_method(
        0x0002,
        "getExtra",
        "()I",
        Some(code(&[0xb2, u2(extra_field)[0], u2(extra_field)[1], 0xac], 1, 1)),
    );
    mixin
}

#[test]
fn overwrite_modify_variable_return_expression_and_clinit_execute() {
    let mut classes = BTreeMap::new();
    classes.insert("test/ModifyTarget".into(), build_modify_target().to_bytes().unwrap());
    classes.insert("test/ModifyMixin".into(), build_modify_mixin().to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/ModifyMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
    
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/ModifyTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ModifyTarget", "overwriteMe", "()I"), &[])
            .unwrap(),
        I(100)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ModifyTarget", "addOne", "(I)I"), &[I(1)])
            .unwrap(),
        I(2)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ModifyTarget", "localStore", "()I"), &[])
            .unwrap(),
        I(10)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ModifyTarget", "ret", "()I"), &[])
            .unwrap(),
        I(8)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ModifyTarget", "expr", "()I"), &[])
            .unwrap(),
        I(8)
    );
    assert_eq!(
        vm.call_static(&mut host, &Method::new("test/ModifyTarget", "fieldExpr", "()I"), &[])
            .unwrap(),
        I(10)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/ModifyTarget", "nclr$mixin$ModifyMixin$getExtra", "()I"),
            &[]
        )
        .unwrap(),
        I(42)
    );
}

fn encode_annotation_value(
    class: &mut ClassFile,
    out: &mut Vec<u8>,
    value: &AnnotationValue,
) {
    match value {
        AnnotationValue::String(text) => {
            out.push(b's');
            let index = class.utf8_index(text).unwrap();
            out.extend_from_slice(&index.to_be_bytes());
        }
        AnnotationValue::Class(desc) => {
            out.push(b'c');
            let index = class.utf8_index(desc).unwrap();
            out.extend_from_slice(&index.to_be_bytes());
        }
        AnnotationValue::Enum(kind, name) => {
            out.push(b'e');
            let kind_index = class.utf8_index(&format!("L{kind};")).unwrap();
            let name_index = class.utf8_index(name).unwrap();
            out.extend_from_slice(&kind_index.to_be_bytes());
            out.extend_from_slice(&name_index.to_be_bytes());
        }
        AnnotationValue::Int(value) => {
            out.push(b'I');
            let index = class.integer(*value).unwrap();
            out.extend_from_slice(&index.to_be_bytes());
        }
        AnnotationValue::Long(value) => {
            out.push(b'J');
            let index = class.long(*value).unwrap();
            out.extend_from_slice(&index.to_be_bytes());
        }
        AnnotationValue::Float(value) => {
            out.push(b'F');
            let index = class.float(*value).unwrap();
            out.extend_from_slice(&index.to_be_bytes());
        }
        AnnotationValue::Double(value) => {
            out.push(b'D');
            let index = class.double(*value).unwrap();
            out.extend_from_slice(&index.to_be_bytes());
        }
        AnnotationValue::Boolean(value) => {
            out.push(b'Z');
            let index = class.integer(i32::from(*value)).unwrap();
            out.extend_from_slice(&index.to_be_bytes());
        }
        AnnotationValue::Array(values) => {
            out.push(b'[');
            out.extend_from_slice(&(values.len() as u16).to_be_bytes());
            for value in values {
                encode_annotation_value(class, out, value);
            }
        }
        AnnotationValue::Annotation(annotation) => {
            out.push(b'@');
            encode_annotation(class, out, annotation);
        }
    }
}

fn encode_annotation(class: &mut ClassFile, out: &mut Vec<u8>, annotation: &Annotation) {
    let kind = class.utf8_index(&format!("L{};", annotation.kind)).unwrap();
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&(annotation.values.len() as u16).to_be_bytes());
    for (key, value) in &annotation.values {
        let key_index = class.utf8_index(key).unwrap();
        out.extend_from_slice(&key_index.to_be_bytes());
        encode_annotation_value(class, out, value);
    }
}

fn add_param_annotation(
    class: &mut ClassFile,
    method_name: &str,
    descriptor: &str,
    param_index: usize,
    annotation: &Annotation,
) {
    let count = parse_param_count(descriptor);
    let mut data = Vec::new();
    data.push(count as u8);
    for index in 0..count {
        if index == param_index {
            data.extend_from_slice(&1u16.to_be_bytes());
            encode_annotation(class, &mut data, annotation);
        } else {
            data.extend_from_slice(&0u16.to_be_bytes());
        }
    }
    let method = class
        .methods
        .iter_mut()
        .find(|m| m.name == method_name && m.descriptor == descriptor)
        .unwrap();
    method.attributes.push(hzr_bytecode::mixin::Attribute {
        name: "RuntimeInvisibleParameterAnnotations".into(),
        data,
    });
}

fn parse_param_count(descriptor: &str) -> usize {
    let mut rest = descriptor.strip_prefix('(').unwrap();
    let mut count = 0;
    while !rest.starts_with(')') {
        count += 1;
        while rest.starts_with('[') {
            rest = &rest[1..];
        }
        if rest.starts_with('L') {
            rest = &rest[rest.find(';').unwrap() + 1..];
        } else {
            rest = &rest[1..];
        }
    }
    count
}

fn build_extra_target() -> ClassFile {
    let mut target = ClassFile::new("test/ExtraTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "value", "I");
    target.add_field(0x0002, "hits", "I");
    target.add_field(0x0009, "CONST", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let value_field = target.fieldref("test/ExtraTarget", "value", "I").unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "(I)V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x1b,
                0xb5,
                u2(value_field)[0],
                u2(value_field)[1],
                0xb1,
            ],
            2,
            2,
        )),
    );
    let helper = target
        .methodref("test/ExtraTarget", "helper", "()I", false)
        .unwrap();
    target.add_method(0x0001, "helper", "()I", Some(code(&[0x07, 0xac], 1, 1)));
    target.add_method(
        0x0001,
        "wrapOp",
        "()I",
        Some(code(&[0x2a, 0xb6, u2(helper)[0], u2(helper)[1], 0xac], 1, 1)),
    );
    target.add_method(0x0001, "wrapped", "()I", Some(code(&[0x08, 0xac], 1, 1)));
    let static_sum = target
        .methodref("test/ExtraTarget", "staticSum", "(II)I", false)
        .unwrap();
    target.add_method(
        0x0009,
        "staticSum",
        "(II)I",
        Some(code(&[0x1a, 0x1b, 0x60, 0xac], 2, 2)),
    );
    target.add_method(
        0x0001,
        "modifyArg",
        "()I",
        Some(code(
            &[
                0x05,
                0x06,
                0xb8,
                u2(static_sum)[0],
                u2(static_sum)[1],
                0xac,
            ],
            2,
            1,
        )),
    );
    let const_field = target
        .fieldref("test/ExtraTarget", "CONST", "I")
        .unwrap();
    target.add_method(
        0x0001,
        "fieldRedirect",
        "()I",
        Some(code(&[0xb2, u2(const_field)[0], u2(const_field)[1], 0xac], 1, 1)),
    );
    target.add_method(0x0001, "localCapture", "(II)I", Some(code(&[0x1b, 0xac], 1, 3)));
    target.add_method(0x0001, "overloaded", "(I)I", Some(code(&[0x1b, 0xac], 1, 2)));
    target.add_method(
        0x0001,
        "overloaded",
        "(II)I",
        Some(code(&[0x1b, 0x1c, 0x60, 0xac], 2, 3)),
    );
    target.add_method(
        0x0001,
        "getValue",
        "()I",
        Some(code(&[0x2a, 0xb4, u2(value_field)[0], u2(value_field)[1], 0xac], 1, 1)),
    );
    let hits_field = target.fieldref("test/ExtraTarget", "hits", "I").unwrap();
    target.add_method(
        0x0001,
        "getHits",
        "()I",
        Some(code(&[0x2a, 0xb4, u2(hits_field)[0], u2(hits_field)[1], 0xac], 1, 1)),
    );
    target.add_method(
        0x0008,
        "<clinit>",
        "()V",
        Some(code(&[0x10, 9, 0xb3, u2(const_field)[0], u2(const_field)[1], 0xb1], 1, 0)),
    );
    target
}

fn build_extra_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/ExtraMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/ExtraTarget;".into())]),
            ),
        )
        .unwrap();
    mixin.add_field(0x0002, "value", "I");
    mixin.annotate_field("value", "I", Annotation::new(SHADOW)).unwrap();
    mixin.add_field(0x0002, "hits", "I");
    mixin.annotate_field("hits", "I", Annotation::new(SHADOW)).unwrap();
    mixin.add_field(0x0002, "initialized", "I");
    mixin.add_field(0x001a, "constant", "I");
    let constant_index = mixin.integer(55).unwrap();
    mixin
        .fields
        .iter_mut()
        .find(|f| f.name == "constant")
        .unwrap()
        .attributes
        .push(hzr_bytecode::mixin::Attribute {
            name: "ConstantValue".into(),
            data: constant_index.to_be_bytes().to_vec(),
        });
    let object_init = mixin
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let mixin_initialized = mixin.fieldref("test/ExtraMixin", "initialized", "I").unwrap();
    let mixin_constant = mixin.fieldref("test/ExtraMixin", "constant", "I").unwrap();
    mixin.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x10,
                33,
                0xb5,
                u2(mixin_initialized)[0],
                u2(mixin_initialized)[1],
                0xb1,
            ],
            2,
            1,
        )),
    );
    mixin.add_method(
        0x0002,
        "getInitialized",
        "()I",
        Some(code(
            &[0x2a, 0xb4, u2(mixin_initialized)[0], u2(mixin_initialized)[1], 0xac],
            1,
            1,
        )),
    );
    mixin.add_method(
        0x000a,
        "getConstant",
        "()I",
        Some(code(
            &[0xb2, u2(mixin_constant)[0], u2(mixin_constant)[1], 0xac],
            1,
            0,
        )),
    );
    let mixin_value = mixin.fieldref("test/ExtraMixin", "value", "I").unwrap();
    let mixin_hits = mixin.fieldref("test/ExtraMixin", "hits", "I").unwrap();
    let operation_call = mixin
        .methodref(
            "com/llamalad7/mixinextras/injector/wrapoperation/Operation",
            "call",
            "([Ljava/lang/Object;)Ljava/lang/Object;",
            true,
        )
        .unwrap();
    let object_class = mixin.class("java/lang/Object").unwrap();
    let integer_class = mixin.class("java/lang/Integer").unwrap();
    let integer_value = mixin
        .methodref("java/lang/Integer", "intValue", "()I", false)
        .unwrap();
    let wrap_op_desc = "(Ltest/ExtraTarget;Lcom/llamalad7/mixinextras/injector/wrapoperation/Operation;)I";
    let mut wrap_op = vec![
        0x2c, // aload_2 operation
        0x04, // iconst_1
        0xbd, // anewarray
    ];
    wrap_op.extend_from_slice(&u2(object_class));
    wrap_op.extend_from_slice(&[
        0x59, // dup
        0x03, // iconst_0
        0x2b, // aload_1 receiver
        0x53, // aastore
        0xb9, // invokeinterface
    ]);
    wrap_op.extend_from_slice(&u2(operation_call));
    wrap_op.extend_from_slice(&[0x02, 0x00]); // count 2, 0
    wrap_op.extend_from_slice(&[0xc0]); // checkcast
    wrap_op.extend_from_slice(&u2(integer_class));
    wrap_op.extend_from_slice(&[0xb6]);
    wrap_op.extend_from_slice(&u2(integer_value));
    wrap_op.extend_from_slice(&[0x10, 10, 0x60, 0xac]);
    mixin.add_method(0x0002, "wrapHelper", wrap_op_desc, Some(code(&wrap_op, 5, 3)));
    mixin
        .annotate_method(
            "wrapHelper",
            wrap_op_desc,
            Annotation::new("com/llamalad7/mixinextras/injector/wrapoperation/WrapOperation")
                .value("method", AnnotationValue::String("wrapOp".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at("INVOKE", Some("Ltest/ExtraTarget;helper()I"))),
                ),
        )
        .unwrap();
    let wrap_method_desc =
        "(Lcom/llamalad7/mixinextras/injector/wrapoperation/Operation;)I";
    let mut wrap_method = vec![0x2b, 0x03, 0xbd];
    wrap_method.extend_from_slice(&u2(object_class));
    wrap_method.extend_from_slice(&[0xb9]);
    wrap_method.extend_from_slice(&u2(operation_call));
    wrap_method.extend_from_slice(&[0x02, 0x00, 0xc0]);
    wrap_method.extend_from_slice(&u2(integer_class));
    wrap_method.extend_from_slice(&[0xb6]);
    wrap_method.extend_from_slice(&u2(integer_value));
    wrap_method.extend_from_slice(&[0x10, 20, 0x60, 0xac]);
    mixin.add_method(0x0002, "wrapWrapped", wrap_method_desc, Some(code(&wrap_method, 2, 2)));
    mixin
        .annotate_method(
            "wrapWrapped",
            wrap_method_desc,
            Annotation::new("com/llamalad7/mixinextras/injector/wrapmethod/WrapMethod")
                .value("method", AnnotationValue::String("wrapped".into())),
        )
        .unwrap();
    mixin.add_method(0x000a, "modifyArg", "(I)I", Some(code(&[0x1a, 0x10, 10, 0x60, 0xac], 2, 1)));
    mixin
        .annotate_method(
            "modifyArg",
            "(I)I",
            Annotation::new("org/spongepowered/asm/mixin/injection/ModifyArg")
                .value("method", AnnotationValue::String("modifyArg".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at(
                        "INVOKE",
                        Some("Ltest/ExtraTarget;staticSum(II)I"),
                    )),
                )
                .value("index", AnnotationValue::Int(0)),
        )
        .unwrap();
    mixin.add_method(0x0002, "redirectField", "()I", Some(code(&[0x10, 77, 0xac], 1, 1)));
    mixin
        .annotate_method(
            "redirectField",
            "()I",
            Annotation::new(REDIRECT)
                .value("method", AnnotationValue::String("fieldRedirect".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at(
                        "FIELD",
                        Some("Ltest/ExtraTarget;CONST:I"),
                    )),
                ),
        )
        .unwrap();
    let on_init_desc =
        "(ILorg/spongepowered/asm/mixin/injection/callback/CallbackInfo;)V";
    let mut on_init = vec![0x2a, 0x1b, 0x10, 10, 0x60, 0xb5];
    on_init.extend_from_slice(&u2(mixin_value));
    on_init.push(0xb1);
    mixin.add_method(0x0002, "onInit", on_init_desc, Some(code(&on_init, 3, 3)));
    mixin
        .annotate_method(
            "onInit",
            on_init_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("<init>".into()))
                .value("at", AnnotationValue::Annotation(at("RETURN", None))),
        )
        .unwrap();
    let local_capture_desc = "(II)I";
    mixin.add_method(
        0x0002,
        "localCapture",
        local_capture_desc,
        Some(code(&[0x1b, 0x1c, 0x60, 0xac], 2, 3)),
    );
    mixin
        .annotate_method(
            "localCapture",
            local_capture_desc,
            Annotation::new("org/spongepowered/asm/mixin/injection/ModifyVariable")
                .value("method", AnnotationValue::String("localCapture".into()))
                .value("at", AnnotationValue::Annotation(at("HEAD", None)))
                .value("argsOnly", AnnotationValue::Boolean(true))
                .value("ordinal", AnnotationValue::Int(0)),
        )
        .unwrap();
    add_param_annotation(
        &mut mixin,
        "localCapture",
        local_capture_desc,
        1,
        &Annotation::new("com/llamalad7/mixinextras/sugar/Local")
            .value("argsOnly", AnnotationValue::Boolean(true))
            .value("ordinal", AnnotationValue::Int(1)),
    );
    let count_desc =
        "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    let mut count = vec![0x2a, 0x59, 0xb4];
    count.extend_from_slice(&u2(mixin_hits));
    count.extend_from_slice(&[0x04, 0x60, 0xb5]);
    count.extend_from_slice(&u2(mixin_hits));
    count.push(0xb1);
    mixin.add_method(0x0002, "countOverload", count_desc, Some(code(&count, 3, 2)));
    mixin
        .annotate_method(
            "countOverload",
            count_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("Ltest/ExtraTarget;overloaded*".into()))
                .value("at", AnnotationValue::Annotation(at("HEAD", None))),
        )
        .unwrap();
    mixin
}

#[test]
fn mixinextras_wrap_modify_arg_redirect_constructor_local_and_selectors_execute() {
    let mut classes = BTreeMap::new();
    classes.insert("test/ExtraTarget".into(), build_extra_target().to_bytes().unwrap());
    classes.insert("test/ExtraMixin".into(), build_extra_mixin().to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/ExtraMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
    
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/ExtraTarget", "(I)V", &[I(5)]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExtraTarget", "getValue", "()I"), &[])
            .unwrap(),
        I(15)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/ExtraTarget", "nclr$mixin$ExtraMixin$getInitialized", "()I"),
            &[]
        )
        .unwrap(),
        I(33)
    );
    assert_eq!(
        vm.call_static(
            &mut host,
            &Method::new("test/ExtraTarget", "nclr$mixin$ExtraMixin$getConstant", "()I"),
            &[]
        )
        .unwrap(),
        I(55)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExtraTarget", "wrapOp", "()I"), &[])
            .unwrap(),
        I(14)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExtraTarget", "wrapped", "()I"), &[])
            .unwrap(),
        I(25)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExtraTarget", "modifyArg", "()I"), &[])
            .unwrap(),
        I(15)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExtraTarget", "fieldRedirect", "()I"), &[])
            .unwrap(),
        I(77)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/ExtraTarget", "localCapture", "(II)I"),
            &[I(2), I(3)]
        )
        .unwrap(),
        I(5)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExtraTarget", "overloaded", "(I)I"), &[I(1)])
            .unwrap(),
        I(1)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/ExtraTarget", "overloaded", "(II)I"),
            &[I(1), I(2)]
        )
        .unwrap(),
        I(3)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExtraTarget", "getHits", "()I"), &[])
            .unwrap(),
        I(2)
    );
}

fn build_inherited_classes() -> (ClassFile, ClassFile, ClassFile) {
    let mut base = ClassFile::new("test/Base", "java/lang/Object", 0x0021).unwrap();
    base.add_field(0x0002, "baseValue", "I");
    let object_init = base
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let base_field = base.fieldref("test/Base", "baseValue", "I").unwrap();
    base.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x10,
                7,
                0xb5,
                u2(base_field)[0],
                u2(base_field)[1],
                0xb1,
            ],
            2,
            1,
        )),
    );
    base.add_method(0x0002, "baseMethod", "()I", Some(code(&[0x10, 8, 0xac], 1, 1)));
    let mut child = ClassFile::new("test/Child", "test/Base", 0x0021).unwrap();
    let base_init = child
        .methodref("test/Base", "<init>", "()V", false)
        .unwrap();
    child.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(base_init)[0], u2(base_init)[1], 0xb1], 1, 1)),
    );
    child.add_method(0x0001, "childMethod", "()I", Some(code(&[0x10, 9, 0xac], 1, 1)));
    let mut mixin = ClassFile::new("test/ChildMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/Child;".into())]),
            ),
        )
        .unwrap();
    mixin.add_field(0x0002, "baseValue", "I");
    mixin.annotate_field("baseValue", "I", Annotation::new(SHADOW)).unwrap();
    mixin.add_method(0x0401, "getBaseValue", "()I", None);
    mixin
        .annotate_method(
            "getBaseValue",
            "()I",
            Annotation::new(ACCESSOR).value("value", AnnotationValue::String("baseValue".into())),
        )
        .unwrap();
    mixin.add_method(0x0401, "setBaseValue", "(I)V", None);
    mixin
        .annotate_method(
            "setBaseValue",
            "(I)V",
            Annotation::new(ACCESSOR).value("value", AnnotationValue::String("baseValue".into())),
        )
        .unwrap();
    mixin.add_method(0x0401, "callBase", "()I", None);
    mixin
        .annotate_method(
            "callBase",
            "()I",
            Annotation::new(INVOKER).value("value", AnnotationValue::String("baseMethod".into())),
        )
        .unwrap();
    mixin.add_method(0x0401, "baseMethod", "()I", None);
    mixin.annotate_method("baseMethod", "()I", Annotation::new(SHADOW)).unwrap();
    let shadow_method = mixin
        .methodref("test/ChildMixin", "baseMethod", "()I", false)
        .unwrap();
    let shadow_field = mixin.fieldref("test/ChildMixin", "baseValue", "I").unwrap();
    mixin.add_method(
        0x0002,
        "useInherited",
        "()I",
        Some(code(
            &[
                0x2a,
                0xb6,
                u2(shadow_method)[0],
                u2(shadow_method)[1],
                0x2a,
                0xb4,
                u2(shadow_field)[0],
                u2(shadow_field)[1],
                0x60,
                0xac,
            ],
            2,
            1,
        )),
    );
    (base, child, mixin)
}

#[test]
fn inherited_shadow_accessor_and_invoker_resolve_through_superclass() {
    let (mut base, mut child, mut mixin) = build_inherited_classes();
    let mut classes = BTreeMap::new();
    classes.insert("test/Base".into(), base.to_bytes().unwrap());
    classes.insert("test/Child".into(), child.to_bytes().unwrap());
    classes.insert("test/ChildMixin".into(), mixin.to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/ChildMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
    
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/Child", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Child", "getBaseValue", "()I"), &[])
            .unwrap(),
        I(7)
    );
    vm.call(
        &mut host,
        obj,
        &Method::new("test/Child", "setBaseValue", "(I)V"),
        &[I(11)],
    )
    .unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Child", "getBaseValue", "()I"), &[])
            .unwrap(),
        I(11)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Child", "callBase", "()I"), &[])
            .unwrap(),
        I(8)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/Child", "nclr$mixin$ChildMixin$useInherited", "()I"),
            &[]
        )
        .unwrap(),
        I(19)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Child", "childMethod", "()I"), &[])
            .unwrap(),
        I(9)
    );
}

fn build_lambda_target() -> ClassFile {
    let mut target = ClassFile::new("test/LambdaTarget", "java/lang/Object", 0x0021).unwrap();
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    target.add_method(0x0001, "run", "()I", Some(code(&[0x03, 0xac], 1, 1)));
    target
}

fn build_lambda_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/LambdaMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/LambdaTarget;".into())]),
            ),
        )
        .unwrap();
    mixin.add_method(0x000a, "twice", "(I)I", Some(code(&[0x1a, 0x05, 0x68, 0xac], 2, 1)));
    let metafactory = mixin
        .methodref(
            "java/lang/invoke/LambdaMetafactory",
            "metafactory",
            "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;",
            false,
        )
        .unwrap();
    let bootstrap_handle = mixin.method_handle(6, metafactory).unwrap();
    let sam_type = mixin.method_type("(I)I").unwrap();
    let impl_ref = mixin
        .methodref("test/LambdaMixin", "twice", "(I)I", false)
        .unwrap();
    let impl_handle = mixin.method_handle(6, impl_ref).unwrap();
    let instantiated_type = mixin.method_type("(I)I").unwrap();
    let bootstrap = mixin
        .add_bootstrap_method(bootstrap_handle, &[sam_type, impl_handle, instantiated_type])
        .unwrap();
    let indy = mixin
        .invoke_dynamic(
            bootstrap,
            "applyAsInt",
            "()Ljava/util/function/IntUnaryOperator;",
        )
        .unwrap();
    let apply_ref = mixin
        .methodref("java/util/function/IntUnaryOperator", "applyAsInt", "(I)I", true)
        .unwrap();
    mixin.add_method(
        0x0001,
        "run",
        "()I",
        Some(code(
            &[
                0xba,
                u2(indy)[0],
                u2(indy)[1],
                0x00,
                0x00,
                0x4c,
                0x2b,
                0x08,
                0xb9,
                u2(apply_ref)[0],
                u2(apply_ref)[1],
                0x02,
                0x00,
                0xac,
            ],
            2,
            2,
        )),
    );
    mixin
        .annotate_method(
            "run",
            "()I",
            Annotation::new("org/spongepowered/asm/mixin/Overwrite"),
        )
        .unwrap();
    mixin
}

fn build_ctor_target() -> ClassFile {
    let mut target = ClassFile::new("test/CtorTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "value", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let value_field = target.fieldref("test/CtorTarget", "value", "I").unwrap();
    target.add_method(
        0x0002,
        "<init>",
        "(I)V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x1b,
                0xb5,
                u2(value_field)[0],
                u2(value_field)[1],
                0xb1,
            ],
            2,
            2,
        )),
    );
    target.add_method(
        0x0001,
        "getValue",
        "()I",
        Some(code(&[0x2a, 0xb4, u2(value_field)[0], u2(value_field)[1], 0xac], 1, 1)),
    );
    target
}

fn build_ctor_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/CtorMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/CtorTarget;".into())]),
            ),
        )
        .unwrap();
    mixin.add_method(
        0x0009,
        "create",
        "(I)Ltest/CtorTarget;",
        Some(code(&[0x01, 0xb0], 1, 1)),
    );
    mixin
        .annotate_method(
            "create",
            "(I)Ltest/CtorTarget;",
            Annotation::new(INVOKER).value("value", AnnotationValue::String("<init>".into())),
        )
        .unwrap();
    mixin
}

fn build_interface_target() -> ClassFile {
    let mut target = ClassFile::new("test/InterfaceTarget", "java/lang/Object", 0x0601).unwrap();
    target.add_method(0x0001, "defaultMethod", "()I", Some(code(&[0x04, 0xac], 1, 1)));
    target
}

fn build_interface_impl() -> ClassFile {
    let mut class = ClassFile::new("test/InterfaceImpl", "java/lang/Object", 0x0021).unwrap();
    let iface = class.class("test/InterfaceTarget").unwrap();
    class.interfaces.push(iface);
    let object_init = class
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    class.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    let default_ref = class
        .methodref("test/InterfaceTarget", "defaultMethod", "()I", true)
        .unwrap();
    class.add_method(
        0x0001,
        "callDefault",
        "()I",
        Some(code(
            &[0x2a, 0xb9, u2(default_ref)[0], u2(default_ref)[1], 0x01, 0x00, 0xac],
            1,
            1,
        )),
    );
    class
}

fn build_interface_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/InterfaceMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class(
                    "Ltest/InterfaceTarget;".into(),
                )]),
            ),
        )
        .unwrap();
    let set_return = mixin
        .methodref(CALLBACK_RETURNABLE, "setReturnValue", "(Ljava/lang/Object;)V", false)
        .unwrap();
    let integer_value = mixin
        .methodref("java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;", false)
        .unwrap();
    mixin.add_method(
        0x0001,
        "injectDefault",
        "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V",
        Some(code(
            &[
                0x2b,
                0x10,
                42,
                0xb8,
                u2(integer_value)[0],
                u2(integer_value)[1],
                0xb6,
                u2(set_return)[0],
                u2(set_return)[1],
                0xb1,
            ],
            2,
            2,
        )),
    );
    mixin
        .annotate_method(
            "injectDefault",
            "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V",
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("defaultMethod".into()))
                .value("at", AnnotationValue::Annotation(at("HEAD", None)))
                .value("cancellable", AnnotationValue::Boolean(true)),
        )
        .unwrap();
    mixin
}

fn build_slice_target() -> ClassFile {
    let mut target = ClassFile::new("test/SliceTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0009, "marker", "I");
    target.add_field(0x0009, "end", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    target.add_method(0x0001, "helper", "()I", Some(code(&[0x06, 0xac], 1, 1)));
    let helper = target
        .methodref("test/SliceTarget", "helper", "()I", false)
        .unwrap();
    let marker = target.fieldref("test/SliceTarget", "marker", "I").unwrap();
    let end = target.fieldref("test/SliceTarget", "end", "I").unwrap();
    target.add_method(
        0x0001,
        "sliceTarget",
        "()I",
        Some(code(
            &[
                0x2a,
                0xb6,
                u2(helper)[0],
                u2(helper)[1],
                0x3c,
                0xb2,
                u2(marker)[0],
                u2(marker)[1],
                0x57,
                0x2a,
                0xb6,
                u2(helper)[0],
                u2(helper)[1],
                0x3d,
                0xb2,
                u2(end)[0],
                u2(end)[1],
                0x57,
                0x1b,
                0x1c,
                0x60,
                0xac,
            ],
            2,
            3,
        )),
    );
    target
}

fn build_slice_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/SliceMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/SliceTarget;".into())]),
            ),
        )
        .unwrap();
    mixin.add_method(0x0002, "double", "(I)I", Some(code(&[0x1b, 0x05, 0x68, 0xac], 2, 2)));
    let slice = Annotation::new("org/spongepowered/asm/mixin/injection/Slice")
        .value(
            "from",
            AnnotationValue::Annotation(at("FIELD", Some("Ltest/SliceTarget;marker:I"))),
        )
        .value(
            "to",
            AnnotationValue::Annotation(at("FIELD", Some("Ltest/SliceTarget;end:I"))),
        );
    mixin
        .annotate_method(
            "double",
            "(I)I",
            Annotation::new("com/llamalad7/mixinextras/injector/ModifyExpressionValue")
                .value("method", AnnotationValue::String("sliceTarget".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at("INVOKE", Some("Ltest/SliceTarget;helper()I"))),
                )
                .value("slice", AnnotationValue::Annotation(slice)),
        )
        .unwrap();
    mixin
}

fn build_wrap_args_target() -> ClassFile {
    let mut target = ClassFile::new("test/WrapArgsTarget", "java/lang/Object", 0x0021).unwrap();
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    let helper = target
        .methodref("test/WrapArgsTarget", "helper", "(I)I", false)
        .unwrap();
    target.add_method(0x0009, "helper", "(I)I", Some(code(&[0x1a, 0x05, 0x68, 0xac], 2, 1)));
    target.add_method(
        0x0001,
        "sum",
        "(II)I",
        Some(code(
            &[0x1b, 0x1c, 0x60, 0xb8, u2(helper)[0], u2(helper)[1], 0xac],
            2,
            3,
        )),
    );
    target
}

fn build_wrap_args_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/WrapArgsMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class(
                    "Ltest/WrapArgsTarget;".into(),
                )]),
            ),
        )
        .unwrap();
    let operation_call = mixin
        .methodref(
            "com/llamalad7/mixinextras/injector/wrapoperation/Operation",
            "call",
            "([Ljava/lang/Object;)Ljava/lang/Object;",
            true,
        )
        .unwrap();
    let object_class = mixin.class("java/lang/Object").unwrap();
    let integer_class = mixin.class("java/lang/Integer").unwrap();
    let integer_value = mixin
        .methodref("java/lang/Integer", "intValue", "()I", false)
        .unwrap();
    let integer_box = mixin
        .methodref("java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;", false)
        .unwrap();
    mixin.add_method(
        0x000a,
        "wrapSum",
        "(ILcom/llamalad7/mixinextras/injector/wrapoperation/Operation;II)I",
        Some(code(
            &[
                0x2b,
                0x04,
                0xbd,
                u2(object_class)[0],
                u2(object_class)[1],
                0x59,
                0x03,
                0x1a,
                0xb8,
                u2(integer_box)[0],
                u2(integer_box)[1],
                0x53,
                0xb9,
                u2(operation_call)[0],
                u2(operation_call)[1],
                0x02,
                0x00,
                0xc0,
                u2(integer_class)[0],
                u2(integer_class)[1],
                0xb6,
                u2(integer_value)[0],
                u2(integer_value)[1],
                0x1c,
                0x60,
                0x1d,
                0x60,
                0xac,
            ],
            5,
            4,
        )),
    );
    mixin
        .annotate_method(
            "wrapSum",
            "(ILcom/llamalad7/mixinextras/injector/wrapoperation/Operation;II)I",
            Annotation::new("com/llamalad7/mixinextras/injector/wrapoperation/WrapOperation")
                .value("method", AnnotationValue::String("sum".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at(
                        "INVOKE",
                        Some("Ltest/WrapArgsTarget;helper(I)I"),
                    )),
                ),
        )
        .unwrap();
    mixin
}

#[test]
fn advanced_mixins_invokedynamic_invoker_interface_slice_and_wrap_args_execute() {
    let mut classes = BTreeMap::new();
    for mut class in [
        build_lambda_target(),
        build_lambda_mixin(),
        build_ctor_target(),
        build_ctor_mixin(),
        build_interface_target(),
        build_interface_impl(),
        build_interface_mixin(),
        build_slice_target(),
        build_slice_mixin(),
        build_wrap_args_target(),
        build_wrap_args_mixin(),
    ] {
        classes.insert(class.this_name().unwrap(), class.to_bytes().unwrap());
    }
    let config = MixinConfig {
        name: "test.advanced.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec![
            "test/LambdaMixin".into(),
            "test/CtorMixin".into(),
            "test/InterfaceMixin".into(),
            "test/SliceMixin".into(),
            "test/WrapArgsMixin".into(),
        ],
        client: Vec::new(),
        server: Vec::new(),
    
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let lambda = vm.construct(&mut host, "test/LambdaTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, lambda, &Method::new("test/LambdaTarget", "run", "()I"), &[])
            .unwrap(),
        I(10)
    );
    let created = vm
        .call_static(
            &mut host,
            &Method::new("test/CtorTarget", "create", "(I)Ltest/CtorTarget;"),
            &[I(7)],
        )
        .unwrap();
    assert_eq!(
        vm.call(&mut host, created, &Method::new("test/CtorTarget", "getValue", "()I"), &[])
            .unwrap(),
        I(7)
    );
    let implementation = vm
        .construct(&mut host, "test/InterfaceImpl", "()V", &[])
        .unwrap();
    assert_eq!(
        vm.call(
            &mut host,
            implementation,
            &Method::new("test/InterfaceImpl", "callDefault", "()I"),
            &[]
        )
        .unwrap(),
        I(42)
    );
    let slice = vm.construct(&mut host, "test/SliceTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, slice, &Method::new("test/SliceTarget", "sliceTarget", "()I"), &[])
            .unwrap(),
        I(9)
    );
    let wrap = vm.construct(&mut host, "test/WrapArgsTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, wrap, &Method::new("test/WrapArgsTarget", "sum", "(II)I"), &[I(3), I(4)])
            .unwrap(),
        I(21)
    );
}

#[test]
fn overlay_unmodified_methods_fall_back_to_host_bindings() {
    let mut base = ClassFile::new("test/OverlayBase", "java/lang/Object", 0x0021).unwrap();
    let base_object_init = base
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    base.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(base_object_init)[0], u2(base_object_init)[1], 0xb1], 1, 1)),
    );
    base.add_method(0x0001, "inherited", "()I", Some(code(&[0x10, 0x07, 0xac], 1, 1)));
    let mut target = ClassFile::new("test/OverlayTarget", "test/OverlayBase", 0x0021).unwrap();
    let base_init = target
        .methodref("test/OverlayBase", "<init>", "()V", false)
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(base_init)[0], u2(base_init)[1], 0xb1], 1, 1)),
    );
    target.add_method(0x0001, "hostOnly", "()I", Some(code(&[0x04, 0xac], 1, 1)));
    target.add_method(0x0001, "modified", "()I", Some(code(&[0x05, 0xac], 1, 1)));
    let mut pool = Classes::default();
    pool.insert(&base.to_bytes().unwrap()).unwrap();
    pool.insert(&target.to_bytes().unwrap()).unwrap();
    pool.set_overlay_methods(
        "test/OverlayTarget",
        vec![
            ("<init>".into(), "()V".into()),
            ("modified".into(), "()I".into()),
        ],
    );
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let object = vm
        .construct(&mut host, "test/OverlayTarget", "()V", &[])
        .unwrap();
    assert_eq!(
        vm.call(
            &mut host,
            object,
            &Method::new("test/OverlayTarget", "hostOnly", "()I"),
            &[]
        )
        .unwrap(),
        I(99)
    );
    assert_eq!(
        vm.call(
            &mut host,
            object,
            &Method::new("test/OverlayTarget", "modified", "()I"),
            &[]
        )
        .unwrap(),
        I(2)
    );
    assert_eq!(
        vm.call(
            &mut host,
            object,
            &Method::new("test/OverlayTarget", "inherited", "()I"),
            &[]
        )
        .unwrap(),
        I(7)
    );
}


fn build_remap_target() -> ClassFile {
    let mut target = ClassFile::new("test/RemappedTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "renamedValue", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let value_field = target
        .fieldref("test/RemappedTarget", "renamedValue", "I")
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x03,
                0xb5,
                u2(value_field)[0],
                u2(value_field)[1],
                0xb1,
            ],
            2,
            1,
        )),
    );
    let helper = target
        .methodref("test/RemappedTarget", "renamedHelper", "()I", false)
        .unwrap();
    target.add_method(0x0001, "renamedHelper", "()I", Some(code(&[0x10, 7, 0xac], 1, 1)));
    target.add_method(
        0x0001,
        "renamedRun",
        "()I",
        Some(code(&[0x2a, 0xb6, u2(helper)[0], u2(helper)[1], 0xac], 1, 1)),
    );
    target.add_method(
        0x0001,
        "renamedOverwrite",
        "()I",
        Some(code(&[0x04, 0xac], 1, 1)),
    );
    target.add_method(0x0001, "plain", "()I", Some(code(&[0x06, 0xac], 1, 1)));
    target
}

fn build_remap_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/RemapMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "targets",
                AnnotationValue::Array(vec![AnnotationValue::String("test.Target".into())]),
            ),
        )
        .unwrap();
    mixin.add_field(0x0002, "value", "I");
    mixin.annotate_field("value", "I", Annotation::new(SHADOW)).unwrap();
    mixin.add_method(0x0401, "getValue", "()I", None);
    mixin
        .annotate_method(
            "getValue",
            "()I",
            Annotation::new(ACCESSOR).value("value", AnnotationValue::String("value".into())),
        )
        .unwrap();
    mixin.add_method(0x0401, "callHelper", "()I", None);
    mixin
        .annotate_method(
            "callHelper",
            "()I",
            Annotation::new(INVOKER).value("value", AnnotationValue::String("helper".into())),
        )
        .unwrap();
    mixin.add_method(0x0401, "helper", "()I", None);
    mixin.annotate_method("helper", "()I", Annotation::new(SHADOW)).unwrap();
    let shadow_helper = mixin
        .methodref("test/RemapMixin", "helper", "()I", false)
        .unwrap();
    mixin.add_method(
        0x0002,
        "useShadow",
        "()I",
        Some(code(&[0x2a, 0xb6, u2(shadow_helper)[0], u2(shadow_helper)[1], 0xac], 1, 1)),
    );
    let mixin_value = mixin.fieldref("test/RemapMixin", "value", "I").unwrap();
    let callback_desc =
        "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    mixin.add_method(
        0x0002,
        "onRun",
        callback_desc,
        Some(code(
            &[
                0x2a,
                0x10,
                42,
                0xb5,
                u2(mixin_value)[0],
                u2(mixin_value)[1],
                0xb1,
            ],
            2,
            2,
        )),
    );
    mixin
        .annotate_method(
            "onRun",
            callback_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("run".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at("INVOKE", Some("Ltest/Target;helper()I"))),
                ),
        )
        .unwrap();
    mixin.add_method(
        0x0002,
        "onPlain",
        callback_desc,
        Some(code(
            &[
                0x2a,
                0x10,
                5,
                0xb5,
                u2(mixin_value)[0],
                u2(mixin_value)[1],
                0xb1,
            ],
            2,
            2,
        )),
    );
    mixin
        .annotate_method(
            "onPlain",
            callback_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("plain".into()))
                .value("remap", AnnotationValue::Boolean(false))
                .value(
                    "at",
                    AnnotationValue::Annotation(at("HEAD", None)),
                ),
        )
        .unwrap();
    mixin.add_method(
        0x0001,
        "overwriteMe",
        "()I",
        Some(code(&[0x10, 99, 0xac], 1, 1)),
    );
    mixin
        .annotate_method("overwriteMe", "()I", Annotation::new(OVERWRITE))
        .unwrap();
    mixin
}

#[test]
fn refmap_remaps_targets_members_and_respects_remap_false() {
    let map = ReferenceMap::parse(
        br#"{
            "mappings": {
                "test/RemapMixin": {
                    "test/Target": "test/RemappedTarget",
                    "run": "renamedRun",
                    "plain": "wrongPlain",
                    "overwriteMe": "renamedOverwrite",
                    "value": "renamedValue",
                    "helper": "renamedHelper",
                    "Ltest/Target;helper()I": "Ltest/RemappedTarget;renamedHelper()I"
                }
            }
        }"#,
    )
    .unwrap();
    let mut classes = BTreeMap::new();
    classes.insert("test/RemappedTarget".into(), build_remap_target().to_bytes().unwrap());
    classes.insert("test/RemapMixin".into(), build_remap_mixin().to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.remap.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/RemapMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        reference_map: Some(map),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!(report.applied, vec!["test/RemapMixin -> test/RemappedTarget"]);

    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/RemappedTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/RemappedTarget", "renamedRun", "()I"), &[])
            .unwrap(),
        I(7)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/RemappedTarget", "getValue", "()I"), &[])
            .unwrap(),
        I(42)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/RemappedTarget", "callHelper", "()I"), &[])
            .unwrap(),
        I(7)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new(
                "test/RemappedTarget",
                "nclr$mixin$RemapMixin$useShadow",
                "()I",
            ),
            &[]
        )
        .unwrap(),
        I(7)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/RemappedTarget", "renamedOverwrite", "()I"),
            &[]
        )
        .unwrap(),
        I(99)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/RemappedTarget", "plain", "()I"), &[])
            .unwrap(),
        I(3)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/RemappedTarget", "getValue", "()I"), &[])
            .unwrap(),
        I(5)
    );
}


fn build_injector_target() -> ClassFile {
    let mut target = ClassFile::new("test/InjectorTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "hits", "I");
    target.add_field(0x0002, "calls", "I");
    target.add_field(0x0002, "requiredHits", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let hits = target.fieldref("test/InjectorTarget", "hits", "I").unwrap();
    let calls = target.fieldref("test/InjectorTarget", "calls", "I").unwrap();
    let required_hits = target
        .fieldref("test/InjectorTarget", "requiredHits", "I")
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x03,
                0xb5,
                u2(hits)[0],
                u2(hits)[1],
                0x2a,
                0x03,
                0xb5,
                u2(calls)[0],
                u2(calls)[1],
                0x2a,
                0x03,
                0xb5,
                u2(required_hits)[0],
                u2(required_hits)[1],
                0xb1,
            ],
            2,
            1,
        )),
    );
    let helper = target
        .methodref("test/InjectorTarget", "helper", "()I", false)
        .unwrap();
    target.add_method(0x0001, "helper", "()I", Some(code(&[0x10, 7, 0xac], 1, 1)));
    let static_sum = target
        .methodref("test/InjectorTarget", "staticSum", "(II)I", false)
        .unwrap();
    target.add_method(
        0x0009,
        "staticSum",
        "(II)I",
        Some(code(&[0x1a, 0x1b, 0x60, 0xac], 2, 2)),
    );
    target.add_method(
        0x0001,
        "modifyArgs",
        "()I",
        Some(code(
            &[
                0x05,
                0x06,
                0xb8,
                u2(static_sum)[0],
                u2(static_sum)[1],
                0xac,
            ],
            2,
            1,
        )),
    );
    target.add_method(
        0x0001,
        "modifyConstant",
        "()I",
        Some(code(&[0x10, 5, 0xac], 1, 1)),
    );
    target.add_method(
        0x0001,
        "modifyReceiver",
        "()I",
        Some(code(&[0x2a, 0xb6, u2(helper)[0], u2(helper)[1], 0xac], 1, 1)),
    );
    let wrap_helper = target
        .methodref("test/InjectorTarget", "wrapHelper", "()I", false)
        .unwrap();
    target.add_method(
        0x0001,
        "wrapHelper",
        "()I",
        Some(code(
            &[
                0x2a,
                0x2a,
                0xb4,
                u2(calls)[0],
                u2(calls)[1],
                0x04,
                0x60,
                0xb5,
                u2(calls)[0],
                u2(calls)[1],
                0x10,
                7,
                0xac,
            ],
            3,
            1,
        )),
    );
    target.add_method(
        0x0001,
        "wrapCondition",
        "()I",
        Some(code(
            &[
                0x2a,
                0xb6,
                u2(wrap_helper)[0],
                u2(wrap_helper)[1],
                0x57,
                0x10,
                9,
                0xac,
            ],
            1,
            1,
        )),
    );
    target.add_method(
        0x0001,
        "descTarget",
        "(II)I",
        Some(code(&[0x1b, 0x1c, 0x60, 0xac], 2, 3)),
    );
    target.add_method(
        0x0001,
        "getHits",
        "()I",
        Some(code(&[0x2a, 0xb4, u2(hits)[0], u2(hits)[1], 0xac], 1, 1)),
    );
    target.add_method(
        0x0001,
        "getCalls",
        "()I",
        Some(code(&[0x2a, 0xb4, u2(calls)[0], u2(calls)[1], 0xac], 1, 1)),
    );
    target.add_method(
        0x0001,
        "getRequiredHits",
        "()I",
        Some(code(
            &[0x2a, 0xb4, u2(required_hits)[0], u2(required_hits)[1], 0xac],
            1,
            1,
        )),
    );
    target
}

fn build_injector_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/InjectorMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class(
                    "Ltest/InjectorTarget;".into(),
                )]),
            ),
        )
        .unwrap();
    mixin.add_field(0x0002, "hits", "I");
    mixin.annotate_field("hits", "I", Annotation::new(SHADOW)).unwrap();
    mixin.add_field(0x0002, "requiredHits", "I");
    mixin
        .annotate_field("requiredHits", "I", Annotation::new(SHADOW))
        .unwrap();
    let hits = mixin.fieldref("test/InjectorMixin", "hits", "I").unwrap();
    let required_hits = mixin
        .fieldref("test/InjectorMixin", "requiredHits", "I")
        .unwrap();
    let args_set = mixin
        .methodref(
            "org/spongepowered/asm/mixin/injection/invoke/arg/Args",
            "set",
            "(ILjava/lang/Object;)V",
            false,
        )
        .unwrap();
    let integer_value_of = mixin
        .methodref("java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;", false)
        .unwrap();
    let args_desc = "(Lorg/spongepowered/asm/mixin/injection/invoke/arg/Args;)V";
    let mut modify_args = vec![0x2b, 0x03, 0x10, 10, 0xb8];
    modify_args.extend_from_slice(&u2(integer_value_of));
    modify_args.push(0xb6);
    modify_args.extend_from_slice(&u2(args_set));
    modify_args.extend_from_slice(&[0x2b, 0x04, 0x10, 20, 0xb8]);
    modify_args.extend_from_slice(&u2(integer_value_of));
    modify_args.push(0xb6);
    modify_args.extend_from_slice(&u2(args_set));
    modify_args.push(0xb1);
    mixin.add_method(0x0002, "modifyArgs", args_desc, Some(code(&modify_args, 4, 2)));
    mixin
        .annotate_method(
            "modifyArgs",
            args_desc,
            Annotation::new("org/spongepowered/asm/mixin/injection/ModifyArgs")
                .value("method", AnnotationValue::String("modifyArgs".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at(
                        "INVOKE",
                        Some("Ltest/InjectorTarget;staticSum(II)I"),
                    )),
                ),
        )
        .unwrap();
    mixin.add_method(
        0x000a,
        "modifyConstant",
        "(I)I",
        Some(code(&[0x1a, 0x10, 10, 0x60, 0xac], 2, 1)),
    );
    mixin
        .annotate_method(
            "modifyConstant",
            "(I)I",
            Annotation::new("org/spongepowered/asm/mixin/injection/ModifyConstant")
                .value("method", AnnotationValue::String("modifyConstant".into()))
                .value(
                    "constant",
                    AnnotationValue::Annotation(
                        Annotation::new("org/spongepowered/asm/mixin/injection/Constant")
                            .value("intValue", AnnotationValue::Int(5)),
                    ),
                ),
        )
        .unwrap();
    let modify_receiver_desc = "(Ltest/InjectorTarget;)Ltest/InjectorTarget;";
    mixin.add_method(
        0x0002,
        "modifyReceiver",
        modify_receiver_desc,
        Some(code(
            &[
                0x2a,
                0x04,
                0xb5,
                u2(hits)[0],
                u2(hits)[1],
                0x2b,
                0xb0,
            ],
            2,
            2,
        )),
    );
    mixin
        .annotate_method(
            "modifyReceiver",
            modify_receiver_desc,
            Annotation::new("com/llamalad7/mixinextras/injector/ModifyReceiver")
                .value("method", AnnotationValue::String("modifyReceiver".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at(
                        "INVOKE",
                        Some("Ltest/InjectorTarget;helper()I"),
                    )),
                ),
        )
        .unwrap();
    let wrap_condition_desc = "(Ltest/InjectorTarget;)Z";
    mixin.add_method(
        0x0002,
        "wrapCondition",
        wrap_condition_desc,
        Some(code(
            &[
                0x2a,
                0x04,
                0xb5,
                u2(hits)[0],
                u2(hits)[1],
                0x03,
                0xac,
            ],
            2,
            2,
        )),
    );
    mixin
        .annotate_method(
            "wrapCondition",
            wrap_condition_desc,
            Annotation::new("com/llamalad7/mixinextras/injector/WrapWithCondition")
                .value("method", AnnotationValue::String("wrapCondition".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at(
                        "INVOKE",
                        Some("Ltest/InjectorTarget;wrapHelper()I"),
                    )),
                ),
        )
        .unwrap();
    let callback_returnable =
        "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    mixin.add_method(
        0x0002,
        "onDesc",
        callback_returnable,
        Some(code(
            &[
                0x2a,
                0x05,
                0xb5,
                u2(hits)[0],
                u2(hits)[1],
                0xb1,
            ],
            2,
            2,
        )),
    );
    let desc = Annotation::new("org/spongepowered/asm/mixin/injection/Desc")
        .value("value", AnnotationValue::String("descTarget".into()))
        .value(
            "owner",
            AnnotationValue::Class("Ltest/InjectorTarget;".into()),
        )
        .value(
            "args",
            AnnotationValue::Array(vec![
                AnnotationValue::Class("I".into()),
                AnnotationValue::Class("I".into()),
            ]),
        )
        .value("ret", AnnotationValue::Class("I".into()));
    mixin
        .annotate_method(
            "onDesc",
            callback_returnable,
            Annotation::new(INJECT)
                .value("target", AnnotationValue::Annotation(desc))
                .value("at", AnnotationValue::Annotation(at("HEAD", None))),
        )
        .unwrap();
    let callback_info = "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfo;)V";
    mixin.add_method(0x0002, "onMissing", callback_info, Some(code(&[0xb1], 0, 2)));
    mixin
        .annotate_method(
            "onMissing",
            callback_info,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("missing".into()))
                .value("require", AnnotationValue::Int(0))
                .value("at", AnnotationValue::Annotation(at("HEAD", None))),
        )
        .unwrap();
    mixin.add_method(
        0x0002,
        "onHelper",
        callback_returnable,
        Some(code(
            &[
                0x2a,
                0x04,
                0xb5,
                u2(required_hits)[0],
                u2(required_hits)[1],
                0xb1,
            ],
            2,
            2,
        )),
    );
    mixin
        .annotate_method(
            "onHelper",
            callback_returnable,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("helper".into()))
                .value("require", AnnotationValue::Int(1))
                .value("at", AnnotationValue::Annotation(at("HEAD", None))),
        )
        .unwrap();
    mixin
}

#[test]
fn modify_args_constant_receiver_wrap_condition_desc_and_require_execute() {
    let mut classes = BTreeMap::new();
    classes.insert("test/InjectorTarget".into(), build_injector_target().to_bytes().unwrap());
    classes.insert("test/InjectorMixin".into(), build_injector_mixin().to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.injectors.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/InjectorMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/InjectorTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/InjectorTarget", "modifyArgs", "()I"), &[])
            .unwrap(),
        I(30)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/InjectorTarget", "modifyConstant", "()I"),
            &[]
        )
        .unwrap(),
        I(15)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/InjectorTarget", "modifyReceiver", "()I"),
            &[]
        )
        .unwrap(),
        I(7)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/InjectorTarget", "getHits", "()I"), &[])
            .unwrap(),
        I(1)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/InjectorTarget", "wrapCondition", "()I"),
            &[]
        )
        .unwrap(),
        I(9)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/InjectorTarget", "getCalls", "()I"), &[])
            .unwrap(),
        I(0)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/InjectorTarget", "descTarget", "(II)I"),
            &[I(2), I(3)]
        )
        .unwrap(),
        I(5)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/InjectorTarget", "getHits", "()I"), &[])
            .unwrap(),
        I(2)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/InjectorTarget", "helper", "()I"), &[])
            .unwrap(),
        I(7)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/InjectorTarget", "getRequiredHits", "()I"),
            &[]
        )
        .unwrap(),
        I(1)
    );
}


fn build_semantics_target() -> ClassFile {
    let mut target = ClassFile::new("test/SemanticsTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "value", "I");
    target.add_field(0x0002, "aliasValue", "I");
    target.attributes.push(Attribute {
        name: "SourceFile".into(),
        data: vec![0, 1],
    });
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let value = target.fieldref("test/SemanticsTarget", "value", "I").unwrap();
    let alias_value = target
        .fieldref("test/SemanticsTarget", "aliasValue", "I")
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x10,
                5,
                0xb5,
                u2(value)[0],
                u2(value)[1],
                0x2a,
                0x10,
                6,
                0xb5,
                u2(alias_value)[0],
                u2(alias_value)[1],
                0xb1,
            ],
            2,
            1,
        )),
    );
    target.add_method(0x0001, "helper", "()I", Some(code(&[0x10, 7, 0xac], 1, 1)));
    target.add_method(0x0001, "aliasHelper", "()I", Some(code(&[0x10, 8, 0xac], 1, 1)));
    target.add_method(0x0001, "overwriteAlias", "()I", Some(code(&[0x04, 0xac], 1, 1)));
    target.add_method(0x0001, "finalMethod", "()I", Some(code(&[0x06, 0xac], 1, 1)));
    target
        .annotate_method("finalMethod", "()I", Annotation::new(FINAL))
        .unwrap();
    target
}

fn build_semantics_interface() -> ClassFile {
    let mut iface = ClassFile::new("test/SemanticsInterface", "java/lang/Object", 0x0601).unwrap();
    iface.add_method(0x0401, "ifaceMethod", "()I", None);
    iface
}

fn build_semantics_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/SemanticsMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class(
                    "Ltest/SemanticsTarget;".into(),
                )]),
            ),
        )
        .unwrap();
    mixin
        .annotate_class(
            Annotation::new(IMPLEMENTS).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Annotation(
                    Annotation::new(INTERFACE)
                        .value(
                            "iface",
                            AnnotationValue::Class("Ltest/SemanticsInterface;".into()),
                        )
                        .value("prefix", AnnotationValue::String("impl$".into())),
                )]),
            ),
        )
        .unwrap();
    mixin.attributes.push(Attribute {
        name: "SourceFile".into(),
        data: vec![0, 2],
    });
    mixin.add_field(0x0002, "shadow$value", "I");
    mixin
        .annotate_field(
            "shadow$value",
            "I",
            Annotation::new(SHADOW).value("prefix", AnnotationValue::String("shadow$".into())),
        )
        .unwrap();
    mixin.add_field(0x0002, "aliased", "I");
    mixin
        .annotate_field(
            "aliased",
            "I",
            Annotation::new(SHADOW).value(
                "aliases",
                AnnotationValue::Array(vec![AnnotationValue::String("aliasValue".into())]),
            ),
        )
        .unwrap();
    mixin.add_method(0x0401, "shadow$helper", "()I", None);
    mixin
        .annotate_method(
            "shadow$helper",
            "()I",
            Annotation::new(SHADOW).value("prefix", AnnotationValue::String("shadow$".into())),
        )
        .unwrap();
    mixin.add_method(0x0401, "aliasedHelper", "()I", None);
    mixin
        .annotate_method(
            "aliasedHelper",
            "()I",
            Annotation::new(SHADOW).value(
                "aliases",
                AnnotationValue::Array(vec![AnnotationValue::String("aliasHelper".into())]),
            ),
        )
        .unwrap();
    let shadow_value = mixin
        .fieldref("test/SemanticsMixin", "shadow$value", "I")
        .unwrap();
    let aliased = mixin
        .fieldref("test/SemanticsMixin", "aliased", "I")
        .unwrap();
    mixin.add_method(
        0x0002,
        "readShadow",
        "()I",
        Some(code(
            &[
                0x2a,
                0xb4,
                u2(shadow_value)[0],
                u2(shadow_value)[1],
                0x2a,
                0xb4,
                u2(aliased)[0],
                u2(aliased)[1],
                0x60,
                0xac,
            ],
            2,
            1,
        )),
    );
    let shadow_helper = mixin
        .methodref("test/SemanticsMixin", "shadow$helper", "()I", false)
        .unwrap();
    let aliased_helper = mixin
        .methodref("test/SemanticsMixin", "aliasedHelper", "()I", false)
        .unwrap();
    mixin.add_method(
        0x0002,
        "callShadow",
        "()I",
        Some(code(
            &[
                0x2a,
                0xb6,
                u2(shadow_helper)[0],
                u2(shadow_helper)[1],
                0x2a,
                0xb6,
                u2(aliased_helper)[0],
                u2(aliased_helper)[1],
                0x60,
                0xac,
            ],
            2,
            1,
        )),
    );
    mixin.add_method(
        0x0001,
        "overwriteMe",
        "()I",
        Some(code(&[0x10, 99, 0xac], 1, 1)),
    );
    mixin
        .annotate_method(
            "overwriteMe",
            "()I",
            Annotation::new(OVERWRITE).value(
                "aliases",
                AnnotationValue::Array(vec![AnnotationValue::String("overwriteAlias".into())]),
            ),
        )
        .unwrap();
    mixin.add_method(
        0x0001,
        "finalMethod",
        "()I",
        Some(code(&[0x07, 0xac], 1, 1)),
    );
    mixin
        .annotate_method("finalMethod", "()I", Annotation::new(OVERWRITE))
        .unwrap();
    mixin.add_method(
        0x0001,
        "impl$ifaceMethod",
        "()I",
        Some(code(&[0x10, 77, 0xac], 1, 1)),
    );
    mixin
}

fn build_pseudo_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/PseudoMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "targets",
                AnnotationValue::Array(vec![AnnotationValue::String("test.MissingTarget".into())]),
            ),
        )
        .unwrap();
    mixin
        .annotate_class(Annotation::new(PSEUDO))
        .unwrap();
    mixin
}

#[test]
fn shadow_prefix_aliases_overwrite_aliases_implements_pseudo_final_and_source_file() {
    let mut classes = BTreeMap::new();
    classes.insert("test/SemanticsTarget".into(), build_semantics_target().to_bytes().unwrap());
    classes.insert(
        "test/SemanticsInterface".into(),
        build_semantics_interface().to_bytes().unwrap(),
    );
    classes.insert("test/SemanticsMixin".into(), build_semantics_mixin().to_bytes().unwrap());
    classes.insert("test/PseudoMixin".into(), build_pseudo_mixin().to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.semantics.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/SemanticsMixin".into(), "test/PseudoMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        set_source_file: true,
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!(report.applied, vec!["test/SemanticsMixin -> test/SemanticsTarget"]);

    let transformed = ClassFile::parse(&classes["test/SemanticsTarget"]).unwrap();
    let source = transformed
        .attributes
        .iter()
        .find(|attribute| attribute.name == "SourceFile")
        .unwrap();
    assert_eq!(source.data, vec![0, 2]);
    assert!(transformed.interfaces.iter().any(|index| {
        transformed.class_name(*index as usize).ok().as_deref() == Some("test/SemanticsInterface")
    }));

    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/SemanticsTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new(
                "test/SemanticsTarget",
                "nclr$mixin$SemanticsMixin$readShadow",
                "()I"
            ),
            &[]
        )
        .unwrap(),
        I(11)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new(
                "test/SemanticsTarget",
                "nclr$mixin$SemanticsMixin$callShadow",
                "()I"
            ),
            &[]
        )
        .unwrap(),
        I(15)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/SemanticsTarget", "overwriteAlias", "()I"),
            &[]
        )
        .unwrap(),
        I(99)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/SemanticsTarget", "finalMethod", "()I"),
            &[]
        )
        .unwrap(),
        I(3)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/SemanticsTarget", "ifaceMethod", "()I"),
            &[]
        )
        .unwrap(),
        I(77)
    );
}


fn build_priority_target() -> ClassFile {
    let mut target = ClassFile::new("test/PriorityTarget", "java/lang/Object", 0x0021).unwrap();
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    target.add_method(0x0001, "value", "()I", Some(code(&[0x04, 0xac], 1, 1)));
    target
}

fn build_priority_mixin(name: &str, priority: i32, result: u8) -> ClassFile {
    let mut mixin = ClassFile::new(name, "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN)
                .value(
                    "value",
                    AnnotationValue::Array(vec![AnnotationValue::Class(
                        "Ltest/PriorityTarget;".into(),
                    )]),
                )
                .value("priority", AnnotationValue::Int(priority)),
        )
        .unwrap();
    mixin.add_method(
        0x0001,
        "value",
        "()I",
        Some(code(&[0x10, result, 0xac], 1, 1)),
    );
    mixin
        .annotate_method("value", "()I", Annotation::new(OVERWRITE))
        .unwrap();
    mixin
}

#[test]
fn mixin_priority_orders_overwrites() {
    let mut classes = BTreeMap::new();
    classes.insert("test/PriorityTarget".into(), build_priority_target().to_bytes().unwrap());
    classes.insert(
        "test/PriorityHigh".into(),
        build_priority_mixin("test/PriorityHigh", 200, 3).to_bytes().unwrap(),
    );
    classes.insert(
        "test/PriorityLow".into(),
        build_priority_mixin("test/PriorityLow", 100, 2).to_bytes().unwrap(),
    );
    let config = MixinConfig {
        name: "test.priority.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/PriorityHigh".into(), "test/PriorityLow".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!(
        report.applied,
        vec![
            "test/PriorityLow -> test/PriorityTarget",
            "test/PriorityHigh -> test/PriorityTarget"
        ]
    );
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/PriorityTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/PriorityTarget", "value", "()I"), &[])
            .unwrap(),
        I(3)
    );
}

fn build_named_slice_target() -> ClassFile {
    let mut target = ClassFile::new("test/NamedSliceTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0009, "marker1", "I");
    target.add_field(0x0009, "marker2", "I");
    target.add_field(0x0009, "marker3", "I");
    target.add_field(0x0002, "firstHits", "I");
    target.add_field(0x0002, "secondHits", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let first_hits = target
        .fieldref("test/NamedSliceTarget", "firstHits", "I")
        .unwrap();
    let second_hits = target
        .fieldref("test/NamedSliceTarget", "secondHits", "I")
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x03,
                0xb5,
                u2(first_hits)[0],
                u2(first_hits)[1],
                0x2a,
                0x03,
                0xb5,
                u2(second_hits)[0],
                u2(second_hits)[1],
                0xb1,
            ],
            2,
            1,
        )),
    );
    let helper = target
        .methodref("test/NamedSliceTarget", "helper", "()I", false)
        .unwrap();
    target.add_method(0x0001, "helper", "()I", Some(code(&[0x10, 7, 0xac], 1, 1)));
    let marker1 = target
        .fieldref("test/NamedSliceTarget", "marker1", "I")
        .unwrap();
    let marker2 = target
        .fieldref("test/NamedSliceTarget", "marker2", "I")
        .unwrap();
    let marker3 = target
        .fieldref("test/NamedSliceTarget", "marker3", "I")
        .unwrap();
    target.add_method(
        0x0001,
        "sliceTarget",
        "()I",
        Some(code(
            &[
                0xb2,
                u2(marker1)[0],
                u2(marker1)[1],
                0x57,
                0x2a,
                0xb6,
                u2(helper)[0],
                u2(helper)[1],
                0x3c,
                0xb2,
                u2(marker2)[0],
                u2(marker2)[1],
                0x57,
                0x2a,
                0xb6,
                u2(helper)[0],
                u2(helper)[1],
                0x3d,
                0xb2,
                u2(marker3)[0],
                u2(marker3)[1],
                0x57,
                0x1b,
                0x1c,
                0x60,
                0xac,
            ],
            2,
            3,
        )),
    );
    target.add_method(
        0x0001,
        "getFirstHits",
        "()I",
        Some(code(&[0x2a, 0xb4, u2(first_hits)[0], u2(first_hits)[1], 0xac], 1, 1)),
    );
    target.add_method(
        0x0001,
        "getSecondHits",
        "()I",
        Some(code(
            &[0x2a, 0xb4, u2(second_hits)[0], u2(second_hits)[1], 0xac],
            1,
            1,
        )),
    );
    target
}

fn build_named_slice_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/NamedSliceMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class(
                    "Ltest/NamedSliceTarget;".into(),
                )]),
            ),
        )
        .unwrap();
    mixin.add_field(0x0002, "firstHits", "I");
    mixin
        .annotate_field("firstHits", "I", Annotation::new(SHADOW))
        .unwrap();
    mixin.add_field(0x0002, "secondHits", "I");
    mixin
        .annotate_field("secondHits", "I", Annotation::new(SHADOW))
        .unwrap();
    let first_hits = mixin
        .fieldref("test/NamedSliceMixin", "firstHits", "I")
        .unwrap();
    let second_hits = mixin
        .fieldref("test/NamedSliceMixin", "secondHits", "I")
        .unwrap();
    let callback_desc =
        "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    mixin.add_method(
        0x0002,
        "onFirst",
        callback_desc,
        Some(code(
            &[
                0x2a,
                0x04,
                0xb5,
                u2(first_hits)[0],
                u2(first_hits)[1],
                0xb1,
            ],
            2,
            2,
        )),
    );
    mixin.add_method(
        0x0002,
        "onSecond",
        callback_desc,
        Some(code(
            &[
                0x2a,
                0x04,
                0xb5,
                u2(second_hits)[0],
                u2(second_hits)[1],
                0xb1,
            ],
            2,
            2,
        )),
    );
    let slice_kind = "org/spongepowered/asm/mixin/injection/Slice";
    let first_slice = Annotation::new(slice_kind)
        .value("id", AnnotationValue::String("first".into()))
        .value(
            "from",
            AnnotationValue::Annotation(at(
                "FIELD",
                Some("Ltest/NamedSliceTarget;marker1:I"),
            )),
        )
        .value(
            "to",
            AnnotationValue::Annotation(at(
                "FIELD",
                Some("Ltest/NamedSliceTarget;marker2:I"),
            )),
        );
    let second_slice = Annotation::new(slice_kind)
        .value("id", AnnotationValue::String("second".into()))
        .value(
            "from",
            AnnotationValue::Annotation(at(
                "FIELD",
                Some("Ltest/NamedSliceTarget;marker2:I"),
            )),
        )
        .value(
            "to",
            AnnotationValue::Annotation(at(
                "FIELD",
                Some("Ltest/NamedSliceTarget;marker3:I"),
            )),
        );
    let slices = AnnotationValue::Array(vec![
        AnnotationValue::Annotation(first_slice),
        AnnotationValue::Annotation(second_slice),
    ]);
    mixin
        .annotate_method(
            "onFirst",
            callback_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("sliceTarget".into()))
                .value("slice", slices.clone())
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        at("INVOKE", Some("Ltest/NamedSliceTarget;helper()I"))
                            .value("slice", AnnotationValue::String("first".into())),
                    ),
                ),
        )
        .unwrap();
    mixin
        .annotate_method(
            "onSecond",
            callback_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("sliceTarget".into()))
                .value("slice", slices)
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        at("INVOKE", Some("Ltest/NamedSliceTarget;helper()I"))
                            .value("slice", AnnotationValue::String("second".into())),
                    ),
                ),
        )
        .unwrap();
    mixin
}

#[test]
fn named_and_multiple_slices_select_the_right_injection_points() {
    let mut classes = BTreeMap::new();
    classes.insert(
        "test/NamedSliceTarget".into(),
        build_named_slice_target().to_bytes().unwrap(),
    );
    classes.insert(
        "test/NamedSliceMixin".into(),
        build_named_slice_mixin().to_bytes().unwrap(),
    );
    let config = MixinConfig {
        name: "test.slices.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/NamedSliceMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/NamedSliceTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/NamedSliceTarget", "sliceTarget", "()I"),
            &[]
        )
        .unwrap(),
        I(14)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/NamedSliceTarget", "getFirstHits", "()I"),
            &[]
        )
        .unwrap(),
        I(1)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/NamedSliceTarget", "getSecondHits", "()I"),
            &[]
        )
        .unwrap(),
        I(1)
    );
}

fn build_require_target() -> ClassFile {
    let mut target = ClassFile::new("test/RequireTarget", "java/lang/Object", 0x0021).unwrap();
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    target.add_method(0x0001, "value", "()I", Some(code(&[0x04, 0xac], 1, 1)));
    target
}

fn build_require_mixin(name: &str, method: &str, require: Option<i32>, allow: Option<i32>) -> ClassFile {
    let mut mixin = ClassFile::new(name, "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class(
                    "Ltest/RequireTarget;".into(),
                )]),
            ),
        )
        .unwrap();
    let callback_desc =
        "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    mixin.add_method(0x0002, "onValue", callback_desc, Some(code(&[0xb1], 0, 2)));
    let mut annotation = Annotation::new(INJECT)
        .value("method", AnnotationValue::String(method.into()))
        .value("at", AnnotationValue::Annotation(at("HEAD", None)));
    if let Some(require) = require {
        annotation = annotation.value("require", AnnotationValue::Int(require));
    }
    if let Some(allow) = allow {
        annotation = annotation.value("allow", AnnotationValue::Int(allow));
    }
    mixin
        .annotate_method("onValue", callback_desc, annotation)
        .unwrap();
    mixin
}

#[test]
fn require_and_allow_enforce_injection_counts() {
    let mut classes = BTreeMap::new();
    classes.insert("test/RequireTarget".into(), build_require_target().to_bytes().unwrap());
    classes.insert(
        "test/AllowMixin".into(),
        build_require_mixin("test/AllowMixin", "value", None, Some(0))
            .to_bytes()
            .unwrap(),
    );
    let config = MixinConfig {
        name: "test.allow.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/AllowMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(
        report.skipped.iter().any(|entry| entry.contains("allow 0")),
        "{:?}",
        report.skipped
    );

    let mut classes = BTreeMap::new();
    classes.insert("test/RequireTarget".into(), build_require_target().to_bytes().unwrap());
    classes.insert(
        "test/RequireMissingMixin".into(),
        build_require_mixin("test/RequireMissingMixin", "missing", Some(1), None)
            .to_bytes()
            .unwrap(),
    );
    let config = MixinConfig {
        name: "test.require.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/RequireMissingMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(
        report.skipped.iter().any(|entry| entry.contains("require 1")),
        "{:?}",
        report.skipped
    );
}

fn build_ref_target() -> ClassFile {
    let mut target = ClassFile::new("test/RefTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "value", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let value_field = target.fieldref("test/RefTarget", "value", "I").unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x04,
                0xb5,
                u2(value_field)[0],
                u2(value_field)[1],
                0xb1,
            ],
            2,
            1,
        )),
    );
    target.add_method(
        0x0001,
        "run",
        "()I",
        Some(code(
            &[0x2a, 0xb4, u2(value_field)[0], u2(value_field)[1], 0xac],
            1,
            1,
        )),
    );
    target.add_method(
        0x0001,
        "getValue",
        "()I",
        Some(code(
            &[0x2a, 0xb4, u2(value_field)[0], u2(value_field)[1], 0xac],
            1,
            1,
        )),
    );
    target.add_method(0x0001, "mutate", "(I)I", Some(code(&[0x1b, 0xac], 1, 2)));
    target
}

fn build_ref_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/RefMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/RefTarget;".into())]),
            ),
        )
        .unwrap();
    mixin.add_field(0x0002, "value", "I");
    mixin.annotate_field("value", "I", Annotation::new(SHADOW)).unwrap();
    let get_ref = mixin
        .methodref(
            "com/llamalad7/mixinextras/sugar/ref/LocalIntRef",
            "get",
            "()I",
            true,
        )
        .unwrap();
    let set_ref = mixin
        .methodref(
            "com/llamalad7/mixinextras/sugar/ref/LocalIntRef",
            "set",
            "(I)V",
            true,
        )
        .unwrap();
    let mixin_value = mixin.fieldref("test/RefMixin", "value", "I").unwrap();
    let head_desc =
        "(Lcom/llamalad7/mixinextras/sugar/ref/LocalIntRef;Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    let mut head = vec![0x2b, 0x2b, 0xb9];
    head.extend_from_slice(&u2(get_ref));
    head.extend_from_slice(&[0x01, 0x00, 0x04, 0x60, 0xb9]);
    head.extend_from_slice(&u2(set_ref));
    head.extend_from_slice(&[0x02, 0x00, 0xb1]);
    mixin.add_method(0x0002, "onHead", head_desc, Some(code(&head, 4, 3)));
    mixin
        .annotate_method(
            "onHead",
            head_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("run".into()))
                .value("at", AnnotationValue::Annotation(at("HEAD", None))),
        )
        .unwrap();
    add_param_annotation(
        &mut mixin,
        "onHead",
        head_desc,
        0,
        &Annotation::new("com/llamalad7/mixinextras/sugar/Share")
            .value("value", AnnotationValue::String("counter".into())),
    );
    let return_desc =
        "(Lcom/llamalad7/mixinextras/sugar/ref/LocalIntRef;Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    let mut ret = vec![0x2a, 0x2b, 0xb9];
    ret.extend_from_slice(&u2(get_ref));
    ret.extend_from_slice(&[0x01, 0x00, 0x04, 0x60, 0xb5]);
    ret.extend_from_slice(&u2(mixin_value));
    ret.push(0xb1);
    mixin.add_method(0x0002, "onReturn", return_desc, Some(code(&ret, 4, 3)));
    mixin
        .annotate_method(
            "onReturn",
            return_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("run".into()))
                .value("at", AnnotationValue::Annotation(at("RETURN", None))),
        )
        .unwrap();
    add_param_annotation(
        &mut mixin,
        "onReturn",
        return_desc,
        0,
        &Annotation::new("com/llamalad7/mixinextras/sugar/Share")
            .value("value", AnnotationValue::String("counter".into())),
    );
    let mutate_desc =
        "(Lcom/llamalad7/mixinextras/sugar/ref/LocalIntRef;Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    let mut mutate = vec![0x2a, 0x2a, 0xb9];
    mutate.extend_from_slice(&u2(get_ref));
    mutate.extend_from_slice(&[0x01, 0x00, 0x08, 0x60, 0xb9]);
    mutate.extend_from_slice(&u2(set_ref));
    mutate.extend_from_slice(&[0x02, 0x00, 0xb1]);
    mixin.add_method(0x000a, "onMutate", mutate_desc, Some(code(&mutate, 4, 2)));
    mixin
        .annotate_method(
            "onMutate",
            mutate_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("mutate".into()))
                .value("at", AnnotationValue::Annotation(at("HEAD", None))),
        )
        .unwrap();
    add_param_annotation(
        &mut mixin,
        "onMutate",
        mutate_desc,
        0,
        &Annotation::new("com/llamalad7/mixinextras/sugar/Local")
            .value("argsOnly", AnnotationValue::Boolean(true))
            .value("index", AnnotationValue::Int(1)),
    );
    mixin
}

#[test]
fn share_and_mutable_local_refs_execute() {
    let mut classes = BTreeMap::new();
    classes.insert("test/RefTarget".into(), build_ref_target().to_bytes().unwrap());
    classes.insert("test/RefMixin".into(), build_ref_mixin().to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.ref.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/RefMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/RefTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/RefTarget", "run", "()I"), &[])
            .unwrap(),
        I(1)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/RefTarget", "getValue", "()I"), &[])
            .unwrap(),
        I(2)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/RefTarget", "mutate", "(I)I"),
            &[I(1)]
        )
        .unwrap(),
        I(6)
    );
}

fn build_wrap_helper() -> ClassFile {
    let mut helper = ClassFile::new("test/WrapHelper", "java/lang/Object", 0x0021).unwrap();
    helper.add_field(0x0002, "x", "I");
    let object_init = helper
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let x_field = helper.fieldref("test/WrapHelper", "x", "I").unwrap();
    helper.add_method(
        0x0001,
        "<init>",
        "(I)V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x1b,
                0xb5,
                u2(x_field)[0],
                u2(x_field)[1],
                0xb1,
            ],
            2,
            2,
        )),
    );
    helper.add_method(
        0x0001,
        "get",
        "()I",
        Some(code(
            &[0x2a, 0xb4, u2(x_field)[0], u2(x_field)[1], 0xac],
            1,
            1,
        )),
    );
    helper
}

fn build_wrap_target() -> ClassFile {
    let mut target = ClassFile::new("test/WrapTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "value", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let value_field = target.fieldref("test/WrapTarget", "value", "I").unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x08,
                0xb5,
                u2(value_field)[0],
                u2(value_field)[1],
                0xb1,
            ],
            2,
            1,
        )),
    );
    let helper_a = target
        .methodref("test/WrapTarget", "helperA", "()I", false)
        .unwrap();
    let helper_b = target
        .methodref("test/WrapTarget", "helperB", "()I", false)
        .unwrap();
    target.add_method(0x0009, "helperA", "()I", Some(code(&[0x04, 0xac], 1, 0)));
    target.add_method(0x0009, "helperB", "()I", Some(code(&[0x05, 0xac], 1, 0)));
    target.add_method(
        0x0009,
        "multi",
        "()I",
        Some(code(
            &[
                0xb8,
                u2(helper_a)[0],
                u2(helper_a)[1],
                0xb8,
                u2(helper_b)[0],
                u2(helper_b)[1],
                0x60,
                0xac,
            ],
            2,
            0,
        )),
    );
    target.add_method(
        0x0009,
        "chain",
        "()I",
        Some(code(
            &[0xb8, u2(helper_a)[0], u2(helper_a)[1], 0xac],
            1,
            0,
        )),
    );
    target.add_method(
        0x0001,
        "fieldRun",
        "()I",
        Some(code(
            &[0x2a, 0xb4, u2(value_field)[0], u2(value_field)[1], 0xac],
            1,
            1,
        )),
    );
    target.add_method(0x0001, "constRun", "()I", Some(code(&[0x10, 42, 0xac], 1, 1)));
    let helper_init = target
        .methodref("test/WrapHelper", "<init>", "(I)V", false)
        .unwrap();
    let helper_get = target
        .methodref("test/WrapHelper", "get", "()I", false)
        .unwrap();
    let helper_class = target.class("test/WrapHelper").unwrap();
    target.add_method(
        0x0001,
        "newRun",
        "()I",
        Some(code(
            &[
                0xbb,
                u2(helper_class)[0],
                u2(helper_class)[1],
                0x59,
                0x10,
                7,
                0xb7,
                u2(helper_init)[0],
                u2(helper_init)[1],
                0xb6,
                u2(helper_get)[0],
                u2(helper_get)[1],
                0xac,
            ],
            3,
            1,
        )),
    );
    target
}

fn build_wrap_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/WrapMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/WrapTarget;".into())]),
            ),
        )
        .unwrap();
    let operation_call = mixin
        .methodref(
            "com/llamalad7/mixinextras/injector/wrapoperation/Operation",
            "call",
            "([Ljava/lang/Object;)Ljava/lang/Object;",
            true,
        )
        .unwrap();
    let object_class = mixin.class("java/lang/Object").unwrap();
    let integer_class = mixin.class("java/lang/Integer").unwrap();
    let integer_value = mixin
        .methodref("java/lang/Integer", "intValue", "()I", false)
        .unwrap();
    let integer_box = mixin
        .methodref("java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;", false)
        .unwrap();
    let wrap_helper_class = mixin.class("test/WrapHelper").unwrap();
    let wrap_helper_init = mixin
        .methodref("test/WrapHelper", "<init>", "(I)V", false)
        .unwrap();
    let wrap_helper_get = mixin
        .methodref("test/WrapHelper", "get", "()I", false)
        .unwrap();
    let wrap_operation = "com/llamalad7/mixinextras/injector/wrapoperation/WrapOperation";
    let operation_desc = "Lcom/llamalad7/mixinextras/injector/wrapoperation/Operation;";
    let mut wrap_const = vec![0x2a, 0x03, 0xbd];
    wrap_const.extend_from_slice(&u2(object_class));
    wrap_const.extend_from_slice(&[0xb9]);
    wrap_const.extend_from_slice(&u2(operation_call));
    wrap_const.extend_from_slice(&[0x02, 0x00, 0xc0]);
    wrap_const.extend_from_slice(&u2(integer_class));
    wrap_const.push(0xb6);
    wrap_const.extend_from_slice(&u2(integer_value));
    wrap_const.extend_from_slice(&[0x11, 0x03, 0xe8, 0x60, 0xac]);
    let wrap_const_desc = format!("({operation_desc})I");
    mixin.add_method(0x000a, "wrapConst", &wrap_const_desc, Some(code(&wrap_const, 4, 1)));
    mixin
        .annotate_method(
            "wrapConst",
            &wrap_const_desc,
            Annotation::new(wrap_operation)
                .value("method", AnnotationValue::String("constRun".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        Annotation::new(AT)
                            .value("value", AnnotationValue::String("CONSTANT".into()))
                            .value(
                                "args",
                                AnnotationValue::Array(vec![AnnotationValue::String(
                                    "intValue=42".into(),
                                )]),
                            ),
                    ),
                ),
        )
        .unwrap();
    let mut wrap_multi = vec![0x2a, 0x03, 0xbd];
    wrap_multi.extend_from_slice(&u2(object_class));
    wrap_multi.extend_from_slice(&[0xb9]);
    wrap_multi.extend_from_slice(&u2(operation_call));
    wrap_multi.extend_from_slice(&[0x02, 0x00, 0xc0]);
    wrap_multi.extend_from_slice(&u2(integer_class));
    wrap_multi.push(0xb6);
    wrap_multi.extend_from_slice(&u2(integer_value));
    wrap_multi.extend_from_slice(&[0x10, 100, 0x60, 0xac]);
    mixin.add_method(0x000a, "wrapMulti", &wrap_const_desc, Some(code(&wrap_multi, 4, 1)));
    mixin
        .annotate_method(
            "wrapMulti",
            &wrap_const_desc,
            Annotation::new(wrap_operation)
                .value("method", AnnotationValue::String("multi".into()))
                .value(
                    "at",
                    AnnotationValue::Array(vec![
                        AnnotationValue::Annotation(at("INVOKE", Some("Ltest/WrapTarget;helperA()I"))),
                        AnnotationValue::Annotation(at("INVOKE", Some("Ltest/WrapTarget;helperB()I"))),
                    ]),
                ),
        )
        .unwrap();
    let mut wrap_chain1 = vec![0x2a, 0x03, 0xbd];
    wrap_chain1.extend_from_slice(&u2(object_class));
    wrap_chain1.extend_from_slice(&[0xb9]);
    wrap_chain1.extend_from_slice(&u2(operation_call));
    wrap_chain1.extend_from_slice(&[0x02, 0x00, 0xc0]);
    wrap_chain1.extend_from_slice(&u2(integer_class));
    wrap_chain1.push(0xb6);
    wrap_chain1.extend_from_slice(&u2(integer_value));
    wrap_chain1.extend_from_slice(&[0x10, 10, 0x60, 0xac]);
    mixin.add_method(0x000a, "wrapChain1", &wrap_const_desc, Some(code(&wrap_chain1, 4, 1)));
    mixin
        .annotate_method(
            "wrapChain1",
            &wrap_const_desc,
            Annotation::new(wrap_operation)
                .value("method", AnnotationValue::String("chain".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at("INVOKE", Some("Ltest/WrapTarget;helperA()I"))),
                ),
        )
        .unwrap();
    let mut wrap_chain2 = vec![0x2a, 0x03, 0xbd];
    wrap_chain2.extend_from_slice(&u2(object_class));
    wrap_chain2.extend_from_slice(&[0xb9]);
    wrap_chain2.extend_from_slice(&u2(operation_call));
    wrap_chain2.extend_from_slice(&[0x02, 0x00, 0xc0]);
    wrap_chain2.extend_from_slice(&u2(integer_class));
    wrap_chain2.push(0xb6);
    wrap_chain2.extend_from_slice(&u2(integer_value));
    wrap_chain2.extend_from_slice(&[0x05, 0x68, 0xac]);
    mixin.add_method(0x000a, "wrapChain2", &wrap_const_desc, Some(code(&wrap_chain2, 4, 1)));
    mixin
        .annotate_method(
            "wrapChain2",
            &wrap_const_desc,
            Annotation::new(wrap_operation)
                .value("method", AnnotationValue::String("chain".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at("INVOKE", Some("Ltest/WrapTarget;helperA()I"))),
                ),
        )
        .unwrap();
    let wrap_field_desc = format!("(Ltest/WrapTarget;{operation_desc})I");
    let mut wrap_field = vec![0x2b, 0x04, 0xbd];
    wrap_field.extend_from_slice(&u2(object_class));
    wrap_field.extend_from_slice(&[0x59, 0x03, 0x2a, 0x53, 0xb9]);
    wrap_field.extend_from_slice(&u2(operation_call));
    wrap_field.extend_from_slice(&[0x02, 0x00, 0xc0]);
    wrap_field.extend_from_slice(&u2(integer_class));
    wrap_field.push(0xb6);
    wrap_field.extend_from_slice(&u2(integer_value));
    wrap_field.extend_from_slice(&[0x10, 50, 0x60, 0xac]);
    mixin.add_method(0x000a, "wrapField", &wrap_field_desc, Some(code(&wrap_field, 5, 2)));
    mixin
        .annotate_method(
            "wrapField",
            &wrap_field_desc,
            Annotation::new(wrap_operation)
                .value("method", AnnotationValue::String("fieldRun".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at("FIELD", Some("Ltest/WrapTarget;value:I"))),
                ),
        )
        .unwrap();
    let wrap_new_desc = format!("(I{operation_desc})Ltest/WrapHelper;");
    let mut wrap_new = vec![0xbb];
    wrap_new.extend_from_slice(&u2(wrap_helper_class));
    wrap_new.extend_from_slice(&[0x59, 0x2b, 0x04, 0xbd]);
    wrap_new.extend_from_slice(&u2(object_class));
    wrap_new.extend_from_slice(&[0x59, 0x03, 0x1a, 0xb8]);
    wrap_new.extend_from_slice(&u2(integer_box));
    wrap_new.extend_from_slice(&[0x53, 0xb9]);
    wrap_new.extend_from_slice(&u2(operation_call));
    wrap_new.extend_from_slice(&[0x02, 0x00, 0xc0]);
    wrap_new.extend_from_slice(&u2(wrap_helper_class));
    wrap_new.push(0xb6);
    wrap_new.extend_from_slice(&u2(wrap_helper_get));
    wrap_new.extend_from_slice(&[0x10, 100, 0x60, 0xb7]);
    wrap_new.extend_from_slice(&u2(wrap_helper_init));
    wrap_new.push(0xb0);
    mixin.add_method(0x000a, "wrapNew", &wrap_new_desc, Some(code(&wrap_new, 6, 2)));
    mixin
        .annotate_method(
            "wrapNew",
            &wrap_new_desc,
            Annotation::new(wrap_operation)
                .value("method", AnnotationValue::String("newRun".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at("NEW", Some("Ltest/WrapHelper;"))),
                ),
        )
        .unwrap();
    mixin
}

#[test]
fn wrap_operation_new_field_constant_multi_and_chaining_execute() {
    let mut classes = BTreeMap::new();
    classes.insert("test/WrapHelper".into(), build_wrap_helper().to_bytes().unwrap());
    classes.insert("test/WrapTarget".into(), build_wrap_target().to_bytes().unwrap());
    classes.insert("test/WrapMixin".into(), build_wrap_mixin().to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.wrap.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/WrapMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/WrapTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/WrapTarget", "newRun", "()I"), &[])
            .unwrap(),
        I(107)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/WrapTarget", "fieldRun", "()I"), &[])
            .unwrap(),
        I(55)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/WrapTarget", "constRun", "()I"), &[])
            .unwrap(),
        I(1042)
    );
    assert_eq!(
        vm.call_static(&mut host, &Method::new("test/WrapTarget", "multi", "()I"), &[])
            .unwrap(),
        I(203)
    );
    assert_eq!(
        vm.call_static(&mut host, &Method::new("test/WrapTarget", "chain", "()I"), &[])
            .unwrap(),
        I(22)
    );
}

fn build_expr_target() -> ClassFile {
    let mut target = ClassFile::new("test/ExprTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "value", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let value_field = target.fieldref("test/ExprTarget", "value", "I").unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x08,
                0xb5,
                u2(value_field)[0],
                u2(value_field)[1],
                0xb1,
            ],
            2,
            1,
        )),
    );
    target.add_method(
        0x0001,
        "run",
        "()I",
        Some(code(
            &[0x2a, 0xb4, u2(value_field)[0], u2(value_field)[1], 0xac],
            1,
            1,
        )),
    );
    target.add_method(
        0x0001,
        "addRun",
        "()I",
        Some(code(
            &[
                0x2a,
                0xb4,
                u2(value_field)[0],
                u2(value_field)[1],
                0x08,
                0x60,
                0xac,
            ],
            2,
            1,
        )),
    );
    let helper = target
        .methodref("test/ExprTarget", "helper", "()I", false)
        .unwrap();
    target.add_method(0x0001, "helper", "()I", Some(code(&[0x10, 7, 0xac], 1, 1)));
    target.add_method(
        0x0001,
        "callHelper",
        "()I",
        Some(code(
            &[0x2a, 0xb6, u2(helper)[0], u2(helper)[1], 0xac],
            1,
            1,
        )),
    );
    let helper_init = target
        .methodref("test/WrapHelper", "<init>", "(I)V", false)
        .unwrap();
    let helper_get = target
        .methodref("test/WrapHelper", "get", "()I", false)
        .unwrap();
    let helper_class = target.class("test/WrapHelper").unwrap();
    target.add_method(
        0x0001,
        "newRun",
        "()I",
        Some(code(
            &[
                0xbb,
                u2(helper_class)[0],
                u2(helper_class)[1],
                0x59,
                0x10,
                7,
                0xb7,
                u2(helper_init)[0],
                u2(helper_init)[1],
                0xb6,
                u2(helper_get)[0],
                u2(helper_get)[1],
                0xac,
            ],
            3,
            1,
        )),
    );
    for name in ["newRunCtor", "newRunWrapCtor"] {
        target.add_method(
            0x0001,
            name,
            "()I",
            Some(code(
                &[
                    0xbb,
                    u2(helper_class)[0],
                    u2(helper_class)[1],
                    0x59,
                    0x10,
                    7,
                    0xb7,
                    u2(helper_init)[0],
                    u2(helper_init)[1],
                    0xb6,
                    u2(helper_get)[0],
                    u2(helper_get)[1],
                    0xac,
                ],
                3,
                1,
            )),
        );
    }
    target
}

fn build_expr_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/ExprMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/ExprTarget;".into())]),
            ),
        )
        .unwrap();
    let definition = "com/llamalad7/mixinextras/expression/Definition";
    let expression = "com/llamalad7/mixinextras/expression/Expression";
    let modify_expression = "com/llamalad7/mixinextras/injector/ModifyExpressionValue";
    mixin.add_method(0x000a, "modifyField", "(I)I", Some(code(&[0x1a, 0x10, 100, 0x60, 0xac], 2, 1)));
    mixin
        .annotate_method(
            "modifyField",
            "(I)I",
            Annotation::new(modify_expression)
                .value("method", AnnotationValue::String("run".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        Annotation::new(AT)
                            .value("value", AnnotationValue::String("MIXINEXTRAS:EXPRESSION".into()))
                            .value("id", AnnotationValue::String("fieldExpr".into())),
                    ),
                ),
        )
        .unwrap();
    mixin
        .annotate_method(
            "modifyField",
            "(I)I",
            Annotation::new(definition)
                .value("id", AnnotationValue::String("valueField".into()))
                .value("field", AnnotationValue::String("Ltest/ExprTarget;value:I".into())),
        )
        .unwrap();
    mixin
        .annotate_method(
            "modifyField",
            "(I)I",
            Annotation::new(expression)
                .value("id", AnnotationValue::String("fieldExpr".into()))
                .value("value", AnnotationValue::String("this.valueField".into())),
        )
        .unwrap();
    mixin.add_method(0x000a, "modifyAdd", "(I)I", Some(code(&[0x1a, 0x10, 100, 0x60, 0xac], 2, 1)));
    mixin
        .annotate_method(
            "modifyAdd",
            "(I)I",
            Annotation::new(modify_expression)
                .value("method", AnnotationValue::String("addRun".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        Annotation::new(AT)
                            .value("value", AnnotationValue::String("MIXINEXTRAS:EXPRESSION".into()))
                            .value("id", AnnotationValue::String("addExpr".into())),
                    ),
                ),
        )
        .unwrap();
    mixin
        .annotate_method(
            "modifyAdd",
            "(I)I",
            Annotation::new(definition)
                .value("id", AnnotationValue::String("valueField".into()))
                .value("field", AnnotationValue::String("Ltest/ExprTarget;value:I".into())),
        )
        .unwrap();
    mixin
        .annotate_method(
            "modifyAdd",
            "(I)I",
            Annotation::new(expression)
                .value("id", AnnotationValue::String("addExpr".into()))
                .value("value", AnnotationValue::String("@(this.valueField) + ?".into())),
        )
        .unwrap();
    mixin.add_method(0x000a, "modifyCall", "(I)I", Some(code(&[0x1a, 0x11, 0x00, 200, 0x60, 0xac], 2, 1)));
    mixin
        .annotate_method(
            "modifyCall",
            "(I)I",
            Annotation::new(modify_expression)
                .value("method", AnnotationValue::String("callHelper".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(
                        Annotation::new(AT)
                            .value("value", AnnotationValue::String("MIXINEXTRAS:EXPRESSION".into()))
                            .value("id", AnnotationValue::String("callExpr".into())),
                    ),
                ),
        )
        .unwrap();
    mixin
        .annotate_method(
            "modifyCall",
            "(I)I",
            Annotation::new(definition)
                .value("id", AnnotationValue::String("helperCall".into()))
                .value("method", AnnotationValue::String("Ltest/ExprTarget;helper()I".into())),
        )
        .unwrap();
    mixin
        .annotate_method(
            "modifyCall",
            "(I)I",
            Annotation::new(expression)
                .value("id", AnnotationValue::String("callExpr".into()))
                .value("value", AnnotationValue::String("this.helperCall()".into())),
        )
        .unwrap();
    let helper_init = mixin
        .methodref("test/WrapHelper", "<init>", "(I)V", false)
        .unwrap();
    let helper_class = mixin.class("test/WrapHelper").unwrap();
    let redirect_new_desc = "(I)Ltest/WrapHelper;";
    let mut redirect_new = vec![0xbb];
    redirect_new.extend_from_slice(&u2(helper_class));
    redirect_new.extend_from_slice(&[0x59, 0x1a, 0x10, 50, 0x60, 0xb7]);
    redirect_new.extend_from_slice(&u2(helper_init));
    redirect_new.push(0xb0);
    mixin.add_method(0x000a, "redirectNew", redirect_new_desc, Some(code(&redirect_new, 4, 1)));
    mixin
        .annotate_method(
            "redirectNew",
            redirect_new_desc,
            Annotation::new(REDIRECT)
                .value("method", AnnotationValue::String("newRun".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at("NEW", Some("Ltest/WrapHelper;"))),
                ),
        )
        .unwrap();
    let mut redirect_ctor = vec![0xbb];
    redirect_ctor.extend_from_slice(&u2(helper_class));
    redirect_ctor.extend_from_slice(&[0x59, 0x1a, 0x10, 100, 0x60, 0xb7]);
    redirect_ctor.extend_from_slice(&u2(helper_init));
    redirect_ctor.push(0xb0);
    mixin.add_method(0x000a, "redirectCtor", redirect_new_desc, Some(code(&redirect_ctor, 4, 2)));
    mixin
        .annotate_method(
            "redirectCtor",
            redirect_new_desc,
            Annotation::new(REDIRECT)
                .value("method", AnnotationValue::String("newRunCtor".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at(
                        "INVOKE",
                        Some("Ltest/WrapHelper;<init>(I)V"),
                    )),
                ),
        )
        .unwrap();
    let operation_call = mixin
        .methodref(
            "com/llamalad7/mixinextras/injector/wrapoperation/Operation",
            "call",
            "([Ljava/lang/Object;)Ljava/lang/Object;",
            true,
        )
        .unwrap();
    let object_class = mixin.class("java/lang/Object").unwrap();
    let integer_box = mixin
        .methodref("java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;", false)
        .unwrap();
    let helper_get = mixin
        .methodref("test/WrapHelper", "get", "()I", false)
        .unwrap();
    let wrap_ctor_desc = "(ILcom/llamalad7/mixinextras/injector/wrapoperation/Operation;)Ltest/WrapHelper;";
    let mut wrap_ctor = vec![0x2b, 0x04, 0xbd];
    wrap_ctor.extend_from_slice(&u2(object_class));
    wrap_ctor.extend_from_slice(&[0x59, 0x03, 0x1a, 0xb8]);
    wrap_ctor.extend_from_slice(&u2(integer_box));
    wrap_ctor.extend_from_slice(&[0x53, 0xb9]);
    wrap_ctor.extend_from_slice(&u2(operation_call));
    wrap_ctor.extend_from_slice(&[0x02, 0x00, 0xc0]);
    wrap_ctor.extend_from_slice(&u2(helper_class));
    wrap_ctor.push(0xb6);
    wrap_ctor.extend_from_slice(&u2(helper_get));
    wrap_ctor.extend_from_slice(&[0x11, 0x03, 0xe8, 0x60, 0x3d, 0xbb]);
    wrap_ctor.extend_from_slice(&u2(helper_class));
    wrap_ctor.extend_from_slice(&[0x59, 0x1c, 0xb7]);
    wrap_ctor.extend_from_slice(&u2(helper_init));
    wrap_ctor.push(0xb0);
    mixin.add_method(0x000a, "wrapCtor", wrap_ctor_desc, Some(code(&wrap_ctor, 4, 3)));
    mixin
        .annotate_method(
            "wrapCtor",
            wrap_ctor_desc,
            Annotation::new("com/llamalad7/mixinextras/injector/wrapoperation/WrapOperation")
                .value("method", AnnotationValue::String("newRunWrapCtor".into()))
                .value(
                    "at",
                    AnnotationValue::Annotation(at(
                        "INVOKE",
                        Some("Ltest/WrapHelper;<init>(I)V"),
                    )),
                ),
        )
        .unwrap();
    mixin
}

#[test]
fn expression_and_redirect_new_execute() {
    let mut classes = BTreeMap::new();
    classes.insert("test/WrapHelper".into(), build_wrap_helper().to_bytes().unwrap());
    classes.insert("test/ExprTarget".into(), build_expr_target().to_bytes().unwrap());
    classes.insert("test/ExprMixin".into(), build_expr_mixin().to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.expr.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/ExprMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/ExprTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExprTarget", "run", "()I"), &[])
            .unwrap(),
        I(105)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExprTarget", "addRun", "()I"), &[])
            .unwrap(),
        I(110)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExprTarget", "callHelper", "()I"), &[])
            .unwrap(),
        I(207)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExprTarget", "newRun", "()I"), &[])
            .unwrap(),
        I(57)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExprTarget", "newRunCtor", "()I"), &[])
            .unwrap(),
        I(107)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/ExprTarget", "newRunWrapCtor", "()I"), &[])
            .unwrap(),
        I(1007)
    );
}

fn at_args(value: &str, args: &[&str]) -> Annotation {
    Annotation::new(AT)
        .value("value", AnnotationValue::String(value.into()))
        .value(
            "args",
            AnnotationValue::Array(
                args.iter()
                    .map(|arg| AnnotationValue::String((*arg).into()))
                    .collect(),
            ),
        )
}

fn build_slice2_target() -> ClassFile {
    let mut target = ClassFile::new("test/Slice2Target", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "hits", "I");
    let hits_field = target.fieldref("test/Slice2Target", "hits", "I").unwrap();
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    target.add_method(
        0x0001,
        "run",
        "()I",
        Some(code(
            &[0x04, 0x05, 0x60, 0x06, 0x60, 0xac],
            2,
            1,
        )),
    );
    target.add_method(
        0x0001,
        "branchy",
        "(I)I",
        Some(code(
            &[0x1b, 0x99, 0x00, 0x05, 0x04, 0xac, 0x05, 0xac],
            1,
            2,
        )),
    );
    target.add_method(0x0001, "surrogateRun", "()I", Some(code(&[0x08, 0xac], 1, 1)));
    target.add_method(
        0x0001,
        "getHits",
        "()I",
        Some(code(
            &[0x2a, 0xb4, u2(hits_field)[0], u2(hits_field)[1], 0xac],
            1,
            1,
        )),
    );
    target
}

fn build_slice2_mixin(group_min: i32, group_max: i32) -> ClassFile {
    let mut mixin = ClassFile::new("test/Slice2Mixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/Slice2Target;".into())]),
            ),
        )
        .unwrap();
    mixin.add_field(0x0002, "hits", "I");
    mixin.annotate_field("hits", "I", Annotation::new(SHADOW)).unwrap();
    let hits_field = mixin.fieldref("test/Slice2Mixin", "hits", "I").unwrap();
    let bump = |mixin: &mut ClassFile, name: &str, desc: &str, annotation: Annotation| {
        let mut bytes = vec![0x2a, 0x2a, 0xb4];
        bytes.extend_from_slice(&u2(hits_field));
        bytes.extend_from_slice(&[0x04, 0x60, 0xb5]);
        bytes.extend_from_slice(&u2(hits_field));
        bytes.push(0xb1);
        mixin.add_method(0x0002, name, desc, Some(code(&bytes, 3, 2)));
        mixin.annotate_method(name, desc, annotation).unwrap();
    };
    let cir_desc = "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    let slice_const = Annotation::new("org/spongepowered/asm/mixin/injection/Slice")
        .value(
            "from",
            AnnotationValue::Annotation(at_args("CONSTANT", &["intValue=2"])),
        )
        .value(
            "to",
            AnnotationValue::Annotation(at_args("CONSTANT", &["intValue=3"])),
        );
    bump(
        &mut mixin,
        "onConst",
        cir_desc,
        Annotation::new(INJECT)
            .value("method", AnnotationValue::String("run".into()))
            .value("slice", AnnotationValue::Annotation(slice_const))
            .value(
                "at",
                AnnotationValue::Annotation(at_args("CONSTANT", &["intValue=2"])),
            ),
    );
    mixin
        .annotate_method(
            "onConst",
            cir_desc,
            Annotation::new("org/spongepowered/asm/mixin/injection/Group")
                .value("name", AnnotationValue::String("g".into()))
                .value("min", AnnotationValue::Int(group_min))
                .value("max", AnnotationValue::Int(group_max)),
        )
        .unwrap();
    let jump_at = Annotation::new(AT)
        .value("value", AnnotationValue::String("JUMP".into()))
        .value("opcode", AnnotationValue::Int(153));
    let slice_jump = Annotation::new("org/spongepowered/asm/mixin/injection/Slice")
        .value("from", AnnotationValue::Annotation(jump_at.clone()))
        .value("to", AnnotationValue::Annotation(jump_at.clone()));
    bump(
        &mut mixin,
        "onJump",
        cir_desc,
        Annotation::new(INJECT)
            .value("method", AnnotationValue::String("branchy".into()))
            .value("slice", AnnotationValue::Annotation(slice_jump))
            .value("at", AnnotationValue::Annotation(jump_at)),
    );
    let primary_desc =
        "(ILorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    mixin.add_method(0x0002, "onSurrogate", primary_desc, Some(code(&[0xb1], 0, 3)));
    mixin
        .annotate_method(
            "onSurrogate",
            primary_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("surrogateRun".into()))
                .value("at", AnnotationValue::Annotation(at("HEAD", None))),
        )
        .unwrap();
    let surrogate_desc =
        "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    let mut surrogate = vec![0x2a, 0x2a, 0xb4];
    surrogate.extend_from_slice(&u2(hits_field));
    surrogate.extend_from_slice(&[0x04, 0x60, 0xb5]);
    surrogate.extend_from_slice(&u2(hits_field));
    surrogate.push(0xb1);
    mixin.add_method(0x0002, "onSurrogate", surrogate_desc, Some(code(&surrogate, 3, 2)));
    mixin
        .annotate_method(
            "onSurrogate",
            surrogate_desc,
            Annotation::new("org/spongepowered/asm/mixin/injection/Surrogate"),
        )
        .unwrap();
    mixin
}

#[test]
fn slice_constant_jump_surrogate_and_group_execute() {
    let mut classes = BTreeMap::new();
    classes.insert("test/Slice2Target".into(), build_slice2_target().to_bytes().unwrap());
    classes.insert("test/Slice2Mixin".into(), build_slice2_mixin(1, 1).to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.slice2.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/Slice2Mixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/Slice2Target", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Slice2Target", "run", "()I"), &[])
            .unwrap(),
        I(6)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/Slice2Target", "branchy", "(I)I"),
            &[I(0)]
        )
        .unwrap(),
        I(2)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Slice2Target", "surrogateRun", "()I"), &[])
            .unwrap(),
        I(5)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/Slice2Target", "getHits", "()I"), &[])
            .unwrap(),
        I(3)
    );
}

#[test]
fn group_and_wrap_method_boundaries_report_diagnostics() {
    let mut classes = BTreeMap::new();
    classes.insert("test/Slice2Target".into(), build_slice2_target().to_bytes().unwrap());
    classes.insert("test/Slice2Mixin".into(), build_slice2_mixin(2, 2).to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.slice2.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/Slice2Mixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(
        report
            .skipped
            .iter()
            .any(|message| message.contains("injector group g expected 2 invocation(s)")),
        "{:?}",
        report.skipped
    );

    let mut classes = BTreeMap::new();
    classes.insert("test/WrapTarget".into(), build_wrap_target().to_bytes().unwrap());
    let mut mixin = ClassFile::new("test/WrapInitMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class(
                    "Ltest/WrapTarget;".into(),
                )]),
            ),
        )
        .unwrap();
    let handler_desc = "(Lcom/llamalad7/mixinextras/injector/wrapoperation/Operation;)V";
    mixin.add_method(0x0002, "wrapInit", handler_desc, Some(code(&[0xb1], 0, 2)));
    mixin
        .annotate_method(
            "wrapInit",
            handler_desc,
            Annotation::new("com/llamalad7/mixinextras/injector/wrapmethod/WrapMethod")
                .value("method", AnnotationValue::String("<init>".into())),
        )
        .unwrap();
    classes.insert("test/WrapInitMixin".into(), mixin.to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.wrapinit.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/WrapInitMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(
        report
            .skipped
            .iter()
            .any(|message| message.contains("wrap method cannot target constructors")),
        "{:?}",
        report.skipped
    );
}

fn build_soft_iface() -> ClassFile {
    let mut iface = ClassFile::new("test/SoftIface", "java/lang/Object", 0x0601).unwrap();
    iface.add_method(0x0401, "foo", "()I", None);
    iface.add_method(0x0401, "bar", "()I", None);
    iface
}

fn build_intrinsic_target() -> ClassFile {
    let mut target = ClassFile::new("test/IntrinsicTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "value", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    let value_field = target.fieldref("test/IntrinsicTarget", "value", "I").unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(
            &[
                0x2a,
                0xb7,
                u2(object_init)[0],
                u2(object_init)[1],
                0x2a,
                0x04,
                0xb5,
                u2(value_field)[0],
                u2(value_field)[1],
                0xb1,
            ],
            2,
            1,
        )),
    );
    target.add_method(0x0001, "foo", "()I", Some(code(&[0x04, 0xac], 1, 1)));
    target.add_method(0x0001, "bar", "()I", Some(code(&[0x05, 0xac], 1, 1)));
    target.add_method(
        0x0001,
        "getValue",
        "()I",
        Some(code(
            &[0x2a, 0xb4, u2(value_field)[0], u2(value_field)[1], 0xac],
            1,
            1,
        )),
    );
    target
}

fn build_intrinsic_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/IntrinsicMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class(
                    "Ltest/IntrinsicTarget;".into(),
                )]),
            ),
        )
        .unwrap();
    mixin
        .annotate_class(
            Annotation::new(IMPLEMENTS).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Annotation(
                    Annotation::new(INTERFACE)
                        .value("iface", AnnotationValue::Class("Ltest/SoftIface;".into()))
                        .value("prefix", AnnotationValue::String("int$".into()))
                        .value("unique", AnnotationValue::Boolean(true)),
                )]),
            ),
        )
        .unwrap();
    mixin.add_method(0x0001, "int$foo", "()I", Some(code(&[0x10, 9, 0xac], 1, 1)));
    mixin
        .annotate_method(
            "int$foo",
            "()I",
            Annotation::new("org/spongepowered/asm/mixin/Intrinsic")
                .value("displace", AnnotationValue::Boolean(true)),
        )
        .unwrap();
    mixin.add_method(0x0001, "int$bar", "()I", Some(code(&[0x10, 7, 0xac], 1, 1)));
    mixin
}

#[test]
fn intrinsic_interface_unique_and_cross_mixin_final_execute() {
    let mut classes = BTreeMap::new();
    classes.insert("test/SoftIface".into(), build_soft_iface().to_bytes().unwrap());
    classes.insert("test/IntrinsicTarget".into(), build_intrinsic_target().to_bytes().unwrap());
    classes.insert("test/IntrinsicMixin".into(), build_intrinsic_mixin().to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.intrinsic.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/IntrinsicMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/IntrinsicTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/IntrinsicTarget", "foo", "()I"), &[])
            .unwrap(),
        I(9)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/IntrinsicTarget", "nclr$displaced$foo", "()I"),
            &[]
        )
        .unwrap(),
        I(1)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/IntrinsicTarget", "bar", "()I"), &[])
            .unwrap(),
        I(2)
    );

    let mut final_classes = BTreeMap::new();
    let mut final_target = ClassFile::new("test/FinalTarget", "java/lang/Object", 0x0021).unwrap();
    let object_init = final_target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    final_target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    final_target.add_method(0x0001, "run", "()I", Some(code(&[0x04, 0xac], 1, 1)));
    final_classes.insert("test/FinalTarget".into(), final_target.to_bytes().unwrap());
    let mut final_a = ClassFile::new("test/FinalMixinA", "java/lang/Object", 0x0421).unwrap();
    final_a
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/FinalTarget;".into())]),
            ),
        )
        .unwrap();
    final_a.add_method(0x0001, "run", "()I", Some(code(&[0x05, 0xac], 1, 1)));
    final_a
        .annotate_method("run", "()I", Annotation::new(OVERWRITE))
        .unwrap();
    final_a
        .annotate_method("run", "()I", Annotation::new(FINAL))
        .unwrap();
    final_classes.insert("test/FinalMixinA".into(), final_a.to_bytes().unwrap());
    let mut final_b = ClassFile::new("test/FinalMixinB", "java/lang/Object", 0x0421).unwrap();
    final_b
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/FinalTarget;".into())]),
            ),
        )
        .unwrap();
    let cir_desc = "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    final_b.add_method(0x0002, "onRun", cir_desc, Some(code(&[0xb1], 0, 2)));
    final_b
        .annotate_method(
            "onRun",
            cir_desc,
            Annotation::new(INJECT)
                .value("method", AnnotationValue::String("run".into()))
                .value("at", AnnotationValue::Annotation(at("HEAD", None))),
        )
        .unwrap();
    final_classes.insert("test/FinalMixinB".into(), final_b.to_bytes().unwrap());
    let final_config = MixinConfig {
        name: "test.final.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/FinalMixinA".into(), "test/FinalMixinB".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut final_classes, &[final_config]);
    assert!(
        report
            .skipped
            .iter()
            .any(|entry| entry.contains("cannot inject into @Final method")),
        "{:?}",
        report.skipped
    );
    let mut pool = Classes::default();
    for bytes in final_classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/FinalTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/FinalTarget", "run", "()I"), &[])
            .unwrap(),
        I(2)
    );
}

fn build_desc_target() -> ClassFile {
    let mut target = ClassFile::new("test/DescTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0009, "hits", "I");
    let hits_field = target.fieldref("test/DescTarget", "hits", "I").unwrap();
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    let metafactory = target
        .methodref(
            "java/lang/invoke/LambdaMetafactory",
            "metafactory",
            "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;",
            false,
        )
        .unwrap();
    let bootstrap_handle = target.method_handle(6, metafactory).unwrap();
    let sam_type = target.method_type("(I)I").unwrap();
    let impl_ref = target
        .methodref("test/DescTarget", "lambda$run$0", "(I)I", false)
        .unwrap();
    let impl_handle = target.method_handle(6, impl_ref).unwrap();
    let instantiated_type = target.method_type("(I)I").unwrap();
    let bootstrap = target
        .add_bootstrap_method(bootstrap_handle, &[sam_type, impl_handle, instantiated_type])
        .unwrap();
    let indy = target
        .invoke_dynamic(
            bootstrap,
            "applyAsInt",
            "()Ljava/util/function/IntUnaryOperator;",
        )
        .unwrap();
    let apply_ref = target
        .methodref("java/util/function/IntUnaryOperator", "applyAsInt", "(I)I", true)
        .unwrap();
    target.add_method(
        0x0001,
        "run",
        "()I",
        Some(code(
            &[
                0xba,
                u2(indy)[0],
                u2(indy)[1],
                0x00,
                0x00,
                0x4c,
                0x2b,
                0x08,
                0xb9,
                u2(apply_ref)[0],
                u2(apply_ref)[1],
                0x02,
                0x00,
                0xac,
            ],
            2,
            2,
        )),
    );
    target.add_method(
        0x000a,
        "lambda$run$0",
        "(I)I",
        Some(code(&[0x1a, 0x05, 0x68, 0xac], 2, 1)),
    );
    target.add_method(
        0x0001,
        "getHits",
        "()I",
        Some(code(
            &[0xb2, u2(hits_field)[0], u2(hits_field)[1], 0xac],
            1,
            1,
        )),
    );
    target
}

fn build_desc_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/DescMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class("Ltest/DescTarget;".into())]),
            ),
        )
        .unwrap();
    mixin.add_field(0x000a, "hits", "I");
    mixin.annotate_field("hits", "I", Annotation::new(SHADOW)).unwrap();
    let hits_field = mixin.fieldref("test/DescMixin", "hits", "I").unwrap();
    let cir_desc = "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    let mut bytes = vec![0xb2];
    bytes.extend_from_slice(&u2(hits_field));
    bytes.extend_from_slice(&[0x04, 0x60, 0xb3]);
    bytes.extend_from_slice(&u2(hits_field));
    bytes.push(0xb1);
    mixin.add_method(0x000a, "onLambda", cir_desc, Some(code(&bytes, 2, 1)));
    let next = Annotation::new("org/spongepowered/asm/mixin/injection/Next")
        .value("name", AnnotationValue::String("lambda$run$0".into()))
        .value("ret", AnnotationValue::Class("I".into()))
        .value(
            "args",
            AnnotationValue::Array(vec![AnnotationValue::Class("I".into())]),
        );
    let desc = Annotation::new("org/spongepowered/asm/mixin/injection/Desc")
        .value("value", AnnotationValue::String("run".into()))
        .value("ret", AnnotationValue::Class("I".into()))
        .value("next", AnnotationValue::Annotation(next));
    mixin
        .annotate_method(
            "onLambda",
            cir_desc,
            Annotation::new(INJECT)
                .value("target", AnnotationValue::Annotation(desc))
                .value("at", AnnotationValue::Annotation(at("HEAD", None))),
        )
        .unwrap();
    mixin
}

#[test]
fn desc_next_lambda_execute() {
    let mut classes = BTreeMap::new();
    classes.insert("test/DescTarget".into(), build_desc_target().to_bytes().unwrap());
    classes.insert("test/DescMixin".into(), build_desc_mixin().to_bytes().unwrap());
    let config = MixinConfig {
        name: "test.desc.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/DescMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/DescTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/DescTarget", "run", "()I"), &[])
            .unwrap(),
        I(10)
    );
    assert_eq!(
        vm.call(&mut host, obj, &Method::new("test/DescTarget", "getHits", "()I"), &[])
            .unwrap(),
        I(1)
    );

}

fn build_expr_run_target() -> ClassFile {
    let mut target = ClassFile::new("test/ExprRunTarget", "java/lang/Object", 0x0021).unwrap();
    target.add_field(0x0002, "hits", "I");
    let object_init = target
        .methodref("java/lang/Object", "<init>", "()V", false)
        .unwrap();
    target.add_method(
        0x0001,
        "<init>",
        "()V",
        Some(code(&[0x2a, 0xb7, u2(object_init)[0], u2(object_init)[1], 0xb1], 1, 1)),
    );
    let hits_field = target.fieldref("test/ExprRunTarget", "hits", "I").unwrap();
    target.add_method(0x000a, "helper", "(I)I", Some(code(&[0x1a, 0xac], 1, 1)));
    let helper = target
        .methodref("test/ExprRunTarget", "helper", "(I)I", false)
        .unwrap();
    target.add_method(
        0x0001,
        "sliceRun",
        "()I",
        Some(code(
            &[
                0x04,
                0xb8,
                u2(helper)[0],
                u2(helper)[1],
                0x05,
                0xb8,
                u2(helper)[0],
                u2(helper)[1],
                0x60,
                0xac,
            ],
            2,
            1,
        )),
    );
    target.add_method(
        0x0001,
        "getHits",
        "()I",
        Some(code(
            &[0x2a, 0xb4, u2(hits_field)[0], u2(hits_field)[1], 0xac],
            1,
            1,
        )),
    );
    target.add_method(
        0x0001,
        "cmpRun",
        "(II)Z",
        Some(code(
            &[0x1b, 0x1c, 0xa4, 0x00, 0x05, 0x04, 0xac, 0x03, 0xac],
            2,
            3,
        )),
    );
    target.add_method(
        0x0001,
        "notRun",
        "(I)I",
        Some(code(&[0x1b, 0x02, 0x82, 0xac], 2, 2)),
    );
    target.add_method(
        0x0001,
        "makeRun",
        "()I",
        Some(code(
            &[
                0x05, 0xbc, 0x0a, 0x59, 0x03, 0x04, 0x4f, 0x59, 0x04, 0x05, 0x4f, 0x03, 0x2e,
                0xac,
            ],
            4,
            1,
        )),
    );
    let text = target.string("ok").unwrap();
    let mut lambda_impl = vec![0x12, text as u8];
    lambda_impl.push(0xb0);
    target.add_method(
        0x000a,
        "lambdaImpl",
        "()Ljava/lang/String;",
        Some(code(&lambda_impl, 1, 0)),
    );
    let lambda_ref = target
        .methodref("test/ExprRunTarget", "lambdaImpl", "()Ljava/lang/String;", false)
        .unwrap();
    let impl_handle = target.method_handle(0x06, lambda_ref).unwrap();
    let sam_type = target.method_type("()Ljava/lang/Object;").unwrap();
    let inst_type = target.method_type("()Ljava/lang/String;").unwrap();
    let bsm_ref = target
        .methodref(
            "java/lang/invoke/LambdaMetafactory",
            "metafactory",
            "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodType;Ljava/lang/invoke/MethodHandle;Ljava/lang/invoke/MethodType;)Ljava/lang/invoke/CallSite;",
            false,
        )
        .unwrap();
    let bsm_handle = target.method_handle(0x06, bsm_ref).unwrap();
    let bootstrap = target
        .add_bootstrap_method(bsm_handle, &[sam_type, impl_handle, inst_type])
        .unwrap();
    let indy = target
        .invoke_dynamic(bootstrap, "get", "()Ljava/util/function/Supplier;")
        .unwrap();
    target.add_method(
        0x0001,
        "lambdaRun",
        "()Ljava/util/function/Supplier;",
        Some(code(&[0xba, u2(indy)[0], u2(indy)[1], 0, 0, 0xb0], 1, 1)),
    );
    target.add_method(
        0x0001,
        "arrayGetRun",
        "([II)I",
        Some(code(&[0x2b, 0x1c, 0x2e, 0xac], 2, 3)),
    );
    target.add_method(
        0x0001,
        "arraySetRun",
        "([III)V",
        Some(code(&[0x2b, 0x1c, 0x1d, 0x4f, 0xb1], 3, 4)),
    );
    target.add_method(
        0x0001,
        "objectEqRun",
        "(Ljava/lang/String;Ljava/lang/String;)Z",
        Some(code(
            &[0x2b, 0x2c, 0xa6, 0x00, 0x05, 0x04, 0xac, 0x03, 0xac],
            2,
            3,
        )),
    );
    target
}

fn build_expr_run_mixin() -> ClassFile {
    let mut mixin = ClassFile::new("test/ExprRunMixin", "java/lang/Object", 0x0421).unwrap();
    mixin
        .annotate_class(
            Annotation::new(MIXIN).value(
                "value",
                AnnotationValue::Array(vec![AnnotationValue::Class(
                    "Ltest/ExprRunTarget;".into(),
                )]),
            ),
        )
        .unwrap();
    mixin.add_field(0x0002, "hits", "I");
    mixin.annotate_field("hits", "I", Annotation::new(SHADOW)).unwrap();
    let hits_field = mixin.fieldref("test/ExprRunMixin", "hits", "I").unwrap();
    let definition = |id: &str, ty: &str, index: i32| {
        Annotation::new("com/llamalad7/mixinextras/expression/Definition")
            .value("id", AnnotationValue::String(id.into()))
            .value(
                "local",
                AnnotationValue::Annotation(
                    Annotation::new("com/llamalad7/mixinextras/sugar/Local")
                        .value("type", AnnotationValue::Class(ty.into()))
                        .value("index", AnnotationValue::Int(index)),
                ),
            )
    };
    let expression = |id: &str, value: &str| {
        Annotation::new("com/llamalad7/mixinextras/expression/Expression")
            .value("id", AnnotationValue::String(id.into()))
            .value("value", AnnotationValue::String(value.into()))
    };
    let at_expr = |id: &str| {
        Annotation::new(AT)
            .value("value", AnnotationValue::String("MIXINEXTRAS:EXPRESSION".into()))
            .value("id", AnnotationValue::String(id.into()))
    };
    let modify_expr = |method: &str, id: &str| {
        Annotation::new("com/llamalad7/mixinextras/injector/ModifyExpressionValue")
            .value("method", AnnotationValue::String(method.into()))
            .value("at", AnnotationValue::Annotation(at_expr(id)))
    };
    let wrap_op = |method: &str, id: &str| {
        Annotation::new("com/llamalad7/mixinextras/injector/wrapoperation/WrapOperation")
            .value("method", AnnotationValue::String(method.into()))
            .value("at", AnnotationValue::Annotation(at_expr(id)))
    };

    mixin.add_method(0x000a, "modifyCmp", "(Z)Z", Some(code(&[0x1a, 0x04, 0x82, 0xac], 2, 1)));
    mixin
        .annotate_method("modifyCmp", "(Z)Z", definition("a", "I", 1))
        .unwrap();
    mixin
        .annotate_method("modifyCmp", "(Z)Z", definition("b", "I", 2))
        .unwrap();
    mixin
        .annotate_method("modifyCmp", "(Z)Z", expression("cmp", "a > b"))
        .unwrap();
    mixin
        .annotate_method("modifyCmp", "(Z)Z", modify_expr("cmpRun", "cmp"))
        .unwrap();

    mixin.add_method(0x000a, "modifyNot", "(I)I", Some(code(&[0x1a, 0x04, 0x60, 0xac], 2, 1)));
    mixin
        .annotate_method("modifyNot", "(I)I", definition("x", "I", 1))
        .unwrap();
    mixin
        .annotate_method("modifyNot", "(I)I", expression("not", "~x"))
        .unwrap();
    mixin
        .annotate_method("modifyNot", "(I)I", modify_expr("notRun", "not"))
        .unwrap();

    mixin.add_method(
        0x000a,
        "modifyMake",
        "([I)[I",
        Some(code(
            &[0x04, 0xbc, 0x0a, 0x59, 0x03, 0x10, 0x09, 0x4f, 0xb0],
            4,
            1,
        )),
    );
    mixin
        .annotate_method(
            "modifyMake",
            "([I)[I",
            expression("make", "new int[]{1, 2}"),
        )
        .unwrap();
    mixin
        .annotate_method("modifyMake", "([I)[I", modify_expr("makeRun", "make"))
        .unwrap();

    let supplier = "Ljava/util/function/Supplier;";
    let lambda_desc = format!("({supplier}){supplier}");
    mixin.add_method(
        0x000a,
        "modifyLambda",
        &lambda_desc,
        Some(code(&[0x01, 0xb0], 1, 1)),
    );
    mixin
        .annotate_method(
            "modifyLambda",
            &lambda_desc,
            Annotation::new("com/llamalad7/mixinextras/expression/Definition")
                .value("id", AnnotationValue::String("lambdaImpl".into()))
                .value(
                    "method",
                    AnnotationValue::String(
                        "Ltest/ExprRunTarget;lambdaImpl()Ljava/lang/String;".into(),
                    ),
                ),
        )
        .unwrap();
    mixin
        .annotate_method(
            "modifyLambda",
            &lambda_desc,
            expression("lambda", "::lambdaImpl"),
        )
        .unwrap();
    mixin
        .annotate_method(
            "modifyLambda",
            &lambda_desc,
            modify_expr("lambdaRun", "lambda"),
        )
        .unwrap();

    let operation = "Lcom/llamalad7/mixinextras/injector/wrapoperation/Operation;";
    let operation_call = mixin
        .methodref(
            "com/llamalad7/mixinextras/injector/wrapoperation/Operation",
            "call",
            "([Ljava/lang/Object;)Ljava/lang/Object;",
            true,
        )
        .unwrap();
    let object_class = mixin.class("java/lang/Object").unwrap();
    let integer_class = mixin.class("java/lang/Integer").unwrap();
    let integer_box = mixin
        .methodref("java/lang/Integer", "valueOf", "(I)Ljava/lang/Integer;", false)
        .unwrap();
    let integer_value = mixin
        .methodref("java/lang/Integer", "intValue", "()I", false)
        .unwrap();
    let boolean_class = mixin.class("java/lang/Boolean").unwrap();
    let boolean_value = mixin
        .methodref("java/lang/Boolean", "booleanValue", "()Z", false)
        .unwrap();

    let get_desc = format!("([II{operation})I");
    let mut get_code = vec![0x2c, 0x05, 0xbd];
    get_code.extend_from_slice(&u2(object_class));
    get_code.extend_from_slice(&[0x59, 0x03, 0x2a, 0x53, 0x59, 0x04, 0x1b, 0xb8]);
    get_code.extend_from_slice(&u2(integer_box));
    get_code.extend_from_slice(&[0x53, 0xb9]);
    get_code.extend_from_slice(&u2(operation_call));
    get_code.extend_from_slice(&[0x02, 0x00, 0xc0]);
    get_code.extend_from_slice(&u2(integer_class));
    get_code.push(0xb6);
    get_code.extend_from_slice(&u2(integer_value));
    get_code.extend_from_slice(&[0x10, 100, 0x60, 0xac]);
    mixin.add_method(0x000a, "wrapArrayGet", &get_desc, Some(code(&get_code, 6, 3)));
    mixin
        .annotate_method("wrapArrayGet", &get_desc, definition("arr", "[I", 1))
        .unwrap();
    mixin
        .annotate_method("wrapArrayGet", &get_desc, definition("idx", "I", 2))
        .unwrap();
    mixin
        .annotate_method("wrapArrayGet", &get_desc, expression("get", "arr[idx]"))
        .unwrap();
    mixin
        .annotate_method("wrapArrayGet", &get_desc, wrap_op("arrayGetRun", "get"))
        .unwrap();

    let set_desc = format!("([III{operation})V");
    let mut set_code = vec![0x2d, 0x06, 0xbd];
    set_code.extend_from_slice(&u2(object_class));
    set_code.extend_from_slice(&[0x59, 0x03, 0x2a, 0x53, 0x59, 0x04, 0x1b, 0xb8]);
    set_code.extend_from_slice(&u2(integer_box));
    set_code.extend_from_slice(&[0x53, 0x59, 0x05, 0x1c, 0x04, 0x60, 0xb8]);
    set_code.extend_from_slice(&u2(integer_box));
    set_code.extend_from_slice(&[0x53, 0xb9]);
    set_code.extend_from_slice(&u2(operation_call));
    set_code.extend_from_slice(&[0x02, 0x00, 0x57, 0xb1]);
    mixin.add_method(0x000a, "wrapArraySet", &set_desc, Some(code(&set_code, 7, 4)));
    mixin
        .annotate_method("wrapArraySet", &set_desc, definition("arr", "[I", 1))
        .unwrap();
    mixin
        .annotate_method("wrapArraySet", &set_desc, definition("idx", "I", 2))
        .unwrap();
    mixin
        .annotate_method("wrapArraySet", &set_desc, definition("value", "I", 3))
        .unwrap();
    mixin
        .annotate_method(
            "wrapArraySet",
            &set_desc,
            expression("set", "arr[idx] = value"),
        )
        .unwrap();
    mixin
        .annotate_method("wrapArraySet", &set_desc, wrap_op("arraySetRun", "set"))
        .unwrap();

    let eq_desc = format!("(Ljava/lang/Object;Ljava/lang/Object;{operation})Z");
    let mut eq_code = vec![0x2c, 0x05, 0xbd];
    eq_code.extend_from_slice(&u2(object_class));
    eq_code.extend_from_slice(&[0x59, 0x03, 0x2a, 0x53, 0x59, 0x04, 0x2b, 0x53, 0xb9]);
    eq_code.extend_from_slice(&u2(operation_call));
    eq_code.extend_from_slice(&[0x02, 0x00, 0xc0]);
    eq_code.extend_from_slice(&u2(boolean_class));
    eq_code.push(0xb6);
    eq_code.extend_from_slice(&u2(boolean_value));
    eq_code.push(0xac);
    mixin.add_method(0x000a, "wrapObjectEq", &eq_desc, Some(code(&eq_code, 6, 3)));
    mixin
        .annotate_method(
            "wrapObjectEq",
            &eq_desc,
            definition("a", "Ljava/lang/String;", 1),
        )
        .unwrap();
    mixin
        .annotate_method(
            "wrapObjectEq",
            &eq_desc,
            definition("b", "Ljava/lang/String;", 2),
        )
        .unwrap();
    mixin
        .annotate_method("wrapObjectEq", &eq_desc, expression("eq", "a == b"))
        .unwrap();
    mixin
        .annotate_method("wrapObjectEq", &eq_desc, wrap_op("objectEqRun", "eq"))
        .unwrap();

    let cir_desc =
        "(Lorg/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable;)V";
    let mut slice_code = vec![0x2a, 0x59, 0xb4];
    slice_code.extend_from_slice(&u2(hits_field));
    slice_code.extend_from_slice(&[0x04, 0x60, 0xb5]);
    slice_code.extend_from_slice(&u2(hits_field));
    slice_code.push(0xb1);
    mixin.add_method(0x0002, "onSlice", cir_desc, Some(code(&slice_code, 3, 2)));
    mixin
        .annotate_method("onSlice", cir_desc, expression("marker", "2"))
        .unwrap();
    let slice = Annotation::new("org/spongepowered/asm/mixin/injection/Slice")
        .value("from", AnnotationValue::Annotation(at_expr("marker")));
    let inject = Annotation::new(INJECT)
        .value("method", AnnotationValue::String("sliceRun".into()))
        .value(
            "at",
            AnnotationValue::Annotation(
                Annotation::new(AT)
                    .value("value", AnnotationValue::String("INVOKE".into()))
                    .value(
                        "target",
                        AnnotationValue::String("Ltest/ExprRunTarget;helper(I)I".into()),
                    ),
            ),
        )
        .value(
            "slice",
            AnnotationValue::Array(vec![AnnotationValue::Annotation(slice)]),
        );
    mixin.annotate_method("onSlice", cir_desc, inject).unwrap();
    mixin
}

#[test]
fn expression_comparisons_arrays_references_and_slice_execute() {
    let mut classes = BTreeMap::new();
    classes.insert(
        "test/ExprRunTarget".into(),
        build_expr_run_target().to_bytes().unwrap(),
    );
    classes.insert(
        "test/ExprRunMixin".into(),
        build_expr_run_mixin().to_bytes().unwrap(),
    );
    let config = MixinConfig {
        name: "test.exprrun.mixins.json".into(),
        priority: 1000,
        package: "test".into(),
        mixins: vec!["test/ExprRunMixin".into()],
        client: Vec::new(),
        server: Vec::new(),
        ..Default::default()
    };
    let report = transform(&mut classes, &[config]);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let mut pool = Classes::default();
    for bytes in classes.values() {
        pool.insert(bytes).unwrap();
    }
    let mut vm = Vm::new(pool, Limits::default());
    let mut host = Host;
    let obj = vm.construct(&mut host, "test/ExprRunTarget", "()V", &[]).unwrap();
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/ExprRunTarget", "cmpRun", "(II)Z"),
            &[I(1), I(2)],
        )
        .unwrap(),
        I(1)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/ExprRunTarget", "cmpRun", "(II)Z"),
            &[I(2), I(1)],
        )
        .unwrap(),
        I(0)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/ExprRunTarget", "notRun", "(I)I"),
            &[I(5)],
        )
        .unwrap(),
        I(-5)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/ExprRunTarget", "makeRun", "()I"),
            &[],
        )
        .unwrap(),
        I(9)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new(
                "test/ExprRunTarget",
                "lambdaRun",
                "()Ljava/util/function/Supplier;",
            ),
            &[],
        )
        .unwrap(),
        Null
    );
    let array = vm.alloc("[I").unwrap();
    vm.obj_mut(array).unwrap().elements = vec![I(10), I(20), I(30)];
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/ExprRunTarget", "arrayGetRun", "([II)I"),
            &[array, I(1)],
        )
        .unwrap(),
        I(120)
    );
    vm.call(
        &mut host,
        obj,
        &Method::new("test/ExprRunTarget", "arraySetRun", "([III)V"),
        &[array, I(0), I(5)],
    )
    .unwrap();
    assert_eq!(vm.obj(array).unwrap().elements[0], I(6));
    let first = vm.string("first").unwrap();
    let second = vm.string("second").unwrap();
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new(
                "test/ExprRunTarget",
                "objectEqRun",
                "(Ljava/lang/String;Ljava/lang/String;)Z",
            ),
            &[first, first],
        )
        .unwrap(),
        I(1)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new(
                "test/ExprRunTarget",
                "objectEqRun",
                "(Ljava/lang/String;Ljava/lang/String;)Z",
            ),
            &[first, second],
        )
        .unwrap(),
        I(0)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/ExprRunTarget", "sliceRun", "()I"),
            &[],
        )
        .unwrap(),
        I(3)
    );
    assert_eq!(
        vm.call(
            &mut host,
            obj,
            &Method::new("test/ExprRunTarget", "getHits", "()I"),
            &[],
        )
        .unwrap(),
        I(1)
    );
}

#[test]
fn interpreter_executes_jsr_and_ret() {
    let mut class = ClassFile::new("test/Jsr", "java/lang/Object", 0x0021).unwrap();
    class.add_method(
        0x0009,
        "run",
        "()I",
        Some(code(&[0x08, 0xa8, 0x00, 0x04, 0xac, 0x4b, 0xa9, 0x00], 2, 1)),
    );
    let mut classes = Classes::default();
    classes.insert(&class.to_bytes().unwrap()).unwrap();
    let mut vm = Vm::new(classes, Limits::default());
    let mut host = Host;
    let value = vm
        .call_static(&mut host, &Method::new("test/Jsr", "run", "()I"), &[])
        .unwrap();
    assert_eq!(value, I(5));
}
