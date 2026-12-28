//! Fabric fluid transfer values. Variants are interned by fluid id and never
//! carry a live storage or world handle.
use super::*;
use game::at;

const VARIANT: &str = "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant";
const TRANSFER: &str = "net/fabricmc/fabric/api/transfer/v1/storage/TransferVariant";
const STORAGE: &str = "net/fabricmc/fabric/api/transfer/v1/fluid/FluidStorage";
const STORAGE_UTIL: &str = "net/fabricmc/fabric/api/transfer/v1/fluid/FluidStorageUtil";
const SINGLE: &str = "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage";
const SINGLE_VARIANT: &str = "net/fabricmc/fabric/api/transfer/v1/storage/base/SingleVariantStorage";
const EMPTY_STORAGE: &str = "net/fabricmc/fabric/api/transfer/v1/fluid/base/EmptyItemFluidStorage";
const FULL_STORAGE: &str = "net/fabricmc/fabric/api/transfer/v1/fluid/base/FullItemFluidStorage";
const BLOCK_LOOKUP: &str = "net/fabricmc/fabric/api/lookup/v1/block/BlockApiLookup";
const ITEM_LOOKUP: &str = "net/fabricmc/fabric/api/lookup/v1/item/ItemApiLookup";
const EVENT: &str = "net/fabricmc/fabric/api/event/Event";
const FLUID: &str = "net/minecraft/world/level/material/Fluid";
const ID: &str = "net/minecraft/resources/Identifier";
const CODEC: &str = "com/mojang/serialization/Codec";
const STREAM: &str = "net/minecraft/network/codec/StreamCodec";
const PATCH: &str = "net/minecraft/core/component/DataComponentPatch";
const MAP: &str = "net/minecraft/core/component/DataComponentMap";
const CONTAINER_CONTEXT: &str = "net/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext";

