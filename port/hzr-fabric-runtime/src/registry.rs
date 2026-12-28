//! Local registration objects. Persistent codecs are descriptors only. Stream
//! codecs remain executable and are bound to the negotiated registry by name.
use super::*;
use bindings::class;
use game::at;
const RC: &str = "net/minecraft/resources/ResourceKey";
const ID: &str = "net/minecraft/resources/Identifier";
const PROP: &str = "net/minecraft/world/item/Item$Properties";
const ITEM: &str = "net/minecraft/world/item/Item";
const BLOCK_ITEM: &str = "net/minecraft/world/item/BlockItem";
const COMPONENT: &str = "net/minecraft/core/component/DataComponentType";
const BUILDER: &str = "net/minecraft/core/component/DataComponentType$Builder";
const CODEC: &str = "com/mojang/serialization/Codec";
const MAP: &str = "com/mojang/serialization/MapCodec";
const PRIM: &str = "com/mojang/serialization/codecs/PrimitiveCodec";
const RECORD: &str = "com/mojang/serialization/codecs/RecordCodecBuilder";
const RECORD_GROUP: &str = "com/mojang/serialization/codecs/RecordCodecBuilder$Group";
const DATA_RESULT: &str = "com/mojang/serialization/DataResult";
const BPROPS: &str = "net/minecraft/world/level/block/state/BlockBehaviour$Properties";
const BLOCK: &str = "net/minecraft/world/level/block/Block";
const STATE: &str = "net/minecraft/world/level/block/state/BlockState";
const DEF: &str = "net/minecraft/world/level/block/state/StateDefinition";
const DIR: &str = "net/minecraft/core/Direction";
const BLOCK_ENTITY_BUILDER: &str =
    "net/fabricmc/fabric/api/object/builder/v1/block/entity/FabricBlockEntityTypeBuilder";
const BLOCK_ENTITY_TYPE: &str = "net/minecraft/world/level/block/entity/BlockEntityType";
const STREAM: &str = "net/minecraft/network/codec/StreamCodec";

