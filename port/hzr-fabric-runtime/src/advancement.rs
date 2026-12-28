//! Advancement descriptors, criteria and progress snapshots. These values are
//! data only; no advancement is ever granted to a live player from here.
use super::*;
use game::at;

const TRIGGERS: &str = "net/minecraft/advancements/triggers/CriteriaTriggers";
const TRIGGER: &str = "net/minecraft/advancements/triggers/CriterionTrigger";
const CRITERION: &str = "net/minecraft/advancements/triggers/Criterion";
const INSTANCE: &str = "net/minecraft/advancements/CriterionTriggerInstance";
const SIMPLE_TRIGGER: &str = "net/minecraft/advancements/triggers/SimpleCriterionTrigger";
const SIMPLE_INSTANCE: &str = "net/minecraft/advancements/triggers/SimpleCriterionTrigger$SimpleInstance";
const ADVANCEMENT: &str = "net/minecraft/advancements/Advancement";
const BUILDER: &str = "net/minecraft/advancements/Advancement$Builder";
const HOLDER: &str = "net/minecraft/advancements/AdvancementHolder";
const TYPE: &str = "net/minecraft/advancements/AdvancementType";
const DISPLAY: &str = "net/minecraft/advancements/DisplayInfo";
const REWARDS: &str = "net/minecraft/advancements/AdvancementRewards";
const REWARDS_BUILDER: &str = "net/minecraft/advancements/AdvancementRewards$Builder";
const REQUIREMENTS: &str = "net/minecraft/advancements/AdvancementRequirements";
const STRATEGY: &str = "net/minecraft/advancements/AdvancementRequirements$Strategy";
const TEMPLATE: &str = "net/minecraft/world/item/ItemStackTemplate";
const CRITERION_PROGRESS: &str = "net/minecraft/advancements/CriterionProgress";
const PROGRESS: &str = "net/minecraft/advancements/AdvancementProgress";
const ID: &str = "net/minecraft/resources/Identifier";
const CODEC: &str = "com/mojang/serialization/Codec";
const MAP_CODEC: &str = "com/mojang/serialization/MapCodec";
const STREAM_CODEC: &str = "net/minecraft/network/codec/StreamCodec";
const PATCH: &str = "net/minecraft/core/component/DataComponentPatch";
const HOLDER_REF: &str = "net/minecraft/core/Holder$Reference";
const OPTIONAL: &str = "java/util/Optional";
const LIST: &str = "java/util/List";
const MAP: &str = "java/util/Map";
const SET: &str = "java/util/Set";

