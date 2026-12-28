//! Read-only block entity snapshots for extended menus. The Java factory and
//! its valid blocks come from local registration. The wire contributes data,
//! never a class or a factory.
use super::*;
use game::{at, component, empty};

const ENTITY: &str = "net/minecraft/world/level/block/entity/BlockEntity";
const STATE: &str = "net/minecraft/world/level/block/state/BlockState";
const INPUT: &str = "net/minecraft/world/level/storage/ValueInput";
const LEVEL: &str = "net/minecraft/world/level/Level";
const CLIENT_LEVEL: &str = "net/minecraft/client/multiplayer/ClientLevel";
const ACCESS: &str = "net/minecraft/world/inventory/ContainerLevelAccess";
const CONTENTS: &str = "net/minecraft/world/item/component/ItemContainerContents";

fn factory(vm: &Vm, h: &Host, id: &str, block: &str) -> Option<(Value, Value, Value)> {
    let ty = *h.game.registered.get(&format!("BLOCK_ENTITY_TYPE/{id}"))?;
    let block = *h.game.blocks.get(block)?;
    let valid = vm.obj(ty).ok()?.get("#blocks")?;
    if !vm.obj(valid).ok()?.elements.contains(&block) {
        return None;
    }
    Some((ty, block, vm.obj(ty).ok()?.get("#factory")?))
}

impl Runtime {
    pub fn accepts_block_entity(&self, id: &str, block: &str) -> bool {
        factory(&self.vm, &self.host, id, block).is_some()
    }
}

/// Bind to the exact position supplied to the registered screen codec.
/// Instantiation is deferred until the guest calls Level.getBlockEntity.
pub(super) fn attach(
    vm: &mut Vm,
    h: &Host,
    pos: Value,
    id: &str,
    block: &str,
    tag: Value,
) -> Result<()> {
    let Some((ty, block, _)) = factory(vm, h, id, block) else {
        return Ok(());
    };
    let state = vm.alloc(STATE)?;
    vm.set(state, "#block", block)?;
    vm.set(pos, "#state", state)?;
    vm.set(pos, "#type", ty)?;
    vm.set(pos, "#data", tag)
}

fn entity(vm: &mut Vm, h: &mut Host, level: Value, pos: Value) -> Result<Value> {
    if let Some(v) = vm.obj(pos)?.get("#entity") {
        return Ok(v);
    }
    let Some(ty) = vm.obj(pos)?.get("#type") else {
        return Ok(Null);
    };
    let state = at(vm, pos, "#state")?;
    let obj = vm.apply(h, at(vm, ty, "#factory")?, &[pos, state])?;
    if at(vm, obj, "#type")? != ty || at(vm, obj, "worldPosition")? != pos {
        return Err("block entity identity mismatch".into());
    }
    vm.set(pos, "#entity", obj)?;
    vm.call(
        h,
        obj,
        &Method::new(ENTITY, "setLevel", "(Lnet/minecraft/world/level/Level;)V"),
        &[level],
    )?;
    let input = vm.alloc(INPUT)?;
    vm.set(input, "#tag", at(vm, pos, "#data")?)?;
    vm.call(
        h,
        obj,
        &Method::new(
            ENTITY,
            "loadAdditional",
            "(Lnet/minecraft/world/level/storage/ValueInput;)V",
        ),
        &[input],
    )?;
    Ok(obj)
}

fn field(vm: &Vm, tag: Value, key: &str) -> Option<Value> {
    vm.obj(tag).ok()?.get(&format!("#k/{key}"))
}
fn integer(vm: &Vm, tag: Value) -> Result<i32> {
    match tag::kind(vm, tag)? {
        1..=3 => tag::raw(vm, tag)?.int(),
        _ => Err("expected integral value".into()),
    }
}

fn persistent_stack(vm: &mut Vm, h: &Host, tag: Value, depth: u8) -> Result<Value> {
    if depth > 8 || tag::kind(vm, tag)? != 10 {
        return Err("invalid stored stack".into());
    }
    let Some(id) = field(vm, tag, "id") else {
        return empty(vm);
    };
    let id = vm.text(tag::raw(vm, id)?)?.to_owned();
    if id == "minecraft:air" {
        return empty(vm);
    }
    let count = field(vm, tag, "count")
        .map(|n| integer(vm, n))
        .transpose()?
        .unwrap_or(1);
    if !(1..=99).contains(&count) {
        return Err("stored stack count".into());
    }
    let item = if let Some(&item) = h.game.items.get(&id) {
        item
    } else if h
        .game
        .registry
        .get("ITEM")
        .is_some_and(|set| set.contains(&id))
    {
        vm.intern("net/minecraft/world/item/Item", &id)?
    } else {
        return Err("unknown stored item".into());
    };
    let stack = game::stack_from_item(vm, item, count)?;
    if let Some(patch) = field(vm, tag, "components") {
        let entries = tag::entries(vm, patch)?
            .map(|(s, t)| (s.to_owned(), t))
            .collect::<Vec<_>>();
        for (key, data) in entries {
            let name = key.strip_prefix('!').unwrap_or(&key);
            let Some(&ty) = h.game.components.get(name) else {
                continue;
            };
            if key.starts_with('!') {
                vm.set(stack, &component(ty)?, Null)?;
            } else if let Some(codec) = vm.obj(ty)?.get("#persistent")
                && let Some(value) = persistent(vm, h, codec, data, depth + 1)?
            {
                vm.set(stack, &component(ty)?, value)?;
            }
        }
    }
    Ok(stack)
}