pub fn field(vm: &mut Vm, m: &Method) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let v = match (c, m.name.as_str()) {
        ("net/minecraft/class_2741", _) if m.desc.starts_with("Lnet/minecraft/class_") => {
            vm.intern(class(&m.desc)?, &m.name)?
        }
        (CODEC, _) if m.desc.ends_with("/PrimitiveCodec;") => vm.intern(PRIM, &m.name)?,
        (_, "CODEC" | "OPTIONAL_CODEC")
            if c.starts_with("net/minecraft/") && m.desc == "Lcom/mojang/serialization/Codec;" =>
        {
            vm.intern(CODEC, &format!("{c}.{}", m.name))?
        }
        ("net/minecraft/world/item/component/ItemContainerContents", "STREAM_CODEC") => {
            vm.intern(STREAM, "ITEM_CONTAINER_CONTENTS")?
        }
        ("net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant", "PACKET_CODEC") => {
            vm.intern(STREAM, "FLUID_VARIANT")?
        }
        (
            DIR
            | "net/minecraft/core/Direction$Axis"
            | "net/minecraft/world/entity/ai/attributes/AttributeModifier$Operation"
            | "net/minecraft/world/entity/MobCategory"
            | "net/minecraft/ChatFormatting"
            | "net/minecraft/world/level/block/state/properties/BedPart"
            | "net/minecraft/world/phys/shapes/BooleanOp"
            | "net/minecraft/world/level/block/state/properties/BlockStateProperties"
            | "net/minecraft/world/level/material/MapColor"
            | "net/minecraft/world/level/block/SoundType"
            | "net/minecraft/world/level/material/PushReaction"
            | "net/minecraft/world/item/Rarity"
            | "net/minecraft/world/item/DyeColor",
            _,
        ) => vm.intern(class(&m.desc)?, &m.name)?,
        _ => return Ok(None),
    };
    Ok(Some(v))
}
fn key_id(vm: &Vm, v: Value) -> Result<String> {
    if vm.kind(v)? == RC {
        if let Some(id) = vm.obj(v)?.get("#id") {
            return Ok(vm.text(id)?.to_owned());
        }
    }
    Ok(vm.text(v)?.to_owned())
}
fn value_class(registry: &str) -> &'static str {
    match registry {
        "ITEM" => "net/minecraft/world/item/Item",
        "BLOCK" => "net/minecraft/world/level/block/Block",
        "FLUID" => "net/minecraft/world/level/material/Fluid",
        "ENTITY_TYPE" => "net/minecraft/world/entity/EntityType",
        "PARTICLE_TYPE" => "net/minecraft/core/particles/ParticleType",
        "SOUND_EVENT" => "net/minecraft/sounds/SoundEvent",
        "MAP_DECORATION_TYPE" => "net/minecraft/world/level/saveddata/maps/MapDecorationType",
        "LOOT_FUNCTION_TYPE" => "net/minecraft/world/level/storage/loot/functions/LootItemFunctionType",
        "RECIPE_SERIALIZER" => "net/minecraft/world/item/crafting/RecipeSerializer",
        "CUSTOM_STAT" => "net/minecraft/stats/StatType",
        "MOB_EFFECT" => "net/minecraft/world/effect/MobEffect",
        "POTION" => "net/minecraft/world/item/alchemy/Potion",
        "ATTRIBUTE" => "net/minecraft/world/entity/ai/attributes/Attribute",
        "BLOCK_ENTITY_TYPE" => "net/minecraft/world/level/block/entity/BlockEntityType",
        "CREATIVE_MODE_TAB" => "net/minecraft/world/item/CreativeModeTab",
        "MENU" => "net/minecraft/world/inventory/MenuType",
        "DATA_COMPONENT_TYPE" => "net/minecraft/core/component/DataComponentType",
        "GAME_RULE" => "net/minecraft/world/level/gamerules/GameRule",
        "CUSTOM_INGREDIENT_SERIALIZER" => "net/fabricmc/fabric/api/recipe/v1/ingredient/CustomIngredientSerializer",
        _ => "java/lang/Object",
    }
}
pub(super) fn lookup(h: &Host, vm: &mut Vm, registry: &str, id: &str) -> Result<Option<Value>> {
    let local = match registry {
        "ITEM" => h.game.items.get(id),
        "BLOCK" => h.game.blocks.get(id),
        "DATA_COMPONENT_TYPE" => h.game.components.get(id),
        _ => h.game.registered.get(&format!("{registry}/{id}")),
    }
    .copied();
    if let Some(v) = local {
        return Ok(Some(v));
    }
    if h.game.registry.get(registry).is_some_and(|s| s.contains(id)) {
        return Ok(Some(vm.intern(value_class(registry), id)?));
    }
    Ok(None)
}
pub(super) fn register(h: &mut Host, vm: &mut Vm, registry: &str, id: &str, value: Value) -> Result<Value> {
    if !h.owns_id(id) {
        return Err("foreign registration".into());
    }
    let ident = vm.intern(ID, id)?;
    vm.set(value, "#id", ident)?;
    match registry {
        "ITEM" => {
            if h.game.items.len() >= 4096 {
                return Err("registry limit".into());
            }
            h.game.items.insert(id.to_owned(), value);
        }
        "BLOCK" => {
            if h.game.blocks.len() >= 4096 {
                return Err("registry limit".into());
            }
            h.game.blocks.insert(id.to_owned(), value);
        }
        "DATA_COMPONENT_TYPE" => {
            if h.game.components.len() >= 4096 {
                return Err("registry limit".into());
            }
            h.game.components.insert(id.to_owned(), value);
        }
        "MENU" if vm.kind(value)? == "net/fabricmc/fabric/api/menu/v1/ExtendedMenuType" => {
            bindings::put(&mut h.menus, id, value)?;
        }
        _ => {
            if h.game.registered.len() >= 4096 {
                return Err("registry limit".into());
            }
            bindings::put(&mut h.game.registered, &format!("{registry}/{id}"), value)?;
        }
    }
    Ok(value)
}
pub fn binding(h: &mut Host, vm: &mut Vm, m: &Method, o: Value, a: &[Value]) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let n = m.name.as_str();
    if c == "net/minecraft/core/Registry" || c == "net/minecraft/core/DefaultedRegistry" {
        let registry = if matches!(n, "register" | "registerForHolder") {
            vm.text(a[0])?.to_owned()
        } else {
            vm.text(o)?.to_owned()
        };
        match (n, a) {
            ("register", [_, key, value]) => {
                let id = key_id(vm, *key)?;
                return Ok(Some(register(h, vm, &registry, &id, *value)?));
            }
            ("registerForHolder", [_, key, value]) => {
                let id = key_id(vm, *key)?;
                let value = register(h, vm, &registry, &id, *value)?;
                let holder = vm.alloc("net/minecraft/core/Holder$Reference")?;
                vm.set(holder, "#value", value)?;
                return Ok(Some(holder));
            }
            ("get" | "getValue" | "containsKey" | "getOptional" | "getValueOrThrow" | "getResourceKey", [arg])
                if !matches!(arg, I(_)) =>
            {
                let id = key_id(vm, *arg)?;
                let found = lookup(h, vm, &registry, &id)?;
                match n {
                    "containsKey" => return Ok(Some(I(found.is_some() as i32))),
                    "getValue" => return Ok(Some(found.unwrap_or(Null))),
                    "getValueOrThrow" => return Ok(Some(found.ok_or("missing registry entry")?)),
                    "getResourceKey" => {
                        let opt = vm.alloc("java/util/Optional")?;
                        if found.is_some() {
                            let key = vm.intern(RC, &id)?;
                            let ident = vm.intern(ID, &id)?;
                            vm.set(key, "#id", ident)?;
                            vm.set(opt, "#some", key)?;
                        }
                        return Ok(Some(opt));
                    }
                    _ => {
                        let opt = vm.alloc("java/util/Optional")?;
                        if let Some(value) = found {
                            if n == "get" {
                                let holder = vm.alloc("net/minecraft/core/Holder$Reference")?;
                                vm.set(holder, "#value", value)?;
                                vm.set(opt, "#some", holder)?;
                            } else {
                                vm.set(opt, "#some", value)?;
                            }
                        }
                        return Ok(Some(opt));
                    }
                }
            }
            ("get", [I(_)]) => return Ok(Some(vm.alloc("java/util/Optional")?)),
            ("getAny", []) => return Ok(Some(vm.alloc("java/util/Optional")?)),
            ("key", []) => {
                let key = vm.intern(RC, &format!("minecraft:{}", registry.to_ascii_lowercase()))?;
                let ident = vm.intern(ID, &format!("minecraft:{}", registry.to_ascii_lowercase()))?;
                vm.set(key, "#id", ident)?;
                vm.set(key, "#registry", Null)?;
                vm.set(key, "#registryName", ident)?;
                return Ok(Some(key));
            }
            ("getKey", [value]) => {
                if let Some(id) = vm.obj(*value)?.get("#id") {
                    return Ok(Some(id));
                }
                let s = vm.text(*value)?.to_owned();
                if s.contains(':') {
                    return Ok(Some(vm.intern(ID, &s)?));
                }
                return Ok(Some(Null));
            }
            ("getDefaultKey", []) => return Ok(Some(vm.intern(ID, "minecraft:air")?)),
            ("addAlias", [_, _]) => return Ok(Some(Void)),
            ("byId", [_]) => return Ok(Some(Null)),
            ("wrapAsHolder", [value]) => {
                let holder = vm.alloc("net/minecraft/core/Holder$Reference")?;
                vm.set(holder, "#value", *value)?;
                return Ok(Some(holder));
            }
            ("getId", [_]) => return Ok(Some(I(0))),
            ("keySet", []) => {
                let mut ids = Vec::new();
                for (k, _) in h.game.registered.iter() {
                    if let Some(id) = k.strip_prefix(&format!("{registry}/")) {
                        ids.push(vm.intern(ID, id)?);
                    }
                }
                return Ok(Some(vm.sequence("java/util/Set", &ids)?));
            }
            ("registryKeySet", []) => {
                let mut keys = Vec::new();
                for (k, _) in h.game.registered.iter() {
                    if let Some(id) = k.strip_prefix(&format!("{registry}/")) {
                        let key = vm.intern(RC, id)?;
                        let ident = vm.intern(ID, id)?;
                        vm.set(key, "#id", ident)?;
                        keys.push(key);
                    }
                }
                return Ok(Some(vm.sequence("java/util/Set", &keys)?));
            }
            ("entrySet", []) => {
                let mut entries = Vec::new();
                for (k, v) in h.game.registered.iter() {
                    if let Some(id) = k.strip_prefix(&format!("{registry}/")) {
                        let key = vm.intern(RC, id)?;
                        let ident = vm.intern(ID, id)?;
                        vm.set(key, "#id", ident)?;
                        entries.push(vm.sequence("java/util/Map$Entry", &[key, *v])?);
                    }
                }
                return Ok(Some(vm.sequence("java/util/Set", &entries)?));
            }
            ("stream", []) => {
                let mut values = Vec::new();
                for (k, v) in h.game.registered.iter() {
                    if k.starts_with(&format!("{registry}/")) {
                        values.push(*v);
                    }
                }
                return Ok(Some(vm.sequence("java/util/stream/Stream", &values)?));
            }
            ("freeze", []) => return Ok(Some(o)),
            ("createIntrusiveHolder", [value]) => {
                let holder = vm.alloc("net/minecraft/core/Holder$Reference")?;
                vm.set(holder, "#value", *value)?;
                return Ok(Some(holder));
            }
            ("getTagOrEmpty", [_]) => return Ok(Some(vm.alloc("java/lang/Iterable")?)),
            ("getTags", []) => return Ok(Some(vm.alloc("java/util/stream/Stream")?)),
            ("asHolderIdMap", []) => return Ok(Some(o)),
            ("componentLookup", []) => return Ok(Some(Null)),
            ("prepareTagReload", [_]) => return Ok(Some(Null)),
            ("registrationInfo", [_]) => return Ok(Some(vm.alloc("java/util/Optional")?)),
            _ => return Ok(None),
        }
    }
    if c == RC {
        let v = match (n, a) {
            ("create", [r, id]) => {
                let __t1 = vm.text(*id)?;
                let key = vm.named(RC, &__t1.to_owned())?;
                vm.set(key, "#id", *id)?;
                vm.set(key, "#registry", *r)?;
                let registry_name = vm.obj(*r)?.get("#id").unwrap_or(*r);
                vm.set(key, "#registryName", registry_name)?;
                key
            }
            ("createRegistryKey", [ident]) => {
                let __t2 = vm.text(*ident)?;
                let key = vm.named(RC, &__t2.to_owned())?;
                vm.set(key, "#id", *ident)?;
                vm.set(key, "#registry", Null)?;
                vm.set(key, "#registryName", *ident)?;
                key
            }
            ("identifier" | "location", []) => vm.obj(o)?.get("#id").ok_or("missing key")?,
            ("registry", []) => {
                if let Some(name) = vm.obj(o)?.get("#registryName") {
                    name
                } else {
                    vm.obj(o)?.get("#registry").ok_or("missing key")?
                }
            }
            ("registryKey", []) => vm.obj(o)?.get("#registry").unwrap_or(Null),
            ("isFor", [r]) => I((vm.obj(o)?.get("#registry") == Some(*r)) as i32),
            ("cast", [r]) => {
                let opt = vm.alloc("java/util/Optional")?;
                if vm.obj(o)?.get("#registry") == Some(*r) {
                    vm.set(opt, "#some", o)?;
                }
                opt
            }
            ("dependent", [r, suffix]) => {
                let ident = vm.obj(o)?.get("#id").ok_or("missing key")?;
                let s = vm.text(ident)?.to_owned();
                let (ns, p) = s.split_once(':').unwrap_or(("minecraft", &s));
                let suffix = vm.text(*suffix)?.to_owned();
                let full = format!("{ns}:{p}/{suffix}");
                let key = vm.named(RC, &full)?;
                let new_id = vm.intern(ID, &full)?;
                vm.set(key, "#id", new_id)?;
                vm.set(key, "#registry", *r)?;
                let __t3 = vm.obj(*r)?;
                vm.set(key, "#registryName", __t3.get("#id").unwrap_or(*r))?;
                key
            }
            ("toString", []) => {
                let id = vm.obj(o)?.get("#id").ok_or("missing key")?;
                let s = vm.text(id)?.to_owned();
                vm.string(&format!("ResourceKey[{s}]"))?
            }
            _ => return Ok(None),
        };
        return Ok(Some(v));
    }
    let v = match (c, m.name.as_str(), a) {
        (
            "net/minecraft/world/entity/ai/targeting/TargetingConditions",
            "forCombat" | "forNonCombat",
            [],
        ) => vm.named(c, &m.name)?,
        ("net/minecraft/world/entity/ai/targeting/TargetingConditions", "range", [dist]) => {
            vm.set(o, "range", *dist)?;
            o
        }
        (
            "net/minecraft/world/entity/ai/attributes/AttributeModifier",
            "<init>",
            [id, amount, op],
        ) => {
            vm.set(o, "id", *id)?;
            vm.set(o, "amount", *amount)?;
            vm.set(o, "operation", *op)?;
            Void
        }
        (RC, "create", [r, id]) => {
            let __t4 = vm.text(*id)?;
            let key = vm.named(RC, &__t4.to_owned())?;
            vm.set(key, "#id", *id)?;
            vm.set(key, "#registry", *r)?;
            key
        }
        (RC, "identifier" | "location", []) => vm.obj(o)?.get("#id").ok_or("missing key")?,
        (COMPONENT, "builder", []) => vm.alloc(BUILDER)?,
        (BUILDER, "networkSynchronized", [codec]) => {
            vm.set(o, "#codec", *codec)?;
            o
        }
        (BUILDER, "persistent", [codec]) => {
            vm.set(o, "#persistent", *codec)?;
            o
        }
        (BUILDER, "cacheEncoding", []) => o,
        (BUILDER, "build", []) => {
            let val = vm.alloc(COMPONENT)?;
            for key in ["#codec", "#persistent"] {
                if let Some(x) = vm.obj(o)?.get(key) {
                    vm.set(val, key, x)?;
                }
            }
            val
        }
        // An intermediary block codec retains the constructor, without
        // invoking it during class initialization or interpreting network data.
        (owner, "method_54094" | "simpleCodec", [factory])
            if owner.starts_with("net/minecraft/")
                && m.desc
                    == "(Ljava/util/function/Function;)Lcom/mojang/serialization/MapCodec;" =>
        {
            vm.sequence(MAP, &[*factory])?
        }
        ("net/minecraft/class_2248", "method_9541", [_, _, _, _, _, _])
            if m.desc == "(DDDDDD)Lnet/minecraft/class_265;" =>
        {
            vm.sequence("net/minecraft/class_265", a)?
        }
        (RECORD, "create" | "mapCodec", [_]) => {
            let obj = vm.sequence(class(m.signature()?.ret)?, a)?;
            vm.obj_mut(obj)?.text = m.name.clone();
            obj
        }
        (CODEC | MAP | PRIM, "forGetter", [_]) => o,
        (owner, "group", _) if owner.contains("RecordCodecBuilder") => {
            let mut fields = Vec::new();
            for arg in a {
                if vm.kind(*arg).ok().is_some_and(|kind| kind.starts_with('[')) {
                    fields.extend(vm.obj(*arg)?.elements.clone());
                } else {
                    fields.push(*arg);
                }
            }
            vm.sequence(RECORD_GROUP, &fields)?
        }
        (_, "apply", [_, constructor]) if vm.kind(o).ok() == Some(RECORD_GROUP) => {
            let mut parts = vm.obj(o)?.elements.clone();
            parts.push(*constructor);
            let obj = vm.sequence(MAP, &parts)?;
            vm.obj_mut(obj)?.text = "record".into();
            obj
        }
        (
            CODEC | MAP | PRIM,
            "fieldOf" | "listOf" | "list" | "mapPair" | "mapEither" | "unit" | "codec"
            | "xmap" | "optionalFieldOf" | "intRange" | "floatRange" | "doubleRange"
            | "comapFlatMap" | "flatXmap" | "flatComapMap" | "map" | "flatMap" | "pair"
            | "either",
            _,
        ) => {
            let obj = vm.sequence(class(m.signature()?.ret)?, a)?;
            vm.obj_mut(obj)?.text = m.name.clone();
            if o != Null {
                vm.set(obj, "#parent", o)?;
            }
            obj
        }
        (DATA_RESULT, "success", [value]) => {
            let v = vm.alloc(DATA_RESULT)?;
            vm.set(v, "#value", *value)?;
            v
        }
        (DATA_RESULT, "error", [message]) => {
            let v = vm.alloc(DATA_RESULT)?;
            vm.set(v, "#error", *message)?;
            v
        }
        (DATA_RESULT, "result", []) => {
            let v = vm.alloc("java/util/Optional")?;
            if let Some(value) = vm.obj(o)?.get("#value") {
                vm.set(v, "#some", value)?;
            }
            v
        }
        (DATA_RESULT, "getOrThrow", []) => {
            if let Some(value) = vm.obj(o)?.get("#value") {
                value
            } else {
                return Err("data result error".into());
            }
        }
        (
            "net/minecraft/network/codec/ByteBufCodecs",
            "fromCodec" | "fromCodecWithRegistries",
            [codec],
        ) => {
            let kind = match vm.text(*codec)? {
                "net/minecraft/nbt/CompoundTag.CODEC" => "COMPOUND_TAG",
                _ => "NBT",
            };
            vm.intern(STREAM, kind)?
        }
        ("net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant", "blank", []) => {
            vm.intern(c, "minecraft:empty")?
        }
        (
            "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant"
            | "net/fabricmc/fabric/api/transfer/v1/storage/TransferVariant",
            "isBlank",
            [],
        ) => I((vm.text(o)? == "minecraft:empty") as i32),
        ("net/fabricmc/fabric/api/creativetab/v1/FabricCreativeModeTab", "builder", []) => {
            vm.alloc("net/minecraft/world/item/CreativeModeTab$Builder")?
        }
        (
            "net/minecraft/world/item/CreativeModeTab$Builder",
            method @ ("icon" | "title" | "displayItems"),
            [v],
        ) => {
            vm.set(o, method, *v)?;
            o
        }
        ("net/minecraft/world/item/CreativeModeTab$Builder", "build", []) => {
            vm.sequence("net/minecraft/world/item/CreativeModeTab", &[o])?
        }
        (
            "net/fabricmc/fabric/api/creativetab/v1/CreativeModeTabEvents",
            "modifyOutputEvent",
            [id],
        ) => vm.intern(
            "net/fabricmc/fabric/api/event/Event",
            &format!("{c}.{}", vm.text(*id)?),
        )?,
        (PROP, "<init>", []) => Void,
        (PROP, "component", [ty, val]) => {
            vm.set(o, &format!("#component/{}", ty.id()?), *val)?;
            o
        }
        (PROP | BPROPS, "setId", [id]) => {
            vm.set(o, "#id", *id)?;
            o
        }
        (PROP, "stacksTo", [I(count)]) if *count > 0 && *count <= 99 => {
            vm.set(o, "#max", I(*count))?;
            o
        }
        (PROP, "durability", [I(value)]) => {
            vm.set(o, "#maxDamage", I(*value))?;
            o
        }
        (PROP, "rarity", [value]) => {
            vm.set(o, "#rarity", *value)?;
            o
        }
        (PROP, "craftRemainder", [value]) => {
            vm.set(o, "#craftingRemainder", *value)?;
            o
        }
        (PROP, "useDuration", [I(value)]) => {
            vm.set(o, "#useDuration", I(*value))?;
            o
        }
        (PROP, "useAnimation", [value]) => {
            vm.set(o, "#useAnimation", *value)?;
            o
        }
        (PROP, "enchantable", [I(value)]) => {
            vm.set(o, "#enchantmentValue", I(*value))?;
            o
        }
        (PROP, "food", [value]) => {
            vm.set(o, "#food", *value)?;
            o
        }
        (PROP, "repairable", [value]) => {
            vm.set(o, "#repairable", *value)?;
            o
        }
        (PROP, "fireResistant", []) => {
            vm.set(o, "#fireResistant", I(1))?;
            o
        }
        (PROP, "setNoRepair", []) => {
            vm.set(o, "#noRepair", I(1))?;
            o
        }
        (
            PROP,
            "useBlockDescriptionPrefix"
            | "useItemDescriptionPrefix"
            | "requiredFeatures",
            _,
        ) => o,
        (BLOCK_ITEM, "<init>", [block, props]) => {
            vm.set(o, "#block", *block)?;
            vm.set(o, "#props", *props)?;
            Void
        }
        (ITEM, "<init>", [props]) => {
            vm.set(o, "#props", *props)?;
            Void
        }
        (BLOCK_ITEM, "getBlock", []) => vm.obj(o)?.get("#block").unwrap_or(Null),
        (BLOCK_ENTITY_BUILDER, "create", [factory, blocks]) => {
            if vm.obj(*blocks)?.elements.len() > 1024 {
                return Err("too many block variants".into());
            }
            let builder = vm.alloc(BLOCK_ENTITY_BUILDER)?;
            vm.set(builder, "#factory", *factory)?;
            vm.set(builder, "#blocks", *blocks)?;
            builder
        }
        (BLOCK_ENTITY_BUILDER, "build", [] | [_]) => {
            let ty = vm.alloc(BLOCK_ENTITY_TYPE)?;
            for key in ["#factory", "#blocks"] {
                let __t1 = at(vm, o, key)?;
                vm.set(ty, key, __t1)?;
            }
            ty
        }
        (BPROPS, "of" | "ofFullCopy", _) => vm.alloc(BPROPS)?,
        (
            BPROPS,
            "mapColor"
            | "sound"
            | "strength"
            | "forceSolidOn"
            | "pushReaction"
            | "noOcclusion"
            | "noCollision"
            | "instabreak"
            | "requiresCorrectToolForDrops"
            | "lightLevel"
            | "ignitedByLava"
            | "isRedstoneConductor"
            | "bounceRestitution"
            | "fallDistanceReduction",
            _,
        ) => o,
        (BLOCK, "<init>", [props])
        | ("net/minecraft/world/level/block/BedBlock", "<init>", [_, props]) => {
            vm.set(o, "#props", *props)?;
            let def = vm.alloc(DEF)?;
            vm.set(o, "stateDefinition", def)?;
            Void
        }
        ("net/minecraft/world/entity/EntityType$Builder", "of", [_, _]) => vm.sequence(c, a)?,
        (
            "net/minecraft/world/entity/EntityType$Builder",
            "sized" | "clientTrackingRange" | "updateInterval",
            _,
        ) => o,
        ("net/minecraft/world/entity/EntityType$Builder", _, _)
            if m.desc.ends_with(")Lnet/minecraft/world/entity/EntityType$Builder;") =>
        {
            o
        }
        ("net/minecraft/world/entity/EntityType$Builder", "build", [key]) => {
            vm.sequence("net/minecraft/world/entity/EntityType", &[o, *key])?
        }
        (BLOCK | "net/minecraft/world/level/block/BedBlock", "registerDefaultState", [state]) => {
            vm.set(o, "#state", *state)?;
            Void
        }
        (DEF, "any", []) => vm.alloc(STATE)?,
        (STATE, "setValue", [key, val]) => {
            vm.set(o, &format!("#p{}", key.id()?), *val)?;
            o
        }
        ("net/minecraft/world/item/DyeColor", "getId" | "ordinal", []) => {
            let colors = [
                "WHITE",
                "ORANGE",
                "MAGENTA",
                "LIGHT_BLUE",
                "YELLOW",
                "LIME",
                "PINK",
                "GRAY",
                "LIGHT_GRAY",
                "CYAN",
                "PURPLE",
                "BLUE",
                "BROWN",
                "GREEN",
                "RED",
                "BLACK",
            ];
            let name = vm.text(o)?;
            I(colors.iter().position(|s| *s == name).ok_or("dye color")? as i32)
        }
        (DIR, "values", []) => {
            let mut entries = Vec::new();
            for s in ["DOWN", "UP", "NORTH", "SOUTH", "WEST", "EAST"] {
                entries.push(vm.intern(DIR, s)?);
            }
            vm.sequence("[Lnet/minecraft/core/Direction;", &entries)?
        }
        (BLOCK, "box", [D(_), D(_), D(_), D(_), D(_), D(_)])
        | ("net/minecraft/world/phys/shapes/Shapes", "or" | "join", _) => {
            vm.sequence("net/minecraft/world/phys/shapes/VoxelShape", a)?
        }
        (PROP, _, _) if m.desc.ends_with(")Lnet/minecraft/world/item/Item$Properties;") => o,
        (BPROPS, _, _) if m.desc.ends_with(")Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;") => o,
        (owner, "<init>", args)
            if owner.starts_with("net/minecraft/world/item/")
                && m.desc.ends_with("Lnet/minecraft/world/item/Item$Properties;)V") =>
        {
            if let Some(props) = args.last() {
                vm.set(o, "#props", *props)?;
            }
            if m.desc.starts_with("(Lnet/minecraft/world/level/block/Block;") && !args.is_empty() {
                vm.set(o, "#block", args[0])?;
            }
            if m.desc.starts_with("(Lnet/minecraft/world/entity/EntityType;") && !args.is_empty() {
                vm.set(o, "#entityType", args[0])?;
            }
            if m.desc.starts_with("(Lnet/minecraft/world/level/material/Fluid;") && !args.is_empty() {
                vm.set(o, "#fluid", args[0])?;
            }
            Void
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intermediary_static_block_declarations_are_descriptors() -> Result<()> {
        let mut vm = Vm::new(Default::default(), Limits::default());
        let mut host = Host::default();
        let ns = vm.string("example")?;
        let path = vm.string("tile")?;
        let identifier = Method::new(
            "net/minecraft/class_2960",
            "method_60655",
            "(Ljava/lang/String;Ljava/lang/String;)Lnet/minecraft/class_2960;",
        );
        let id = host.call(&mut vm, &identifier, None, &[ns, path])?.unwrap();
        assert_eq!(vm.text(id)?, "example:tile");
        let factory = vm.alloc("java/util/function/Function")?;
        let codec = Method::new(
            "net/minecraft/class_2248",
            "method_54094",
            "(Ljava/util/function/Function;)Lcom/mojang/serialization/MapCodec;",
        );
        let desc = host.call(&mut vm, &codec, None, &[factory])?.unwrap();
        assert_eq!(vm.kind(desc)?, MAP);
        let prop = Method::new(
            "net/minecraft/class_2741",
            "field_12508",
            "Lnet/minecraft/class_2746;",
        );
        let value = host.get_static(&mut vm, &prop)?.unwrap();
        assert_eq!(vm.kind(value)?, "net/minecraft/class_2746");
        let shape = Method::new(
            "net/minecraft/class_2248",
            "method_9541",
            "(DDDDDD)Lnet/minecraft/class_265;",
        );
        let coords = [0., 0., 0., 16., 4., 16.].map(D);
        let bounds = host.call(&mut vm, &shape, None, &coords)?.unwrap();
        assert_eq!(vm.kind(bounds)?, "net/minecraft/class_265");
        Ok(())
    }
}