fn fluid_id(vm: &Vm, fluid: Value) -> Result<String> {
    if let Some(id) = vm.obj(fluid)?.get("#id") {
        return Ok(vm.text(id)?.to_owned());
    }
    Ok(vm.text(fluid)?.to_owned())
}
fn variant(vm: &mut Vm, id: &str) -> Result<Value> {
    vm.intern(VARIANT, id)
}
fn fluid_for(h: &Host, vm: &mut Vm, id: &str) -> Result<Value> {
    if let Some(&fluid) = h.game.registered.get(&format!("FLUID/{id}")) {
        return Ok(fluid);
    }
    vm.intern(FLUID, id)
}
fn empty_patch(vm: &mut Vm) -> Result<Value> {
    let patch = vm.intern(PATCH, "EMPTY")?;
    if vm.obj(patch)?.get("#map").is_none() {
        let map = vm.alloc(MAP)?;
        vm.set(patch, "#map", map)?;
    }
    Ok(patch)
}
fn lookup_id(vm: &Vm, value: Value) -> String {
    if let Ok(obj) = vm.obj(value) {
        for key in ["#id", "#item", "#block", "#type"] {
            if let Some(inner) = obj.get(key) {
                if let Ok(text) = vm.text(inner) {
                    if !text.is_empty() {
                        return text.to_owned();
                    }
                }
                if let Ok(inner_obj) = vm.obj(inner) {
                    if let Some(id) = inner_obj.get("#id") {
                        if let Ok(text) = vm.text(id) {
                            return text.to_owned();
                        }
                    }
                }
            }
        }
    }
    vm.text(value).map(str::to_owned).unwrap_or_default()
}
fn lookup_provider(vm: &Vm, o: Value, key: &str) -> Option<Value> {
    vm.obj(o).ok()?.get(&format!("#provider/{key}")).filter(|v| *v != Null)
}
fn lookup_self(vm: &Vm, o: Value, key: &str) -> bool {
    vm.obj(o)
        .ok()
        .and_then(|obj| obj.get(&format!("#self/{key}")))
        .is_some_and(|v| v != Null)
}
fn flatten_targets(vm: &Vm, args: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for arg in args {
        let kind = vm.kind(*arg).unwrap_or("");
        if kind.starts_with('[') || kind == "java/util/List" || kind == "java/util/Collection" {
            if let Ok(obj) = vm.obj(*arg) {
                out.extend(obj.elements.iter().copied());
                continue;
            }
        }
        out.push(*arg);
    }
    out
}
fn lookup_fallbacks(vm: &Vm, o: Value) -> Vec<Value> {
    vm.obj(o)
        .ok()
        .and_then(|obj| obj.get("#fallbacks"))
        .and_then(|list| vm.obj(list).ok())
        .map(|list| list.elements.clone())
        .unwrap_or_default()
}
fn lambda_arity(vm: &Vm, provider: Value) -> Option<usize> {
    let lambda = vm.obj(provider).ok()?.lambda.clone()?;
    let method = Method::new("", "", &lambda.sam);
    let sig = method.signature().ok()?;
    Some(sig.args.len())
}
fn lookup_call_provider(
    h: &mut Host,
    vm: &mut Vm,
    provider: Value,
    args: &[Value],
) -> Result<Value> {
    if provider == Null {
        return Ok(Null);
    }
    if let Some(lambda) = vm.obj(provider)?.lambda.clone() {
        return vm.call(
            h,
            provider,
            &Method::new(&lambda.name, &lambda.name, &lambda.sam),
            args,
        );
    }
    let kind = vm.kind(provider)?.to_owned();
    if let Some(file) = vm.classes.file(&kind) {
        if let Some(method) = file
            .methods
            .iter()
            .find(|method| method.name == "apply" && method.descriptor.starts_with('('))
        {
            return vm.call(
                h,
                provider,
                &Method::new(&kind, "apply", &method.descriptor),
                args,
            );
        }
    }
    let desc = match args.len() {
        2 => "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        3 => "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        4 => "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        5 => "(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        _ => "(Ljava/lang/Object;)Ljava/lang/Object;",
    };
    vm.call(h, provider, &Method::new(&kind, "apply", desc), args)
}
fn storage_variant(h: &mut Host, vm: &mut Vm, storage: Value) -> Result<Value> {
    if let Some(v) = vm.obj(storage)?.get("#variant") {
        if v != Null {
            return Ok(v);
        }
    }
    let kind = vm.kind(storage)?.to_owned();
    vm.call(
        h,
        storage,
        &Method::new(
            &kind,
            "getResource",
            "()Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;",
        ),
        &[],
    )
}
fn storage_amount(h: &mut Host, vm: &mut Vm, storage: Value) -> Result<i64> {
    if let Some(v) = vm.obj(storage)?.get("#amount") {
        if let Ok(amount) = v.long() {
            return Ok(amount);
        }
    }
    let kind = vm.kind(storage)?.to_owned();
    let value = vm.call(h, storage, &Method::new(&kind, "getAmount", "()J"), &[])?;
    value.long()
}
fn storage_insert(
    h: &mut Host,
    vm: &mut Vm,
    storage: Value,
    wanted: Value,
    amount: i64,
) -> Result<i64> {
    if let Ok(obj) = vm.obj(storage) {
        if obj.get("#variant").is_some() && obj.get("#amount").is_some() && obj.get("#capacity").is_some() {
            let cur = obj.get("#amount").unwrap_or(J(0)).long()?;
            let cap = obj.get("#capacity").unwrap_or(J(0)).long()?;
            let cur_var = obj.get("#variant").unwrap_or(Null);
            let blank = cur_var == Null || vm.text(cur_var).ok() == Some("minecraft:empty");
            let same = blank || vm.text(cur_var).ok() == vm.text(wanted).ok();
            if !same || amount <= 0 {
                return Ok(0);
            }
            let inserted = amount.min((cap - cur).max(0));
            if inserted > 0 {
                vm.set(storage, "#variant", wanted)?;
                vm.set(storage, "#amount", J(cur + inserted))?;
            }
            return Ok(inserted);
        }
    }
    let kind = vm.kind(storage)?.to_owned();
    let value = vm.call(
        h,
        storage,
        &Method::new(
            &kind,
            "insert",
            "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;JLnet/fabricmc/fabric/api/transfer/v1/transaction/TransactionContext;)J",
        ),
        &[wanted, J(amount), Null],
    )?;
    value.long()
}
fn storage_extract(
    h: &mut Host,
    vm: &mut Vm,
    storage: Value,
    wanted: Value,
    amount: i64,
) -> Result<i64> {
    if let Ok(obj) = vm.obj(storage) {
        if obj.get("#variant").is_some() && obj.get("#amount").is_some() {
            let cur = obj.get("#amount").unwrap_or(J(0)).long()?;
            let cur_var = obj.get("#variant").unwrap_or(Null);
            let blank = cur_var == Null || vm.text(cur_var).ok() == Some("minecraft:empty");
            if blank || amount <= 0 || vm.text(cur_var).ok() != vm.text(wanted).ok() {
                return Ok(0);
            }
            let extracted = amount.min(cur).max(0);
            let left = cur - extracted;
            vm.set(storage, "#amount", J(left))?;
            if left == 0 {
                let empty = variant(vm, "minecraft:empty")?;
                vm.set(storage, "#variant", empty)?;
            }
            return Ok(extracted);
        }
    }
    let kind = vm.kind(storage)?.to_owned();
    let value = vm.call(
        h,
        storage,
        &Method::new(
            &kind,
            "extract",
            "(Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;JLnet/fabricmc/fabric/api/transfer/v1/transaction/TransactionContext;)J",
        ),
        &[wanted, J(amount), Null],
    )?;
    value.long()
}
fn player_hand_stack(vm: &mut Vm, player: Value, hand: Value) -> Result<Value> {
    let off = vm.text(hand).ok() == Some("OFF_HAND");
    let inventory = vm
        .obj(player)?
        .get("inventory")
        .or_else(|| vm.obj(player).ok().and_then(|obj| obj.get("#inventory")));
    if let Some(inv) = inventory {
        if inv != Null {
            let selected = vm
                .obj(inv)?
                .get("selected")
                .or_else(|| vm.obj(inv).ok().and_then(|obj| obj.get("#selected")))
                .and_then(|v| v.int().ok())
                .unwrap_or(0)
                .max(0) as usize;
            let index = if off { 40 } else { selected };
            let items = vm
                .obj(inv)?
                .get("#items")
                .or_else(|| vm.obj(inv).ok().and_then(|obj| obj.get("items")));
            if let Some(items) = items {
                if let Some(stack) = vm.obj(items)?.elements.get(index).copied() {
                    return Ok(stack);
                }
            }
        }
    }
    Ok(Null)
}
fn value_field(vm: &Vm, value: Value, keys: &[&str]) -> Option<Value> {
    let obj = vm.obj(value).ok()?;
    for key in keys {
        if let Some(v) = obj.get(&format!("#{key}")) {
            if v != Null {
                return Some(v);
            }
        }
        if let Some(v) = obj.get(*key) {
            if v != Null {
                return Some(v);
            }
        }
    }
    for map_key in ["#map", "#entries"] {
        if let Some(map) = obj.get(map_key) {
            if let Ok(map_obj) = vm.obj(map) {
                for pair in map_obj.elements.chunks(2) {
                    if let Some(k) = pair.first() {
                        if keys.iter().any(|key| vm.text(*k).ok() == Some(*key)) {
                            if let Some(v) = pair.get(1) {
                                return Some(*v);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}
fn world_block_state(h: &mut Host, vm: &mut Vm, level: Value, pos: Value) -> Result<Value> {
    if let Some(state) = vm
        .obj(level)?
        .get("#state")
        .or_else(|| vm.obj(pos).ok().and_then(|obj| obj.get("#state")))
    {
        if state != Null {
            return Ok(state);
        }
    }
    let kind = vm.kind(level)?.to_owned();
    if vm.classes.file(&kind).is_some_and(|file| {
        file.methods.iter().any(|method| {
            method.name == "getBlockState"
                && method.descriptor.starts_with("(Lnet/minecraft/core/BlockPos;)")
        })
    }) {
        let state = vm.call(
            h,
            level,
            &Method::new(
                &kind,
                "getBlockState",
                "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState;",
            ),
            &[pos],
        )?;
        if state != Null {
            return Ok(state);
        }
    }
    Ok(Null)
}
fn world_block_entity(h: &mut Host, vm: &mut Vm, level: Value, pos: Value) -> Result<Value> {
    if let Some(entity) = vm
        .obj(level)?
        .get("#blockEntity")
        .or_else(|| vm.obj(pos).ok().and_then(|obj| obj.get("#blockEntity")))
        .or_else(|| vm.obj(pos).ok().and_then(|obj| obj.get("#entity")))
    {
        if entity != Null {
            return Ok(entity);
        }
    }
    let kind = vm.kind(level)?.to_owned();
    if vm.classes.file(&kind).is_some_and(|file| {
        file.methods.iter().any(|method| {
            method.name == "getBlockEntity"
                && method.descriptor.starts_with("(Lnet/minecraft/core/BlockPos;)")
        })
    }) {
        let entity = vm.call(
            h,
            level,
            &Method::new(
                &kind,
                "getBlockEntity",
                "(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/entity/BlockEntity;",
            ),
            &[pos],
        )?;
        if entity != Null {
            return Ok(entity);
        }
    }
    Ok(Null)
}

fn fluid_item_lookup(vm: &mut Vm) -> Result<Value> {
    let v = vm.intern(ITEM_LOOKUP, "fabric:fluid_storage/item")?;
    if vm.obj(v)?.get("#id").is_none() {
        let id = vm.intern(ID, "fabric:fluid_storage/item")?;
        vm.set(v, "#id", id)?;
    }
    Ok(v)
}
fn clone_stack(vm: &mut Vm, stack: Value) -> Result<Value> {
    let kind = vm.kind(stack)?.to_owned();
    let copy = vm.alloc(&kind)?;
    for (key, value) in vm.obj(stack)?.fields.clone() {
        vm.set(copy, &key, value)?;
    }
    Ok(copy)
}
fn player_is_creative(vm: &Vm, player: Value) -> bool {
    let Ok(obj) = vm.obj(player) else { return false };
    if obj
        .get("#creative")
        .or_else(|| obj.get("creative"))
        .is_some_and(|v| v != Null && v.boolean().unwrap_or(false))
    {
        return true;
    }
    for key in ["abilities", "#abilities"] {
        if let Some(abilities) = obj.get(key) {
            if let Ok(abilities) = vm.obj(abilities) {
                if abilities
                    .get("creativeMode")
                    .or_else(|| abilities.get("#creativeMode"))
                    .is_some_and(|v| v != Null && v.boolean().unwrap_or(false))
                {
                    return true;
                }
            }
        }
    }
    false
}
fn find_item_storage(h: &mut Host, vm: &mut Vm, stack: Value) -> Result<Value> {
    if let Some(storage) = vm.obj(stack)?.get("#fluidStorage") {
        if storage != Null {
            return Ok(storage);
        }
    }
    if vm.obj(stack)?.get("#variant").is_some() && vm.obj(stack)?.get("#amount").is_some() {
        return Ok(stack);
    }
    let context = vm.alloc(CONTAINER_CONTEXT)?;
    vm.set(context, "#stack", stack)?;
    let lookup = fluid_item_lookup(vm)?;
    let result = vm.call(
        h,
        lookup,
        &Method::new(
            ITEM_LOOKUP,
            "find",
            "(Lnet/minecraft/world/item/ItemStack;Lnet/fabricmc/fabric/api/transfer/v1/context/ContainerItemContext;)Ljava/lang/Object;",
        ),
        &[stack, context],
    )?;
    if result == Null {
        return Ok(Null);
    }
    if vm.obj(result)?.get("#variant").is_some() || vm.obj(result)?.get("#amount").is_some() {
        return Ok(result);
    }
    let kind = vm.kind(result).unwrap_or("");
    if kind == STORAGE || kind == SINGLE || kind == SINGLE_VARIANT || kind == EMPTY_STORAGE || kind == FULL_STORAGE {
        return Ok(result);
    }
    Ok(Null)
}

pub(super) fn field(vm: &mut Vm, m: &Method) -> Result<Option<Value>> {
    let v = match (m.owner.as_str(), m.name.as_str()) {
        (STORAGE, "SIDED") => {
            let v = vm.intern(BLOCK_LOOKUP, "fabric:fluid_storage/sided")?;
            if vm.obj(v)?.get("#id").is_none() {
                let id = vm.intern(ID, "fabric:fluid_storage/sided")?;
                vm.set(v, "#id", id)?;
            }
            v
        }
        (STORAGE, "ITEM") => {
            let v = vm.intern(ITEM_LOOKUP, "fabric:fluid_storage/item")?;
            if vm.obj(v)?.get("#id").is_none() {
                let id = vm.intern(ID, "fabric:fluid_storage/item")?;
                vm.set(v, "#id", id)?;
            }
            v
        }
        (STORAGE, "GENERAL_COMBINED_PROVIDER") => {
            vm.intern(EVENT, "net/fabricmc/fabric/api/transfer/v1/fluid/FluidStorage.GENERAL_COMBINED_PROVIDER")?
        }
        (VARIANT, "CODEC") => vm.intern(CODEC, "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant.CODEC")?,
        (VARIANT, "PACKET_CODEC") => vm.intern(STREAM, "FLUID_VARIANT")?,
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
        (VARIANT, "blank", []) => variant(vm, "minecraft:empty")?,
        (VARIANT, "of", [fluid]) => {
            let id = fluid_id(vm, *fluid)?;
            variant(vm, &id)?
        }
        (VARIANT, "of", [fluid, _]) => {
            let id = fluid_id(vm, *fluid)?;
            variant(vm, &id)?
        }
        (VARIANT, "getFluid", []) => {
            let id = vm.text(o)?.to_owned();
            fluid_for(h, vm, &id)?
        }
        (VARIANT, "typeHolder", []) => {
            let id = vm.text(o)?.to_owned();
            let fluid = fluid_for(h, vm, &id)?;
            let holder = vm.alloc("net/minecraft/core/Holder$Reference")?;
            vm.set(holder, "#value", fluid)?;
            holder
        }
        (VARIANT, "withComponents", [_]) => o,
        (VARIANT | TRANSFER, "isBlank", []) => I((vm.text(o)? == "minecraft:empty") as i32),
        (VARIANT | TRANSFER, "getObject", []) => {
            let id = vm.text(o)?.to_owned();
            fluid_for(h, vm, &id)?
        }
        (VARIANT | TRANSFER, "getComponentsPatch", []) => empty_patch(vm)?,
        (VARIANT | TRANSFER, "getComponents", []) => vm.alloc(MAP)?,
        (VARIANT | TRANSFER, "hasComponents", []) => I(0),
        (VARIANT | TRANSFER, "componentsMatch", [_]) => I(1),
        (VARIANT | TRANSFER, "isOf", [fluid]) => {
            let id = fluid_id(vm, *fluid)?;
            I((vm.text(o)? == id) as i32)
        }
        (STORAGE, "combinedItemApiProvider", [item]) => {
            let id = vm
                .obj(*item)?
                .get("#id")
                .and_then(|v| vm.text(v).ok())
                .map(str::to_owned)
                .unwrap_or_else(|| vm.text(*item).unwrap_or("unknown").to_owned());
            vm.intern(EVENT, &format!("FluidStorage.combinedItemApiProvider/{id}"))?
        }
        (STORAGE_UTIL, "interactWithFluidStorage", [storage, player, hand]) => {
            let stack = player_hand_stack(vm, *player, *hand)?;
            if stack == Null {
                I(0)
            } else {
                let creative = player_is_creative(vm, *player);
                let original_stack = stack;
                let working_stack = if creative {
                    clone_stack(vm, stack)?
                } else {
                    stack
                };
                let item_storage = find_item_storage(h, vm, working_stack)?;
                if item_storage == Null {
                    I(0)
                } else {
                    let block_variant = storage_variant(h, vm, *storage)?;
                    let block_amount = storage_amount(h, vm, *storage)?;
                    let block_blank = block_variant == Null || vm.text(block_variant).ok() == Some("minecraft:empty");
                    let mut moved = false;
                    if !block_blank && block_amount > 0 {
                        let inserted = storage_insert(h, vm, item_storage, block_variant, block_amount)?;
                        if inserted > 0 {
                            let _ = storage_extract(h, vm, *storage, block_variant, inserted)?;
                            moved = true;
                        }
                    }
                    if !moved {
                        let item_variant = storage_variant(h, vm, item_storage)?;
                        let item_amount = storage_amount(h, vm, item_storage)?;
                        let item_blank = item_variant == Null || vm.text(item_variant).ok() == Some("minecraft:empty");
                        if !item_blank && item_amount > 0 {
                            let inserted = storage_insert(h, vm, *storage, item_variant, item_amount)?;
                            if inserted > 0 {
                                let _ = storage_extract(h, vm, item_storage, item_variant, inserted)?;
                                moved = true;
                            }
                        }
                    }
                    if moved && creative && working_stack != original_stack {
                        if let Some(inventory) = vm
                            .obj(*player)?
                            .get("inventory")
                            .or_else(|| vm.obj(*player).ok().and_then(|obj| obj.get("#inventory")))
                        {
                            if let Some(items) = vm
                                .obj(inventory)?
                                .get("#items")
                                .or_else(|| vm.obj(inventory).ok().and_then(|obj| obj.get("items")))
                            {
                                if !vm.obj(items)?.elements.contains(&working_stack) {
                                    vm.obj_mut(items)?.elements.push(working_stack);
                                }
                            }
                        }
                    }
                    I(moved as i32)
                }
            }
        }
        (CONTAINER_CONTEXT, "withConstant", [stack]) => {
            let context = vm.alloc(CONTAINER_CONTEXT)?;
            vm.set(context, "#stack", *stack)?;
            context
        }
        (CONTAINER_CONTEXT, "withPlayer", [player, hand]) => {
            let context = vm.alloc(CONTAINER_CONTEXT)?;
            vm.set(context, "#player", *player)?;
            vm.set(context, "#hand", *hand)?;
            context
        }
        (CONTAINER_CONTEXT, "withInner", [inner]) => {
            let context = vm.alloc(CONTAINER_CONTEXT)?;
            vm.set(context, "#inner", *inner)?;
            context
        }
        (CONTAINER_CONTEXT, "getItemVariant", []) => {
            vm.obj(o)?.get("#stack").unwrap_or(Null)
        }
        (CONTAINER_CONTEXT, "getAmount", []) => {
            let stack = vm.obj(o)?.get("#stack").unwrap_or(Null);
            if stack == Null {
                J(0)
            } else {
                J(vm.obj(stack)?.get("#count").and_then(|v| v.int().ok()).unwrap_or(1) as i64)
            }
        }
        (BLOCK_LOOKUP | ITEM_LOOKUP, "get", [id, _, _]) => {
            let id = vm.text(*id)?.to_owned();
            let lookup = vm.intern(c, &id)?;
            if vm.obj(lookup)?.get("#id").is_none() {
                let ident = vm.intern(ID, &id)?;
                vm.set(lookup, "#id", ident)?;
            }
            lookup
        }
        (BLOCK_LOOKUP | ITEM_LOOKUP, "registerSelf", targets @ [_, ..]) => {
            for target in flatten_targets(vm, targets) {
                let id = lookup_id(vm, target);
                let kind = vm.kind(target).unwrap_or("").to_owned();
                let key = if kind.contains("BlockEntityType") {
                    format!("#self/be/{id}")
                } else if c == BLOCK_LOOKUP && kind.contains("Block") {
                    format!("#self/block/{id}")
                } else {
                    format!("#self/item/{id}")
                };
                vm.set(o, &key, I(1))?;
            }
            Void
        }
        (BLOCK_LOOKUP | ITEM_LOOKUP, "registerForBlocks", [provider, targets @ ..]) => {
            for target in flatten_targets(vm, targets) {
                let id = lookup_id(vm, target);
                vm.set(o, &format!("#provider/block/{id}"), *provider)?;
            }
            Void
        }
        (BLOCK_LOOKUP | ITEM_LOOKUP, "registerForBlockEntities" | "registerForBlockEntity", [provider, targets @ ..]) => {
            for target in flatten_targets(vm, targets) {
                let id = lookup_id(vm, target);
                vm.set(o, &format!("#provider/be/{id}"), *provider)?;
            }
            Void
        }
        (BLOCK_LOOKUP | ITEM_LOOKUP, "registerForItems", [provider, targets @ ..]) => {
            for target in flatten_targets(vm, targets) {
                let id = lookup_id(vm, target);
                vm.set(o, &format!("#provider/item/{id}"), *provider)?;
            }
            Void
        }
        (BLOCK_LOOKUP | ITEM_LOOKUP, "registerFallback", [provider]) => {
            let mut fallbacks = lookup_fallbacks(vm, o);
            fallbacks.push(*provider);
            let list = vm.sequence("java/util/List", &fallbacks)?;
            vm.set(o, "#fallbacks", list)?;
            Void
        }
        (ITEM_LOOKUP, "getProvider", [item]) => {
            let id = lookup_id(vm, *item);
            lookup_provider(vm, o, &format!("item/{id}")).unwrap_or(Null)
        }
        (BLOCK_LOOKUP, "getProvider", [target]) => {
            let kind = vm.kind(*target).unwrap_or("").to_owned();
            let id = lookup_id(vm, *target);
            let key = if kind.contains("BlockEntityType") {
                format!("be/{id}")
            } else if kind.contains("BlockState") {
                let block = vm.obj(*target)?.get("#block").unwrap_or(*target);
                format!("block/{}", lookup_id(vm, block))
            } else {
                format!("block/{id}")
            };
            lookup_provider(vm, o, &key).unwrap_or(Null)
        }
        (ITEM_LOOKUP, "find", [stack, context]) => {
            let item = vm.obj(*stack)?.get("#item").unwrap_or(*stack);
            let id = lookup_id(vm, item);
            let key = format!("item/{id}");
            if let Some(provider) = lookup_provider(vm, o, &key) {
                let result = lookup_call_provider(h, vm, provider, &[*stack, *context])?;
                if result != Null {
                    return Ok(Some(result));
                }
            }
            if lookup_self(vm, o, &key) {
                return Ok(Some(item));
            }
            for fallback in lookup_fallbacks(vm, o) {
                let result = lookup_call_provider(h, vm, fallback, &[*stack, *context])?;
                if result != Null {
                    return Ok(Some(result));
                }
            }
            Null
        }
        (BLOCK_LOOKUP, "find", args @ [level, pos, ..]) => {
            let (state, block_entity, context) = if args.len() >= 4
                && vm.kind(args[2]).ok().is_some_and(|kind| kind.contains("BlockState"))
            {
                (args[2], args[3], args.get(4).copied().unwrap_or(Null))
            } else {
                let state = world_block_state(h, vm, *level, *pos)?;
                let block_entity = world_block_entity(h, vm, *level, *pos)?;
                (state, block_entity, args.get(2).copied().unwrap_or(Null))
            };
            let state = if state == Null && block_entity != Null {
                let kind = vm.kind(block_entity)?.to_owned();
                if vm.classes.file(&kind).is_some_and(|file| {
                    file.methods.iter().any(|method| method.name == "getBlockState")
                }) {
                    vm.call(
                        h,
                        block_entity,
                        &Method::new(
                            &kind,
                            "getBlockState",
                            "()Lnet/minecraft/world/level/block/state/BlockState;",
                        ),
                        &[],
                    )?
                } else {
                    Null
                }
            } else {
                state
            };
            let block = if state != Null {
                vm.obj(state)?.get("#block").unwrap_or(state)
            } else {
                Null
            };
            let block_id = lookup_id(vm, block);
            let be_id = lookup_id(vm, block_entity);
            let provider = if !be_id.is_empty() {
                lookup_provider(vm, o, &format!("be/{be_id}"))
            } else {
                None
            }
            .or_else(|| lookup_provider(vm, o, &format!("block/{block_id}")));
            if let Some(provider) = provider {
                let call_args: Vec<Value> = if lambda_arity(vm, provider) == Some(3) {
                    vec![*level, *pos, context]
                } else {
                    vec![*level, *pos, state, block_entity, context]
                };
                let result = lookup_call_provider(h, vm, provider, &call_args)?;
                if result != Null {
                    return Ok(Some(result));
                }
            }
            if !be_id.is_empty() && lookup_self(vm, o, &format!("be/{be_id}")) {
                return Ok(Some(block_entity));
            }
            if lookup_self(vm, o, &format!("block/{block_id}")) {
                return Ok(Some(block));
            }
            for fallback in lookup_fallbacks(vm, o) {
                let call_args: Vec<Value> = if lambda_arity(vm, fallback) == Some(3) {
                    vec![*level, *pos, context]
                } else {
                    vec![*level, *pos, state, block_entity, context]
                };
                let result = lookup_call_provider(h, vm, fallback, &call_args)?;
                if result != Null {
                    return Ok(Some(result));
                }
            }
            Null
        }
        (BLOCK_LOOKUP | ITEM_LOOKUP, "getId", []) => {
            if let Some(id) = vm.obj(o)?.get("#id") {
                id
            } else {
                vm.intern(ID, "fabric:fluid_storage")?
            }
        }
        (BLOCK_LOOKUP | ITEM_LOOKUP, "apiClass" | "contextClass", []) => {
            vm.intern("java/lang/Class", "java/lang/Object")?
        }
        (SINGLE, "<init>", []) => {
            let __t1 = variant(vm, "minecraft:empty")?;
            vm.set(o, "#variant", __t1)?;
            vm.set(o, "#amount", J(0))?;
            vm.set(o, "#capacity", J(0))?;
            Void
        }
        (SINGLE, "withFixedCapacity", [J(capacity), callback]) => {
            let storage = vm.alloc(SINGLE)?;
            let __t2 = variant(vm, "minecraft:empty")?;
            vm.set(storage, "#variant", __t2)?;
            vm.set(storage, "#amount", J(0))?;
            vm.set(storage, "#capacity", J(*capacity))?;
            vm.set(storage, "#onFinalCommit", *callback)?;
            storage
        }
        (SINGLE | SINGLE_VARIANT, "getBlankVariant", []) => variant(vm, "minecraft:empty")?,
        (SINGLE | SINGLE_VARIANT, "readValue" | "readNbt", [value, ..]) => {
            if let Some(variant) = value_field(vm, *value, &["variant", "fluid", "resource"]) {
                vm.set(o, "#variant", variant)?;
            }
            if let Some(amount) = value_field(vm, *value, &["amount"]) {
                let amount = match amount {
                    J(v) => v,
                    I(v) => i64::from(v),
                    _ => 0,
                };
                vm.set(o, "#amount", J(amount))?;
            }
            Void
        }
        (SINGLE | SINGLE_VARIANT, "writeValue" | "writeNbt", [value, ..]) => {
            let variant = vm.obj(o)?.get("#variant").unwrap_or(Null);
            let amount = vm.obj(o)?.get("#amount").unwrap_or(J(0));
            vm.set(*value, "#variant", variant)?;
            vm.set(*value, "#fluid", variant)?;
            vm.set(*value, "#amount", amount)?;
            Void
        }
        (SINGLE | SINGLE_VARIANT, "getResource", []) => {
            vm.obj(o)?.get("#variant").unwrap_or(variant(vm, "minecraft:empty")?)
        }
        (SINGLE | SINGLE_VARIANT, "getAmount", []) => vm.obj(o)?.get("#amount").unwrap_or(J(0)),
        (SINGLE | SINGLE_VARIANT, "getCapacity", []) => vm.obj(o)?.get("#capacity").unwrap_or(J(0)),
        (SINGLE | SINGLE_VARIANT, "isResourceBlank", []) => {
            let v = vm.obj(o)?.get("#variant").unwrap_or(Null);
            I((v == Null || vm.text(v).ok() == Some("minecraft:empty")) as i32)
        }
        (SINGLE | SINGLE_VARIANT, "insert", [v, J(amount), ..]) => {
            let cur = vm.obj(o)?.get("#amount").unwrap_or(J(0)).long()?;
            let cap = vm.obj(o)?.get("#capacity").unwrap_or(J(0)).long()?;
            let cur_var = vm.obj(o)?.get("#variant").unwrap_or(Null);
            let blank = cur_var == Null || vm.text(cur_var).ok() == Some("minecraft:empty");
            let same = blank || vm.text(cur_var).ok() == vm.text(*v).ok();
            if !same || *amount <= 0 {
                J(0)
            } else {
                let space = (cap - cur).max(0);
                let inserted = (*amount).min(space);
                if inserted > 0 {
                    vm.set(o, "#variant", *v)?;
                    vm.set(o, "#amount", J(cur + inserted))?;
                }
                J(inserted)
            }
        }
        (SINGLE | SINGLE_VARIANT, "extract", [v, J(amount), ..]) => {
            let cur = vm.obj(o)?.get("#amount").unwrap_or(J(0)).long()?;
            let cur_var = vm.obj(o)?.get("#variant").unwrap_or(Null);
            let blank = cur_var == Null || vm.text(cur_var).ok() == Some("minecraft:empty");
            if blank || vm.text(cur_var).ok() != vm.text(*v).ok() || *amount <= 0 {
                J(0)
            } else {
                let extracted = (*amount).min(cur).max(0);
                let left = cur - extracted;
                vm.set(o, "#amount", J(left))?;
                if left == 0 {
                    let empty = variant(vm, "minecraft:empty")?;
                    vm.set(o, "#variant", empty)?;
                }
                J(extracted)
            }
        }
        (EMPTY_STORAGE, "<init>", [context, item, fluid, J(amount)])
            if m.desc.contains("Lnet/minecraft/world/item/Item;") =>
        {
            vm.set(o, "#context", *context)?;
            vm.set(o, "#emptyItem", *item)?;
            vm.set(o, "#insertableFluid", *fluid)?;
            vm.set(o, "#insertableAmount", J(*amount))?;
            let empty = variant(vm, "minecraft:empty")?;
            vm.set(o, "#variant", empty)?;
            vm.set(o, "#amount", J(0))?;
            vm.set(o, "#capacity", J(*amount))?;
            Void
        }
        (EMPTY_STORAGE, "<init>", [context, mapping, fluid, J(amount)])
            if m.desc.contains("Ljava/util/function/Function;") =>
        {
            vm.set(o, "#context", *context)?;
            vm.set(o, "#emptyToFullMapping", *mapping)?;
            vm.set(o, "#insertableFluid", *fluid)?;
            vm.set(o, "#insertableAmount", J(*amount))?;
            let empty = variant(vm, "minecraft:empty")?;
            vm.set(o, "#variant", empty)?;
            vm.set(o, "#amount", J(0))?;
            vm.set(o, "#capacity", J(*amount))?;
            Void
        }
        (EMPTY_STORAGE, "getBlankVariant", []) => variant(vm, "minecraft:empty")?,
        (EMPTY_STORAGE, "getResource", []) => at(vm, o, "#variant")?,
        (EMPTY_STORAGE, "getAmount", []) => at(vm, o, "#amount")?,
        (EMPTY_STORAGE, "getCapacity", []) => at(vm, o, "#capacity")?,
        (EMPTY_STORAGE, "isResourceBlank", []) => {
            let amount = vm.obj(o)?.get("#amount").unwrap_or(J(0)).long()?;
            I((amount <= 0) as i32)
        }
        (EMPTY_STORAGE, "insert", [v, J(amount), ..]) => {
            let cur = vm.obj(o)?.get("#amount").unwrap_or(J(0)).long()?;
            let cap = vm.obj(o)?.get("#capacity").unwrap_or(J(0)).long()?;
            let insertable = vm.obj(o)?.get("#insertableFluid").unwrap_or(Null);
            let wanted = fluid_id(vm, *v)?;
            let allowed = if insertable == Null {
                String::new()
            } else {
                fluid_id(vm, insertable)?
            };
            if *amount <= 0 || wanted != allowed {
                J(0)
            } else {
                let space = (cap - cur).max(0);
                let inserted = (*amount).min(space);
                if inserted > 0 {
                    vm.set(o, "#variant", *v)?;
                    vm.set(o, "#amount", J(cur + inserted))?;
                }
                J(inserted)
            }
        }
        (EMPTY_STORAGE, "extract", _) => J(0),
        (FULL_STORAGE, "<init>", [context, item, fluid, J(amount)])
            if m.desc.contains("Lnet/minecraft/world/item/Item;") =>
        {
            vm.set(o, "#context", *context)?;
            vm.set(o, "#fullItem", *item)?;
            vm.set(o, "#containedFluid", *fluid)?;
            vm.set(o, "#containedAmount", J(*amount))?;
            let id = fluid_id(vm, *fluid)?;
            let contained = variant(vm, &id)?;
            vm.set(o, "#variant", contained)?;
            vm.set(o, "#amount", J(*amount))?;
            vm.set(o, "#capacity", J(*amount))?;
            Void
        }
        (FULL_STORAGE, "<init>", [context, mapping, fluid, J(amount)])
            if m.desc.contains("Ljava/util/function/Function;") =>
        {
            vm.set(o, "#context", *context)?;
            vm.set(o, "#fullToEmptyMapping", *mapping)?;
            vm.set(o, "#containedFluid", *fluid)?;
            vm.set(o, "#containedAmount", J(*amount))?;
            let id = fluid_id(vm, *fluid)?;
            let contained = variant(vm, &id)?;
            vm.set(o, "#variant", contained)?;
            vm.set(o, "#amount", J(*amount))?;
            vm.set(o, "#capacity", J(*amount))?;
            Void
        }
        (FULL_STORAGE, "getBlankVariant", []) => variant(vm, "minecraft:empty")?,
        (FULL_STORAGE, "isResourceBlank", []) => {
            let amount = vm.obj(o)?.get("#amount").unwrap_or(J(0)).long()?;
            I((amount <= 0) as i32)
        }
        (FULL_STORAGE, "getResource", []) => at(vm, o, "#variant")?,
        (FULL_STORAGE, "getAmount", []) => at(vm, o, "#amount")?,
        (FULL_STORAGE, "getCapacity", []) => at(vm, o, "#capacity")?,
        (FULL_STORAGE, "insert", _) => J(0),
        (FULL_STORAGE, "extract", [v, J(amount), ..]) => {
            let cur = vm.obj(o)?.get("#amount").unwrap_or(J(0)).long()?;
            let cur_var = vm.obj(o)?.get("#variant").unwrap_or(Null);
            let blank = cur_var == Null || vm.text(cur_var).ok() == Some("minecraft:empty");
            if blank || *amount <= 0 || vm.text(cur_var).ok() != vm.text(*v).ok() {
                J(0)
            } else {
                let extracted = (*amount).min(cur).max(0);
                let left = cur - extracted;
                vm.set(o, "#amount", J(left))?;
                if left == 0 {
                    let empty = variant(vm, "minecraft:empty")?;
                    vm.set(o, "#variant", empty)?;
                }
                J(extracted)
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}