fn persistent(
    vm: &mut Vm,
    h: &Host,
    codec: Value,
    data: Value,
    depth: u8,
) -> Result<Option<Value>> {
    if depth > 8 {
        return Err("stored component depth".into());
    }
    let (boxed, value) = match vm.text(codec)? {
        "net/minecraft/world/item/ItemStack.OPTIONAL_CODEC"
        | "net/minecraft/world/item/ItemStack.CODEC" => {
            return Ok(Some(persistent_stack(vm, h, data, depth)?));
        }
        "net/minecraft/world/item/component/ItemContainerContents.CODEC" => {
            if tag::kind(vm, data)? != 9 {
                return Err("expected container list".into());
            }
            let entries = vm.obj(tag::raw(vm, data)?)?.elements.clone();
            if entries.len() > 256 {
                return Err("stored container length".into());
            }
            let empty = empty(vm)?;
            let mut items = Vec::new();
            for entry in entries {
                let idx = integer(vm, field(vm, entry, "slot").ok_or("no stored slot")?)?;
                if !(0..256).contains(&idx) {
                    return Err("invalid stored slot".into());
                }
                let idx = idx as usize;
                if items.len() <= idx {
                    items.resize(idx + 1, empty);
                }
                items[idx] = persistent_stack(
                    vm,
                    h,
                    field(vm, entry, "item").ok_or("no stored item")?,
                    depth + 1,
                )?;
            }
            return Ok(Some(vm.sequence(CONTENTS, &items)?));
        }
        "net/minecraft/nbt/CompoundTag.CODEC" if tag::kind(vm, data)? == 10 => {
            return Ok(Some(data));
        }
        "INT" => ("Integer", I(integer(vm, data)?)),
        "BOOL" => ("Boolean", I((integer(vm, data)? != 0) as i32)),
        "LONG" if tag::kind(vm, data)? == 4 => ("Long", tag::raw(vm, data)?),
        "FLOAT" if tag::kind(vm, data)? == 5 => ("Float", tag::raw(vm, data)?),
        "DOUBLE" if tag::kind(vm, data)? == 6 => ("Double", tag::raw(vm, data)?),
        "STRING" if tag::kind(vm, data)? == 8 => return Ok(Some(tag::raw(vm, data)?)),
        _ => return Ok(None),
    };
    let obj = vm.alloc(&format!("java/lang/{boxed}"))?;
    vm.set(obj, "#value", value)?;
    Ok(Some(obj))
}

pub(super) fn binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let (c, n) = (m.owner.as_str(), m.name.as_str());
    let value = match (c, n, a) {
        (LEVEL | CLIENT_LEVEL, "getBlockEntity", [pos]) => entity(vm, h, o, *pos)?,
        (LEVEL | CLIENT_LEVEL, "getBlockState", [pos]) => at(vm, *pos, "#state")?,
        (STATE, "getBlock", []) => at(vm, o, "#block")?,
        (STATE, "is", [block]) if vm.kind(*block)? != "net/minecraft/tags/TagKey" => {
            I((at(vm, o, "#block")? == *block) as i32)
        }
        (ACCESS, "create", [level, pos]) => vm.sequence(ACCESS, &[*level, *pos])?,
        (ENTITY, "<init>", [ty, pos, state]) => {
            vm.set(o, "#type", *ty)?;
            vm.set(o, "worldPosition", *pos)?;
            vm.set(o, "blockState", *state)?;
            Void
        }
        (ENTITY, "setLevel", [level]) => {
            vm.set(o, "level", *level)?;
            Void
        }
        (ENTITY, "getLevel", []) => vm.obj(o)?.get("level").unwrap_or(Null),
        (ENTITY, "getBlockPos", []) => at(vm, o, "worldPosition")?,
        (ENTITY, "getBlockState", []) => at(vm, o, "blockState")?,
        (ENTITY, "getType", []) => at(vm, o, "#type")?,
        (ENTITY, "loadAdditional", [_]) => Void,
        (INPUT, "read", [key, codec]) => {
            let opt = vm.alloc("java/util/Optional")?;
            if let Some(data) = field(vm, at(vm, o, "#tag")?, vm.text(*key)?)
                && let Some(value) = persistent(vm, h, *codec, data, 0)?
            {
                vm.set(opt, "#some", value)?;
            }
            opt
        }
        (
            INPUT,
            "getBooleanOr" | "getByteOr" | "getShortOr" | "getIntOr" | "getFloatOr" | "getDoubleOr"
            | "getLongOr" | "getStringOr",
            [_, _],
        ) => {
            let mut method = m.clone();
            method.owner = game::TAG.to_owned();
            return tag::binding(vm, &method, at(vm, o, "#tag")?, a);
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}