fn text(vm: &Vm, v: Value) -> Result<String> {
    Ok(vm.text(v)?.to_owned())
}
fn id(vm: &mut Vm, name: &str) -> Result<Value> {
    let full = if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    vm.intern(ID, &full)
}
fn optional(vm: &mut Vm, value: Option<Value>) -> Result<Value> {
    let opt = vm.alloc(OPTIONAL)?;
    if let Some(v) = value {
        vm.set(opt, "#some", v)?;
    }
    Ok(opt)
}
fn empty_patch(vm: &mut Vm) -> Result<Value> {
    let patch = vm.intern(PATCH, "EMPTY")?;
    if vm.obj(patch)?.get("#map").is_none() {
        let map = vm.alloc("net/minecraft/core/component/DataComponentMap")?;
        vm.set(patch, "#map", map)?;
    }
    Ok(patch)
}
fn item_of(vm: &Vm, v: Value) -> Result<Value> {
    if let Some(inner) = vm.obj(v)?.get("#value") {
        return Ok(inner);
    }
    Ok(v)
}
fn template(vm: &mut Vm, item: Value, count: i32, patch: Value) -> Result<Value> {
    let t = vm.alloc(TEMPLATE)?;
    let item = item_of(vm, item)?;
    let holder = vm.alloc(HOLDER_REF)?;
    vm.set(holder, "#value", item)?;
    vm.set(t, "#item", item)?;
    vm.set(t, "#holder", holder)?;
    vm.set(t, "#count", I(count))?;
    vm.set(t, "#components", patch)?;
    Ok(t)
}
fn template_from_stack(vm: &mut Vm, stack: Value, count: Option<i32>) -> Result<Value> {
    let item = vm.obj(stack)?.get("#item").unwrap_or(Null);
    let n = count.unwrap_or_else(|| {
        vm.obj(stack)
            .ok()
            .and_then(|o| o.get("#count"))
            .and_then(|v| v.int().ok())
            .unwrap_or(1)
    });
    let patch = empty_patch(vm)?;
    template(vm, item, n, patch)
}
fn progress_counts(vm: &Vm, o: Value) -> Result<(i32, i32)> {
    let req = at(vm, o, "#requirements")?;
    let list = at(vm, req, "#requirements")?;
    let mut total = 0;
    let mut done = 0;
    for group in vm.obj(list)?.elements.clone() {
        for name in vm.obj(group)?.elements.clone() {
            let key = text(vm, name)?;
            total += 1;
            if vm.obj(o)?.get(&format!("#done/{key}")) == Some(I(1)) {
                done += 1;
            }
        }
    }
    Ok((done, total))
}
fn component(vm: &mut Vm, text: &str) -> Result<Value> {
    vm.named("net/minecraft/network/chat/MutableComponent", text)
}
fn now_instant(vm: &mut Vm, h: &Host) -> Result<Value> {
    let millis = h.current_time_millis().unwrap_or_else(|| {
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0)
        }
        #[cfg(target_arch = "wasm32")]
        {
            0
        }
    });
    let seconds = millis.div_euclid(1000);
    let nanos = millis.rem_euclid(1000) * 1_000_000;
    let instant = vm.alloc("java/time/Instant")?;
    vm.set(instant, "#seconds", J(seconds))?;
    vm.set(instant, "#nanos", I(nanos as i32))?;
    Ok(instant)
}
fn requirements_from(vm: &mut Vm, names: &[String], strategy: &str) -> Result<Value> {
    let req = vm.alloc(REQUIREMENTS)?;
    let groups = if strategy == "OR" {
        let mut groups = Vec::new();
        for n in names {
            let s = vm.string(n)?;
            groups.push(vm.sequence(LIST, &[s])?);
        }
        groups
    } else {
        let vals = names
            .iter()
            .map(|n| vm.string(n))
            .collect::<Result<Vec<_>>>()?;
        vec![vm.sequence(LIST, &vals)?]
    };
    let list = vm.sequence(LIST, &groups)?;
    vm.set(req, "#requirements", list)?;
    Ok(req)
}
fn enum_value(vm: &mut Vm, class: &str, name: &str, ordinal: usize) -> Result<Value> {
    let v = vm.intern(class, name)?;
    if vm.obj(v)?.get("#name").is_none() {
        let s = vm.string(name)?;
        vm.set(v, "#name", s)?;
        vm.set(v, "#ordinal", I(ordinal as i32))?;
    }
    Ok(v)
}
fn rewards_empty(vm: &mut Vm) -> Result<Value> {
    let v = vm.intern(REWARDS, "EMPTY")?;
    if vm.obj(v)?.get("#experience").is_none() {
        vm.set(v, "#experience", I(0))?;
        let __t1 = vm.sequence(LIST, &[])?;
        vm.set(v, "#loot", __t1)?;
        let __t2 = vm.sequence(LIST, &[])?;
        vm.set(v, "#recipes", __t2)?;
        let __t1 = optional(vm, None)?;
        vm.set(v, "#function", __t1)?;
    }
    Ok(v)
}
fn requirements_empty(vm: &mut Vm) -> Result<Value> {
    let v = vm.intern(REQUIREMENTS, "EMPTY")?;
    if vm.obj(v)?.get("#requirements").is_none() {
        let __t3 = vm.sequence(LIST, &[])?;
        vm.set(v, "#requirements", __t3)?;
    }
    Ok(v)
}
fn strategy(vm: &mut Vm, name: &str) -> Result<Value> {
    let v = vm.intern(STRATEGY, name)?;
    if vm.obj(v)?.get("#name").is_none() {
        let s = vm.string(name)?;
        vm.set(v, "#name", s)?;
    }
    Ok(v)
}
pub(super) fn field(vm: &mut Vm, m: &Method) -> Result<Option<Value>> {
    let v = match (m.owner.as_str(), m.name.as_str()) {
        (TRIGGERS, "CODEC") => vm.intern(CODEC, "CRITERIA_TRIGGERS")?,
        (TRIGGERS, _) => {
            let class = bindings::class(&m.desc)?;
            let full = format!("minecraft:{}", m.name.to_ascii_lowercase());
            let trigger = vm.intern(class, &full)?;
            if vm.obj(trigger)?.get("#id").is_none() {
                let ident = id(vm, &full)?;
                vm.set(trigger, "#id", ident)?;
                let __t4 = vm.intern(CODEC, "criterion")?;
                vm.set(trigger, "#codec", __t4)?;
            }
            trigger
        }
        (TYPE, "CODEC") => vm.intern(CODEC, "ADVANCEMENT_TYPE")?,
        (TYPE, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "ADVANCEMENT_TYPE")?,
        (TYPE, _) => {
            let names = ["TASK", "CHALLENGE", "GOAL"];
            let ordinal = names.iter().position(|x| *x == m.name).unwrap_or(0);
            enum_value(vm, TYPE, &m.name, ordinal)?
        }
        (REWARDS, "EMPTY") => rewards_empty(vm)?,
        (REWARDS, "CODEC") => vm.intern(CODEC, "ADVANCEMENT_REWARDS")?,
        (REQUIREMENTS, "EMPTY") => requirements_empty(vm)?,
        (REQUIREMENTS, "CODEC") => vm.intern(CODEC, "ADVANCEMENT_REQUIREMENTS")?,
        (REQUIREMENTS, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "ADVANCEMENT_REQUIREMENTS")?,
        (STRATEGY, "AND") => strategy(vm, "AND")?,
        (STRATEGY, "OR") => strategy(vm, "OR")?,
        (ADVANCEMENT, "CODEC") => vm.intern(CODEC, "ADVANCEMENT")?,
        (ADVANCEMENT, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "ADVANCEMENT")?,
        (HOLDER, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "ADVANCEMENT_HOLDER")?,
        (DISPLAY, "CODEC") => vm.intern(CODEC, "DISPLAY_INFO")?,
        (DISPLAY, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "DISPLAY_INFO")?,
        (TEMPLATE, "MAP_CODEC") => vm.intern(MAP_CODEC, "ITEM_STACK_TEMPLATE")?,
        (TEMPLATE, "CODEC") => vm.intern(CODEC, "ITEM_STACK_TEMPLATE")?,
        (TEMPLATE, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "ITEM_STACK_TEMPLATE")?,
        (CRITERION_PROGRESS, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "CRITERION_PROGRESS")?,
        (PROGRESS, "CODEC") => vm.intern(CODEC, "ADVANCEMENT_PROGRESS")?,
        (PROGRESS, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "ADVANCEMENT_PROGRESS")?,
        _ => return Ok(None),
    };
    Ok(Some(v))
}
pub(super) fn binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let n = m.name.as_str();
    let v = match (c, n, a) {
        (TRIGGER, "codec", []) => {
            if let Some(codec) = vm.obj(o)?.get("#codec") {
                codec
            } else {
                vm.intern(CODEC, "criterion")?
            }
        }
        (TRIGGER, "createCriterion", [instance]) => {
            let criterion = vm.alloc(CRITERION)?;
            vm.set(criterion, "#trigger", o)?;
            vm.set(criterion, "#triggerInstance", *instance)?;
            criterion
        }
        (CRITERION, "<init>", [trigger, instance]) => {
            vm.set(o, "#trigger", *trigger)?;
            vm.set(o, "#triggerInstance", *instance)?;
            Void
        }
        (CRITERION, "trigger", []) => at(vm, o, "#trigger")?,
        (CRITERION, "triggerInstance", []) => at(vm, o, "#triggerInstance")?,
        (INSTANCE | SIMPLE_INSTANCE, "validate", [_]) => Void,
        (SIMPLE_TRIGGER, "<init>", []) => Void,
        (SIMPLE_TRIGGER, "trigger", _) => Void,
        (ADVANCEMENT, "<init>", args) if args.len() == 6 || args.len() == 7 => {
            vm.set(o, "#parent", args[0])?;
            vm.set(o, "#display", args[1])?;
            vm.set(o, "#rewards", args[2])?;
            vm.set(o, "#criteria", args[3])?;
            vm.set(o, "#requirements", args[4])?;
            vm.set(o, "#sendsTelemetryEvent", args[5])?;
            if args.len() == 7 {
                vm.set(o, "#name", args[6])?;
            }
            Void
        }
        (ADVANCEMENT, "parent", []) => at(vm, o, "#parent")?,
        (ADVANCEMENT, "display", []) => at(vm, o, "#display")?,
        (ADVANCEMENT, "rewards", []) => at(vm, o, "#rewards")?,
        (ADVANCEMENT, "criteria", []) => at(vm, o, "#criteria")?,
        (ADVANCEMENT, "requirements", []) => at(vm, o, "#requirements")?,
        (ADVANCEMENT, "sendsTelemetryEvent", []) => at(vm, o, "#sendsTelemetryEvent")?,
        (ADVANCEMENT, "name", []) => {
            if let Some(name) = vm.obj(o)?.get("#name") {
                name
            } else {
                component(vm, "")?
            }
        }
        (ADVANCEMENT, "isRoot", []) => {
            let parent = at(vm, o, "#parent")?;
            I((vm.obj(parent)?.get("#some").is_none()) as i32)
        }
        (ADVANCEMENT, "validate", _) => Void,
        (ADVANCEMENT, "name", [holder]) => {
            let id = at(vm, *holder, "#id")?;
            let s = text(vm, id)?;
            component(vm, s.rsplit('/').next().unwrap_or(&s))?
        }
        (BUILDER, "<init>", []) => {
            let __t2 = optional(vm, None)?;
            vm.set(o, "#parent", __t2)?;
            let __t3 = optional(vm, None)?;
            vm.set(o, "#display", __t3)?;
            let __t4 = rewards_empty(vm)?;
            vm.set(o, "#rewards", __t4)?;
            let __t5 = vm.sequence(MAP, &[])?;
            vm.set(o, "#criteria", __t5)?;
            let __t6 = vm.sequence(LIST, &[])?;
            vm.set(o, "#criterionNames", __t6)?;
            let __t5 = optional(vm, None)?;
            vm.set(o, "#requirements", __t5)?;
            let __t6 = strategy(vm, "AND")?;
            vm.set(o, "#strategy", __t6)?;
            vm.set(o, "#sendsTelemetryEvent", I(0))?;
            Void
        }
        (BUILDER, "advancement" | "recipeAdvancement", []) => {
            let b = vm.alloc(BUILDER)?;
            vm.call(
                h,
                b,
                &Method::new(BUILDER, "<init>", "()V"),
                &[],
            )?;
            b
        }
        (BUILDER, "parent", [parent]) => {
            let ident = if vm.kind(*parent)? == HOLDER {
                at(vm, *parent, "#id")?
            } else {
                *parent
            };
            let __t7 = optional(vm, Some(ident))?;
            vm.set(o, "#parent", __t7)?;
            o
        }
        (BUILDER, "display", [icon, title, desc, ty, toast, chat, hidden]) => {
            let t = if vm.kind(*icon)? == TEMPLATE {
                *icon
            } else {
                let patch = empty_patch(vm)?;
                template(vm, *icon, 1, patch)?
            };
            let d = vm.alloc(DISPLAY)?;
            vm.set(d, "#icon", t)?;
            vm.set(d, "#title", *title)?;
            vm.set(d, "#description", *desc)?;
            let __t8 = optional(vm, None)?;
            vm.set(d, "#background", __t8)?;
            vm.set(d, "#type", *ty)?;
            vm.set(d, "#showToast", *toast)?;
            vm.set(d, "#announceToChat", *chat)?;
            vm.set(d, "#hidden", *hidden)?;
            let __t9 = optional(vm, Some(d))?;
            vm.set(o, "#display", __t9)?;
            o
        }
        (BUILDER, "display", [display]) => {
            let __t10 = optional(vm, Some(*display))?;
            vm.set(o, "#display", __t10)?;
            o
        }
        (BUILDER, "rootDisplay", [icon, title, desc, bg, ty, toast, chat, hidden]) => {
            let t = if vm.kind(*icon)? == TEMPLATE {
                *icon
            } else {
                let patch = empty_patch(vm)?;
                template(vm, *icon, 1, patch)?
            };
            let d = vm.alloc(DISPLAY)?;
            vm.set(d, "#icon", t)?;
            vm.set(d, "#title", *title)?;
            vm.set(d, "#description", *desc)?;
            let asset = vm.alloc("net/minecraft/core/ClientAsset$ResourceTexture")?;
            vm.set(asset, "#id", *bg)?;
            let __t11 = optional(vm, Some(asset))?;
            vm.set(d, "#background", __t11)?;
            vm.set(d, "#type", *ty)?;
            vm.set(d, "#showToast", *toast)?;
            vm.set(d, "#announceToChat", *chat)?;
            vm.set(d, "#hidden", *hidden)?;
            let __t12 = optional(vm, Some(d))?;
            vm.set(o, "#display", __t12)?;
            let __t13 = optional(vm, None)?;
            vm.set(o, "#parent", __t13)?;
            o
        }
        (BUILDER, "rewards", [rewards]) => {
            let r = if vm.kind(*rewards)? == REWARDS_BUILDER {
                vm.call(h, *rewards, &Method::new(REWARDS_BUILDER, "build", "()Lnet/minecraft/advancements/AdvancementRewards;"), &[])?
            } else {
                *rewards
            };
            vm.set(o, "#rewards", r)?;
            o
        }
        (BUILDER, "addCriterion", [name, criterion]) => {
            let key = text(vm, *name)?;
            let map = at(vm, o, "#criteria")?;
            vm.reserve(32)?;
            vm.obj_mut(map)?.elements.push(*name);
            vm.obj_mut(map)?.elements.push(*criterion);
            let names = at(vm, o, "#criterionNames")?;
            vm.reserve(32)?;
            vm.obj_mut(names)?.elements.push(*name);
            let _ = key;
            o
        }
        (BUILDER, "requirements", [req]) => {
            if vm.kind(*req)? == STRATEGY {
                vm.set(o, "#strategy", *req)?;
            } else {
                let __t14 = optional(vm, Some(*req))?;
                vm.set(o, "#requirements", __t14)?;
            }
            o
        }
        (BUILDER, "sendsTelemetryEvent", []) => {
            vm.set(o, "#sendsTelemetryEvent", I(1))?;
            o
        }
        (BUILDER, "build", [ident]) => {
            let parent = at(vm, o, "#parent")?;
            let display = at(vm, o, "#display")?;
            let rewards = at(vm, o, "#rewards")?;
            let criteria = at(vm, o, "#criteria")?;
            let names = vm
                .obj(at(vm, o, "#criterionNames")?)?
                .elements
                .iter()
                .map(|v| text(vm, *v))
                .collect::<Result<Vec<_>>>()?;
            let req_opt = at(vm, o, "#requirements")?;
            let requirements = if let Some(req) = vm.obj(req_opt)?.get("#some") {
                req
            } else {
                let __t15 = at(vm, o, "#strategy")?;
                let strategy = text(vm, __t15)?;
                requirements_from(vm, &names, &strategy)?
            };
            let adv = vm.alloc(ADVANCEMENT)?;
            vm.set(adv, "#parent", parent)?;
            vm.set(adv, "#display", display)?;
            vm.set(adv, "#rewards", rewards)?;
            vm.set(adv, "#criteria", criteria)?;
            vm.set(adv, "#requirements", requirements)?;
            let __t16 = at(vm, o, "#sendsTelemetryEvent")?;
            vm.set(adv, "#sendsTelemetryEvent", __t16)?;
            let holder = vm.alloc(HOLDER)?;
            vm.set(holder, "#id", *ident)?;
            vm.set(holder, "#value", adv)?;
            holder
        }
        (BUILDER, "save", [ctx, name]) => {
            let ident = vm.call(
                h,
                *ctx,
                &Method::new(
                    "net/minecraft/data/worldgen/BootstrapContext",
                    "id",
                    "()Lnet/minecraft/resources/Identifier;",
                ),
                &[],
            )?;
            let ns = text(vm, ident)?;
            let path = text(vm, *name)?;
            let full = vm.intern(ID, &format!("{ns}:{path}"))?;
            vm.call(
                h,
                o,
                &Method::new(BUILDER, "build", "(Lnet/minecraft/resources/Identifier;)Lnet/minecraft/advancements/AdvancementHolder;"),
                &[full],
            )?
        }
        (HOLDER, "<init>", [ident, value]) => {
            vm.set(o, "#id", *ident)?;
            vm.set(o, "#value", *value)?;
            Void
        }
        (HOLDER, "id", []) => at(vm, o, "#id")?,
        (HOLDER, "value", []) => at(vm, o, "#value")?,
        (HOLDER, "register", [_]) => Void,
        (TYPE, "getSerializedName", []) => {
            let __t17 = text(vm, o)?;
            vm.string(&__t17.to_ascii_lowercase())?
        },
        (TYPE, "getChatColor", []) => vm.intern("net/minecraft/ChatFormatting", "YELLOW")?,
        (TYPE, "getDisplayName", []) => component(vm, &text(vm, o)?)?,
        (TYPE, "createAnnouncement", _) => component(vm, "")?,
        (DISPLAY, "<init>", args) if args.len() == 8 => {
            vm.set(o, "#icon", args[0])?;
            vm.set(o, "#title", args[1])?;
            vm.set(o, "#description", args[2])?;
            vm.set(o, "#background", args[3])?;
            vm.set(o, "#type", args[4])?;
            vm.set(o, "#showToast", args[5])?;
            vm.set(o, "#announceToChat", args[6])?;
            vm.set(o, "#hidden", args[7])?;
            Void
        }
        (DISPLAY, "icon", []) => at(vm, o, "#icon")?,
        (DISPLAY, "title", []) => at(vm, o, "#title")?,
        (DISPLAY, "description", []) => at(vm, o, "#description")?,
        (DISPLAY, "background", []) => at(vm, o, "#background")?,
        (DISPLAY, "type", []) => at(vm, o, "#type")?,
        (DISPLAY, "showToast", []) => at(vm, o, "#showToast")?,
        (DISPLAY, "announceToChat", []) => at(vm, o, "#announceToChat")?,
        (DISPLAY, "hidden", []) => at(vm, o, "#hidden")?,
        (REWARDS, "<init>", args) if args.len() == 4 => {
            vm.set(o, "#experience", args[0])?;
            vm.set(o, "#loot", args[1])?;
            vm.set(o, "#recipes", args[2])?;
            vm.set(o, "#function", args[3])?;
            Void
        }
        (REWARDS, "experience", []) => at(vm, o, "#experience")?,
        (REWARDS, "loot", []) => at(vm, o, "#loot")?,
        (REWARDS, "recipes", []) => at(vm, o, "#recipes")?,
        (REWARDS, "function", []) => at(vm, o, "#function")?,
        (REWARDS, "grant", [_]) => Void,
        (REWARDS_BUILDER, "<init>", []) => {
            vm.set(o, "#experience", I(0))?;
            let __t7 = vm.sequence(LIST, &[])?;
            vm.set(o, "#loot", __t7)?;
            let __t8 = vm.sequence(LIST, &[])?;
            vm.set(o, "#recipes", __t8)?;
            let __t18 = optional(vm, None)?;
            vm.set(o, "#function", __t18)?;
            Void
        }
        (REWARDS_BUILDER, "experience", [I(n)]) => {
            let b = vm.alloc(REWARDS_BUILDER)?;
            vm.call(h, b, &Method::new(REWARDS_BUILDER, "<init>", "()V"), &[])?;
            vm.set(b, "#experience", I(*n))?;
            b
        }
        (REWARDS_BUILDER, "loot", [loot]) => {
            let b = vm.alloc(REWARDS_BUILDER)?;
            vm.call(h, b, &Method::new(REWARDS_BUILDER, "<init>", "()V"), &[])?;
            let list = at(vm, b, "#loot")?;
            vm.obj_mut(list)?.elements.push(*loot);
            b
        }
        (REWARDS_BUILDER, "recipe", [recipe]) => {
            let b = vm.alloc(REWARDS_BUILDER)?;
            vm.call(h, b, &Method::new(REWARDS_BUILDER, "<init>", "()V"), &[])?;
            let list = at(vm, b, "#recipes")?;
            vm.obj_mut(list)?.elements.push(*recipe);
            b
        }
        (REWARDS_BUILDER, "function", [ident]) => {
            let b = vm.alloc(REWARDS_BUILDER)?;
            vm.call(h, b, &Method::new(REWARDS_BUILDER, "<init>", "()V"), &[])?;
            let __t19 = optional(vm, Some(*ident))?;
            vm.set(b, "#function", __t19)?;
            b
        }
        (REWARDS_BUILDER, "addExperience", [I(n)]) => {
            let cur = at(vm, o, "#experience")?.int()?;
            vm.set(o, "#experience", I(cur.saturating_add(*n)))?;
            o
        }
        (REWARDS_BUILDER, "addLootTable", [loot]) => {
            let list = at(vm, o, "#loot")?;
            vm.obj_mut(list)?.elements.push(*loot);
            o
        }
        (REWARDS_BUILDER, "addRecipe", [recipe]) => {
            let list = at(vm, o, "#recipes")?;
            vm.obj_mut(list)?.elements.push(*recipe);
            o
        }
        (REWARDS_BUILDER, "runs", [ident]) => {
            let __t20 = optional(vm, Some(*ident))?;
            vm.set(o, "#function", __t20)?;
            o
        }
        (REWARDS_BUILDER, "build", []) => {
            let r = vm.alloc(REWARDS)?;
            let __t21 = at(vm, o, "#experience")?;
            vm.set(r, "#experience", __t21)?;
            let __t22 = at(vm, o, "#loot")?;
            vm.set(r, "#loot", __t22)?;
            let __t23 = at(vm, o, "#recipes")?;
            vm.set(r, "#recipes", __t23)?;
            let __t24 = at(vm, o, "#function")?;
            vm.set(r, "#function", __t24)?;
            r
        }
        (REQUIREMENTS, "<init>", [list]) => {
            vm.set(o, "#requirements", *list)?;
            Void
        }
        (REQUIREMENTS, "requirements", []) => at(vm, o, "#requirements")?,
        (REQUIREMENTS, "allOf", [collection]) => {
            let names = vm.obj(*collection)?.elements.clone();
            let group = vm.sequence(LIST, &names)?;
            let list = vm.sequence(LIST, &[group])?;
            let req = vm.alloc(REQUIREMENTS)?;
            vm.set(req, "#requirements", list)?;
            req
        }
        (REQUIREMENTS, "anyOf", [collection]) => {
            let names = vm.obj(*collection)?.elements.clone();
            let mut groups = Vec::new();
            for name in names {
                groups.push(vm.sequence(LIST, &[name])?);
            }
            let list = vm.sequence(LIST, &groups)?;
            let req = vm.alloc(REQUIREMENTS)?;
            vm.set(req, "#requirements", list)?;
            req
        }
        (REQUIREMENTS, "size", []) => {
            let list = at(vm, o, "#requirements")?;
            I(vm.obj(list)?.elements.len() as i32)
        }
        (REQUIREMENTS, "isEmpty", []) => {
            let list = at(vm, o, "#requirements")?;
            I(vm.obj(list)?.elements.is_empty() as i32)
        }
        (REQUIREMENTS, "names", []) => {
            let list = at(vm, o, "#requirements")?;
            let mut names = Vec::new();
            for group in vm.obj(list)?.elements.clone() {
                for name in vm.obj(group)?.elements.clone() {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            vm.sequence(SET, &names)?
        }
        (REQUIREMENTS, "test", [pred]) => {
            let list = at(vm, o, "#requirements")?;
            let mut ok = true;
            for group in vm.obj(list)?.elements.clone() {
                let mut any = false;
                for name in vm.obj(group)?.elements.clone() {
                    if vm.apply(h, *pred, &[name])?.boolean()? {
                        any = true;
                        break;
                    }
                }
                if !any {
                    ok = false;
                    break;
                }
            }
            I(ok as i32)
        }
        (REQUIREMENTS, "count", [pred]) => {
            let list = at(vm, o, "#requirements")?;
            let mut count = 0;
            for group in vm.obj(list)?.elements.clone() {
                let mut any = false;
                for name in vm.obj(group)?.elements.clone() {
                    if vm.apply(h, *pred, &[name])?.boolean()? {
                        any = true;
                        break;
                    }
                }
                if any {
                    count += 1;
                }
            }
            I(count)
        }
        (REQUIREMENTS, "validate", [_]) => vm.alloc("com/mojang/serialization/DataResult")?,
        (STRATEGY, "create", [collection]) => {
            let names = vm.obj(*collection)?.elements.clone();
            let req = vm.alloc(REQUIREMENTS)?;
            let groups = if text(vm, o)? == "OR" {
                let mut groups = Vec::new();
                for name in names {
                    groups.push(vm.sequence(LIST, &[name])?);
                }
                groups
            } else {
                vec![vm.sequence(LIST, &names)?]
            };
            let list = vm.sequence(LIST, &groups)?;
            vm.set(req, "#requirements", list)?;
            req
        }
        (TEMPLATE, "<init>", [item]) => {
            let __t25 = empty_patch(vm)?;
            let t = template(vm, *item, 1, __t25)?;
            for (k, v) in vm.obj(t)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            Void
        }
        (TEMPLATE, "<init>", [item, I(count)]) => {
            let __t26 = empty_patch(vm)?;
            let t = template(vm, *item, *count, __t26)?;
            for (k, v) in vm.obj(t)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            Void
        }
        (TEMPLATE, "<init>", [item, patch]) => {
            let t = template(vm, *item, 1, *patch)?;
            for (k, v) in vm.obj(t)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            Void
        }
        (TEMPLATE, "<init>", [holder, I(count), patch]) => {
            let item = item_of(vm, *holder)?;
            let t = template(vm, item, *count, *patch)?;
            for (k, v) in vm.obj(t)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            Void
        }
        (TEMPLATE, "fromNonEmptyStack" | "fromStack", [stack]) => {
            template_from_stack(vm, *stack, None)?
        }
        (TEMPLATE, "fromNonEmptyStack", [stack, I(count)]) => {
            template_from_stack(vm, *stack, Some(*count))?
        }
        (TEMPLATE, "withCount", [I(count)]) => {
            let item = at(vm, o, "#item")?;
            let patch = at(vm, o, "#components")?;
            template(vm, item, *count, patch)?
        }
        (TEMPLATE, "create", []) => {
            let item = at(vm, o, "#item")?;
            let count = at(vm, o, "#count")?.int()?;
            game::stack_from_item(vm, item, count)?
        }
        (TEMPLATE, "item" | "typeHolder", []) => {
            if let Some(holder) = vm.obj(o)?.get("#holder") {
                holder
            } else {
                let holder = vm.alloc(HOLDER_REF)?;
                let __t27 = at(vm, o, "#item")?;
                vm.set(holder, "#value", __t27)?;
                holder
            }
        }
        (TEMPLATE, "count", []) => at(vm, o, "#count")?,
        (TEMPLATE, "components", []) => at(vm, o, "#components")?,
        (TEMPLATE, "get", _) => {
            let item = at(vm, o, "#item")?;
            let count = at(vm, o, "#count")?.int()?;
            game::stack_from_item(vm, item, count)?
        }
        (CRITERION_PROGRESS, "<init>", []) => {
            vm.set(o, "#obtained", Null)?;
            Void
        }
        (CRITERION_PROGRESS, "<init>", [instant]) => {
            vm.set(o, "#obtained", *instant)?;
            Void
        }
        (CRITERION_PROGRESS, "isDone", []) => {
            I((vm.obj(o)?.get("#obtained").unwrap_or(Null) != Null) as i32)
        }
        (CRITERION_PROGRESS, "grant", []) => {
            let instant = now_instant(vm, h)?;
            vm.set(o, "#obtained", instant)?;
            Void
        }
        (CRITERION_PROGRESS, "revoke", []) => {
            vm.set(o, "#obtained", Null)?;
            Void
        }
        (CRITERION_PROGRESS, "getObtained", []) => {
            let obtained = vm.obj(o)?.get("#obtained").filter(|v| *v != Null);
            optional(vm, obtained)?
        }
        (PROGRESS, "<init>", []) => {
            let __t9 = vm.sequence(MAP, &[])?;
            vm.set(o, "#criteria", __t9)?;
            let __t28 = requirements_empty(vm)?;
            vm.set(o, "#requirements", __t28)?;
            Void
        }
        (PROGRESS, "update", [req]) => {
            vm.set(o, "#requirements", *req)?;
            Void
        }
        (PROGRESS, "getCriterion", [name]) => {
            let key = text(vm, *name)?;
            let map = at(vm, o, "#criteria")?;
            let mut found = Null;
            let elems = vm.obj(map)?.elements.clone();
            for pair in elems.chunks(2) {
                if pair.len() == 2 && text(vm, pair[0])? == key {
                    found = pair[1];
                    break;
                }
            }
            if found == Null {
                let cp = vm.alloc(CRITERION_PROGRESS)?;
                vm.set(cp, "#obtained", Null)?;
                vm.set(o, &format!("#criterion/{key}"), cp)?;
                found = cp;
            }
            found
        }
        (PROGRESS, "grantProgress", [name]) => {
            let key = text(vm, *name)?;
            let cp = vm.call(
                h,
                o,
                &Method::new(PROGRESS, "getCriterion", "(Ljava/lang/String;)Lnet/minecraft/advancements/CriterionProgress;"),
                &[*name],
            )?;
            vm.call(h, cp, &Method::new(CRITERION_PROGRESS, "grant", "()V"), &[])?;
            vm.set(o, &format!("#done/{key}"), I(1))?;
            I(1)
        }
        (PROGRESS, "revokeProgress", [name]) => {
            let key = text(vm, *name)?;
            let cp = vm.call(
                h,
                o,
                &Method::new(PROGRESS, "getCriterion", "(Ljava/lang/String;)Lnet/minecraft/advancements/CriterionProgress;"),
                &[*name],
            )?;
            vm.call(h, cp, &Method::new(CRITERION_PROGRESS, "revoke", "()V"), &[])?;
            vm.set(o, &format!("#done/{key}"), I(0))?;
            I(1)
        }
        (PROGRESS, "isDone", []) => {
            let req = at(vm, o, "#requirements")?;
            let list = at(vm, req, "#requirements")?;
            let mut done = true;
            for group in vm.obj(list)?.elements.clone() {
                let mut any = false;
                for name in vm.obj(group)?.elements.clone() {
                    let key = text(vm, name)?;
                    if vm.obj(o)?.get(&format!("#done/{key}")) == Some(I(1)) {
                        any = true;
                        break;
                    }
                }
                if !any {
                    done = false;
                    break;
                }
            }
            I(done as i32)
        }
        (PROGRESS, "hasProgress", []) => {
            let any = vm
                .obj(o)?
                .fields
                .iter()
                .any(|(k, v)| k.starts_with("#done/") && *v == I(1));
            I(any as i32)
        }
        (PROGRESS, "getPercent", []) => {
            let (done, total) = progress_counts(vm, o)?;
            F(if total == 0 { 0.0 } else { done as f32 / total as f32 })
        }
        (PROGRESS, "getProgressText", []) => {
            let (done, total) = progress_counts(vm, o)?;
            component(vm, &format!("{done}/{total}"))?
        }
        (PROGRESS, "getRemainingCriteria" | "getCompletedCriteria", []) => {
            let req = at(vm, o, "#requirements")?;
            let list = at(vm, req, "#requirements")?;
            let mut names = Vec::new();
            for group in vm.obj(list)?.elements.clone() {
                for name in vm.obj(group)?.elements.clone() {
                    let key = text(vm, name)?;
                    let done = vm.obj(o)?.get(&format!("#done/{key}")) == Some(I(1));
                    if (n == "getCompletedCriteria") == done {
                        names.push(name);
                    }
                }
            }
            vm.sequence("java/lang/Iterable", &names)?
        }
        (PROGRESS, "getFirstProgressDate", []) => {
            let mut first: Option<(i64, i32, Value)> = None;
            let fields = vm.obj(o)?.fields.clone();
            for (key, cp) in fields {
                if !key.starts_with("#criterion/") {
                    continue;
                }
                let Some(obtained) = vm.obj(cp)?.get("#obtained") else { continue };
                if obtained == Null {
                    continue;
                }
                let seconds = vm
                    .obj(obtained)?
                    .get("#seconds")
                    .map_or(0, |v| v.long().unwrap_or(0));
                let nanos = vm
                    .obj(obtained)?
                    .get("#nanos")
                    .map_or(0, |v| v.int().unwrap_or(0));
                let better = match &first {
                    None => true,
                    Some((s, n, _)) => (seconds, nanos) < (*s, *n),
                };
                if better {
                    first = Some((seconds, nanos, obtained));
                }
            }
            optional(vm, first.map(|(_, _, v)| v))?
        }
        (PROGRESS, "compareTo", [other]) => {
            let (done, total) = progress_counts(vm, o)?;
            let (odone, ototal) = progress_counts(vm, *other).unwrap_or((0, 0));
            let a = if total == 0 { 0.0 } else { done as f32 / total as f32 };
            let b = if ototal == 0 { 0.0 } else { odone as f32 / ototal as f32 };
            I(if a < b { -1 } else if a > b { 1 } else { 0 })
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}
