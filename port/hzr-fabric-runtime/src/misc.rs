//! Small vanilla and Fabric API descriptors used while mods register content:
//! game rules, map decorations, model layers, sound events, attributes and
//! item/block helper types. None of these grant access to a live world.
use super::*;
use game::at;

const ID: &str = "net/minecraft/resources/Identifier";
const RC: &str = "net/minecraft/resources/ResourceKey";
const TAG_KEY: &str = "net/minecraft/tags/TagKey";
const DEFAULTED: &str = "net/minecraft/core/DefaultedRegistry";
const HOLDER: &str = "net/minecraft/core/Holder";
const HOLDER_REF: &str = "net/minecraft/core/Holder$Reference";
const CODEC: &str = "com/mojang/serialization/Codec";
const MAP_CODEC: &str = "com/mojang/serialization/MapCodec";
const PRIMITIVE_CODEC: &str = "com/mojang/serialization/codecs/PrimitiveCodec";
const DATA_RESULT: &str = "com/mojang/serialization/DataResult";
const STREAM_CODEC: &str = "net/minecraft/network/codec/StreamCodec";
const OPTIONAL: &str = "java/util/Optional";
const LIST: &str = "java/util/List";
const SET: &str = "java/util/Set";
const ITEM: &str = "net/minecraft/world/item/Item";
const STACK: &str = "net/minecraft/world/item/ItemStack";
const PATCH: &str = "net/minecraft/core/component/DataComponentPatch";
const ITEM_PROPS: &str = "net/minecraft/world/item/Item$Properties";
const BLOCK_PROPS: &str = "net/minecraft/world/level/block/state/BlockBehaviour$Properties";
const BLOCK_ENTITY_TYPE: &str = "net/minecraft/world/level/block/entity/BlockEntityType";
const ATTRIBUTE_SUPPLIER: &str = "net/minecraft/world/entity/ai/attributes/AttributeSupplier";
const ATTRIBUTE_BUILDER: &str = "net/minecraft/world/entity/ai/attributes/AttributeSupplier$Builder";
const SPAWN_PLACEMENTS: &str = "net/minecraft/world/entity/SpawnPlacements";
const SPAWN_PLACEMENT_TYPE: &str = "net/minecraft/world/entity/SpawnPlacementType";
const HEIGHTMAP_TYPES: &str = "net/minecraft/world/level/levelgen/Heightmap$Types";
const PARTICLE_TYPE: &str = "net/minecraft/core/particles/ParticleType";
const SIMPLE_PARTICLE: &str = "net/minecraft/core/particles/SimpleParticleType";
const PARTICLE_REGISTRY: &str = "net/fabricmc/fabric/api/client/particle/v1/ParticleProviderRegistry";
const FABRIC_PARTICLES: &str = "net/fabricmc/fabric/api/particle/v1/FabricParticleTypes";
const MODEL_LAYER: &str = "net/minecraft/client/model/geom/ModelLayerLocation";
const MODEL_LAYER_REGISTRY: &str = "net/fabricmc/fabric/api/client/rendering/v1/ModelLayerRegistry";
const ENTITY_RENDERERS: &str = "net/minecraft/client/renderer/entity/EntityRenderers";
const ENTITY_RENDERER_REGISTRY: &str = "net/fabricmc/fabric/api/client/rendering/v1/EntityRendererRegistry";
const BLOCK_ENTITY_RENDERER_REGISTRY: &str = "net/fabricmc/fabric/api/client/rendering/v1/BlockEntityRendererRegistry";
const FLAMMABLE: &str = "net/fabricmc/fabric/api/registry/FlammableBlockRegistry";
const FLAMMABLE_ENTRY: &str = "net/fabricmc/fabric/api/registry/FlammableBlockRegistry$Entry";
const RESOURCE: &str = "net/minecraft/server/packs/resources/Resource";
const RESOURCE_METADATA: &str = "net/minecraft/server/packs/resources/ResourceMetadata";
const RESOURCE_METADATA_BUILDER: &str = "net/minecraft/server/packs/resources/ResourceMetadata$Builder";
const RESOURCE_MANAGER: &str = "net/minecraft/server/packs/resources/ResourceManager";
const RESOURCE_MANAGER_EMPTY: &str = "net/minecraft/server/packs/resources/ResourceManager$Empty";
const RESOURCE_PROVIDER: &str = "net/minecraft/server/packs/resources/ResourceProvider";
const RESOURCE_FACTORY: &str = "net/minecraft/server/packs/resources/ResourceFactory";
const RESOURCE_PACK: &str = "net/minecraft/server/packs/PackResources";
const METADATA_SECTION_TYPE: &str = "net/minecraft/server/packs/metadata/MetadataSectionType";
const PACK_METADATA_SECTION: &str = "net/minecraft/server/packs/metadata/pack/PackMetadataSection";
const TRANSFORMER: &str = "net/fabricmc/fabric/api/item/v1/BlockTransformerHelper";
const FABRIC_BE_TYPE: &str = "net/fabricmc/fabric/api/object/builder/v1/block/entity/FabricBlockEntityType";
const FABRIC_ATTRIBUTES: &str = "net/fabricmc/fabric/api/object/builder/v1/entity/FabricDefaultAttributeRegistry";
const EQUIPPABLE: &str = "net/minecraft/world/item/equipment/Equippable";
const EQUIPPABLE_BUILDER: &str = "net/minecraft/world/item/equipment/Equippable$Builder";
const ARMOR_MATERIAL: &str = "net/minecraft/world/item/equipment/ArmorMaterial";
const ARMOR_TYPE: &str = "net/minecraft/world/item/equipment/ArmorType";
const EQUIPMENT_SLOT: &str = "net/minecraft/world/entity/EquipmentSlot";
const EQUIPMENT_SLOT_GROUP: &str = "net/minecraft/world/entity/EquipmentSlotGroup";
const TOOL_MATERIAL: &str = "net/minecraft/world/item/ToolMaterial";
const POTION_CONTENTS: &str = "net/minecraft/world/item/alchemy/PotionContents";
const BLOCK_ITEM_STATE: &str = "net/minecraft/world/item/component/BlockItemStateProperties";
const ITEM_ATTRIBUTE_MODIFIERS: &str = "net/minecraft/world/item/component/ItemAttributeModifiers";
const ITEM_ATTRIBUTE_BUILDER: &str = "net/minecraft/world/item/component/ItemAttributeModifiers$Builder";
const ITEM_LORE: &str = "net/minecraft/world/item/component/ItemLore";
const TOOLTIP_DISPLAY: &str = "net/minecraft/world/item/component/TooltipDisplay";
const CONSUMABLE: &str = "net/minecraft/world/item/component/Consumable";
const CONSUMABLE_BUILDER: &str = "net/minecraft/world/item/component/Consumable$Builder";
const FOOD: &str = "net/minecraft/world/food/FoodProperties";
const SOUND_EVENT: &str = "net/minecraft/sounds/SoundEvent";
const SOUND_TYPE: &str = "net/minecraft/world/level/block/SoundType";
const STATS: &str = "net/minecraft/stats/Stats";
const STAT_TYPE: &str = "net/minecraft/stats/StatType";
const STAT_FORMATTER: &str = "net/minecraft/stats/StatFormatter";
const BLOCK_POS: &str = "net/minecraft/core/BlockPos";
const VEC3I: &str = "net/minecraft/core/Vec3i";
const VEC3: &str = "net/minecraft/world/phys/Vec3";
const MTH: &str = "net/minecraft/util/Mth";
const MAP_DECORATION: &str = "net/minecraft/world/level/saveddata/maps/MapDecorationType";
const GAME_RULE: &str = "net/minecraft/world/level/gamerules/GameRule";
const GAME_RULE_CATEGORY: &str = "net/minecraft/world/level/gamerules/GameRuleCategory";
const GRB: &str = "net/fabricmc/fabric/api/gamerule/v1/GameRuleBuilder";
const GRB_BOOL: &str = "net/fabricmc/fabric/api/gamerule/v1/GameRuleBuilder$BooleanRuleBuilder";
const GRB_INT: &str = "net/fabricmc/fabric/api/gamerule/v1/GameRuleBuilder$IntegerRuleBuilder";
const GRB_DOUBLE: &str = "net/fabricmc/fabric/api/gamerule/v1/GameRuleBuilder$DoubleRuleBuilder";
const GRB_ENUM: &str = "net/fabricmc/fabric/api/gamerule/v1/GameRuleBuilder$EnumRuleBuilder";
const GRB_NUMBER: &str = "net/fabricmc/fabric/api/gamerule/v1/GameRuleBuilder$NumberRuleBuilder";
const LOADER: &str = "net/fabricmc/loader/api/FabricLoader";
const MOD_CONTAINER: &str = "net/fabricmc/loader/api/ModContainer";
const MOD_METADATA: &str = "net/fabricmc/loader/api/metadata/ModMetadata";
const VERSION: &str = "net/fabricmc/loader/api/Version";
const BUCKET: &str = "net/minecraft/world/item/BucketItem";
const SPAWN_EGG: &str = "net/minecraft/world/item/SpawnEggItem";
const MAP_ITEM: &str = "net/minecraft/world/item/MapItem";
const BOAT_ITEM: &str = "net/minecraft/world/item/BoatItem";
const STANDING_WALL: &str = "net/minecraft/world/item/StandingAndWallBlockItem";
const HANGING_SIGN_ITEM: &str = "net/minecraft/world/item/HangingSignItem";
const BLOCK_ITEM: &str = "net/minecraft/world/item/BlockItem";
const INTERACTION_RESULT: &str = "net/minecraft/world/InteractionResult";
const RARITY: &str = "net/minecraft/world/item/Rarity";
const ITEM_USE_ANIMATION: &str = "net/minecraft/world/item/ItemUseAnimation";
const CLIP_FLUID: &str = "net/minecraft/world/level/ClipContext$Fluid";
const PATHFINDER: &str = "net/minecraft/world/entity/PathfinderMob";
const MONSTER: &str = "net/minecraft/world/entity/monster/Monster";
const MOB: &str = "net/minecraft/world/entity/Mob";
const GOLEM: &str = "net/minecraft/world/entity/animal/golem/AbstractGolem";
const LIVING: &str = "net/minecraft/world/entity/LivingEntity";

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
fn resource_stream(vm: &mut Vm, bytes: &[u8]) -> Result<Value> {
    let stream = vm.alloc("java/io/ByteArrayInputStream")?;
    vm.obj_mut(stream)?.bytes = bytes.to_vec();
    vm.set(stream, "#pos", I(0))?;
    Ok(stream)
}
fn resource_object(vm: &mut Vm, id: &str, bytes: &[u8]) -> Result<Value> {
    let resource = vm.alloc(RESOURCE)?;
    let ident = vm.intern(ID, id)?;
    vm.set(resource, "#id", ident)?;
    let pack = vm.string("nclr")?;
    vm.set(resource, "#packId", pack)?;
    vm.obj_mut(resource)?.bytes = bytes.to_vec();
    Ok(resource)
}
fn resource_pack_type(vm: &Vm, o: Value, a: &[Value]) -> String {
    if let Some(first) = a.first() {
        if vm.kind(*first).ok() == Some("net/minecraft/server/packs/PackType") {
            return vm.text(*first).unwrap_or("CLIENT_RESOURCES").to_owned();
        }
    }
    if let Some(pack) = vm.obj(o).ok().and_then(|x| x.get("#packType")) {
        if pack != Null {
            if let Ok(text) = vm.text(pack) {
                return text.to_owned();
            }
        }
    }
    "CLIENT_RESOURCES".into()
}
fn resource_id_arg(vm: &Vm, a: &[Value]) -> Result<String> {
    let value = if a.len() >= 2
        && vm.kind(a[0]).ok() == Some("net/minecraft/server/packs/PackType")
    {
        a[1]
    } else {
        *a.first().ok_or_else(|| Error::new("missing resource id"))?
    };
    Ok(vm.text(value)?.to_owned())
}
fn resource_path(pack_type: &str, id: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let root = if pack_type.contains("SERVER") || pack_type.contains("DATA") {
        "data"
    } else {
        "assets"
    };
    format!("{root}/{ns}/{path}")
}
fn resource_type_suffix(vm: &Vm, value: Value) -> String {
    if value == Null {
        return String::new();
    }
    if let Ok(obj) = vm.obj(value) {
        for key in ["#suffix", "#name"] {
            if let Some(inner) = obj.get(key) {
                if let Ok(text) = vm.text(inner) {
                    let mapped = match text.to_ascii_uppercase().as_str() {
                        "JSON" => ".json",
                        "PNG" => ".png",
                        "TEXT" | "TXT" => ".txt",
                        "ALL" | "ANY" => "",
                        _ => text,
                    };
                    if mapped.starts_with('.') || mapped.is_empty() {
                        return mapped.to_owned();
                    }
                }
            }
        }
    }
    let text = vm.text(value).unwrap_or("");
    match text.to_ascii_uppercase().as_str() {
        "JSON" => ".json".into(),
        "PNG" => ".png".into(),
        "TEXT" | "TXT" => ".txt".into(),
        "ALL" | "ANY" => String::new(),
        _ if text.starts_with('.') => text.to_owned(),
        _ => String::new(),
    }
}
fn resource_list_stream(
    h: &Host,
    vm: &mut Vm,
    pack_type: &str,
    namespace: &str,
    path: &str,
    type_arg: Option<Value>,
) -> Result<Value> {
    let root = if pack_type.contains("SERVER") || pack_type.contains("DATA") {
        "data"
    } else {
        "assets"
    };
    let prefix = if path.is_empty() {
        format!("{root}/{namespace}/")
    } else {
        format!("{root}/{namespace}/{path}/")
    };
    let suffix = type_arg.map(|v| resource_type_suffix(vm, v)).unwrap_or_default();
    let mut ids = Vec::new();
    for key in h.resources.keys() {
        let Some(rel) = key.strip_prefix(&prefix) else { continue };
        let rel = if suffix.is_empty() {
            rel
        } else if let Some(stripped) = rel.strip_suffix(&suffix) {
            stripped
        } else {
            continue;
        };
        if rel.is_empty() {
            continue;
        }
        let id_path = if path.is_empty() {
            rel.to_owned()
        } else {
            format!("{path}/{rel}")
        };
        let id = format!("{namespace}:{id_path}");
        ids.push(vm.intern(ID, &id)?);
        if ids.len() >= 4096 {
            break;
        }
    }
    vm.sequence("java/util/stream/Stream", &ids)
}
fn resource_bytes_for(h: &Host, id: &str) -> Option<Vec<u8>> {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    for root in ["assets", "data"] {
        let key = format!("{root}/{ns}/{path}");
        if let Some(bytes) = h.resources.get(&key) {
            return Some(bytes.clone());
        }
    }
    None
}
fn resource_metadata_empty(vm: &mut Vm) -> Result<Value> {
    let metadata = vm.intern(RESOURCE_METADATA, "EMPTY")?;
    if vm.obj(metadata)?.get("#empty").is_none() {
        vm.set(metadata, "#empty", I(1))?;
    }
    Ok(metadata)
}
fn json_to_java(vm: &mut Vm, value: &serde_json::Value) -> Result<Value> {
    Ok(match value {
        serde_json::Value::Null => Null,
        serde_json::Value::Bool(flag) => {
            let v = vm.alloc("java/lang/Boolean")?;
            vm.set(v, "#value", I(*flag as i32))?;
            v
        }
        serde_json::Value::Number(number) => {
            if let Some(value) = number.as_i64() {
                if i32::try_from(value).is_ok() {
                    let v = vm.alloc("java/lang/Integer")?;
                    vm.set(v, "#value", I(value as i32))?;
                    v
                } else {
                    let v = vm.alloc("java/lang/Long")?;
                    vm.set(v, "#value", J(value))?;
                    v
                }
            } else {
                let v = vm.alloc("java/lang/Double")?;
                vm.set(v, "#value", D(number.as_f64().unwrap_or(0.0)))?;
                v
            }
        }
        serde_json::Value::String(text) => vm.string(text)?,
        serde_json::Value::Array(items) => {
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                values.push(json_to_java(vm, item)?);
            }
            vm.sequence("java/util/ArrayList", &values)?
        }
        serde_json::Value::Object(map) => {
            let mut values = Vec::with_capacity(map.len() * 2);
            for (key, item) in map {
                values.push(vm.string(key)?);
                values.push(json_to_java(vm, item)?);
            }
            vm.sequence("java/util/LinkedHashMap", &values)?
        }
    })
}

fn boxed_json_value(vm: &mut Vm, class: &str, raw: Value) -> Result<Value> {
    let v = vm.alloc(class)?;
    vm.set(v, "#value", raw)?;
    Ok(v)
}

fn optional_json_value(vm: &mut Vm, value: Option<Value>) -> Result<Value> {
    let v = vm.alloc(OPTIONAL)?;
    if let Some(value) = value {
        vm.set(v, "#some", value)?;
    }
    Ok(v)
}

fn decode_primitive_json(vm: &mut Vm, name: &str, json: &serde_json::Value) -> Result<Value> {
    match name {
        "BOOL" => {
            let value = json.as_bool().ok_or("expected boolean")?;
            boxed_json_value(vm, "java/lang/Boolean", I(value as i32))
        }
        "BYTE" => {
            let value = json.as_i64().ok_or("expected byte")?;
            if !(i8::MIN as i64..=i8::MAX as i64).contains(&value) {
                return Err("byte range".into());
            }
            boxed_json_value(vm, "java/lang/Byte", I(value as i32))
        }
        "SHORT" => {
            let value = json.as_i64().ok_or("expected short")?;
            if !(i16::MIN as i64..=i16::MAX as i64).contains(&value) {
                return Err("short range".into());
            }
            boxed_json_value(vm, "java/lang/Short", I(value as i32))
        }
        "INT" => {
            let value = json.as_i64().ok_or("expected int")?;
            if !(i32::MIN as i64..=i32::MAX as i64).contains(&value) {
                return Err("int range".into());
            }
            boxed_json_value(vm, "java/lang/Integer", I(value as i32))
        }
        "LONG" => {
            let value = json.as_i64().ok_or("expected long")?;
            boxed_json_value(vm, "java/lang/Long", J(value))
        }
        "FLOAT" => {
            let value = json.as_f64().ok_or("expected float")?;
            boxed_json_value(vm, "java/lang/Float", F(value as f32))
        }
        "DOUBLE" => {
            let value = json.as_f64().ok_or("expected double")?;
            boxed_json_value(vm, "java/lang/Double", D(value))
        }
        "STRING" => {
            let value = json.as_str().ok_or("expected string")?;
            vm.string(value)
        }
        "BYTE_BUFFER" => {
            let items = json.as_array().ok_or("expected byte array")?;
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                values.push(I(item.as_i64().ok_or("expected byte")? as i32));
            }
            vm.sequence("[B", &values)
        }
        "INT_STREAM" | "LONG_STREAM" => {
            let items = json.as_array().ok_or("expected number array")?;
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                values.push(if name == "INT_STREAM" {
                    I(item.as_i64().ok_or("expected int")? as i32)
                } else {
                    J(item.as_i64().ok_or("expected long")?)
                });
            }
            vm.sequence(
                if name == "INT_STREAM" {
                    "java/util/stream/IntStream"
                } else {
                    "java/util/stream/LongStream"
                },
                &values,
            )
        }
        _ => Err("unsupported primitive codec".into()),
    }
}

fn unwrap_data_result(vm: &Vm, value: Value) -> Result<Value> {
    if matches!(
        vm.kind(value).ok(),
        Some(DATA_RESULT | "com/mojang/serialization/DataResult$Success" | "com/mojang/serialization/DataResult$Error")
    ) {
        if vm.obj(value)?.get("#error").is_some() {
            return Err("data result error".into());
        }
        return vm
            .obj(value)?
            .get("#value")
            .ok_or_else(|| "empty data result".into());
    }
    Ok(value)
}

fn decode_record_codec(
    h: &mut Host,
    vm: &mut Vm,
    elements: &[Value],
    json: &serde_json::Value,
) -> Result<Value> {
    if elements.is_empty() {
        return Err("record codec has no constructor".into());
    }
    let constructor = *elements.last().unwrap();
    let mut values = Vec::with_capacity(elements.len() - 1);
    for field in &elements[..elements.len() - 1] {
        let value = decode_metadata_codec(h, vm, *field, json)?
            .ok_or("unsupported record field codec")?;
        values.push(value);
    }
    vm.apply(h, constructor, &values)
}

fn decode_metadata_codec(
    h: &mut Host,
    vm: &mut Vm,
    codec: Value,
    json: &serde_json::Value,
) -> Result<Option<Value>> {
    if codec == Null {
        return Ok(None);
    }
    let kind = vm.kind(codec)?.to_owned();
    if kind == PRIMITIVE_CODEC {
        let name = vm.text(codec)?.to_owned();
        return Ok(Some(decode_primitive_json(vm, &name, json)?));
    }
    if kind != CODEC && kind != MAP_CODEC {
        return Ok(None);
    }
    let obj = vm.obj(codec)?;
    let text = obj.text.clone();
    let elements = obj.elements.clone();
    let parent = obj.get("#parent");
    if text == "record" {
        return Ok(Some(decode_record_codec(h, vm, &elements, json)?));
    }
    if text == "create" || text == "mapCodec" {
        let function = *elements.first().ok_or("record codec builder missing function")?;
        let instance = vm.alloc("com/mojang/serialization/codecs/RecordCodecBuilder$Instance")?;
        let result = vm.apply(h, function, &[instance])?;
        return decode_metadata_codec(h, vm, result, json);
    }
    if text == "fieldOf" {
        let name = vm.text(*elements.first().ok_or("fieldOf missing name")?)?.to_owned();
        let parent = parent.ok_or("fieldOf missing parent codec")?;
        let field = json
            .as_object()
            .and_then(|object| object.get(&name))
            .ok_or("missing codec field")?;
        return decode_metadata_codec(h, vm, parent, field);
    }
    if text == "optionalFieldOf" {
        let name = vm.text(*elements.first().ok_or("optionalFieldOf missing name")?)?.to_owned();
        let parent = parent.ok_or("optionalFieldOf missing parent codec")?;
        let field = json.as_object().and_then(|object| object.get(&name));
        if let Some(field) = field {
            let Some(value) = decode_metadata_codec(h, vm, parent, field)? else {
                return Ok(None);
            };
            if elements.len() == 1 {
                return Ok(Some(optional_json_value(vm, Some(value))?));
            }
            return Ok(Some(value));
        }
        if elements.len() == 1 {
            return Ok(Some(optional_json_value(vm, None)?));
        }
        if elements.len() == 2 {
            return Ok(Some(elements[1]));
        }
        if elements.len() == 4 {
            return Ok(Some(elements[2]));
        }
        return Err("optionalFieldOf missing default".into());
    }
    if text == "listOf" || text == "list" {
        let inner = if let Some(inner) = elements.first() {
            *inner
        } else {
            parent.ok_or("list codec missing inner codec")?
        };
        let items = json.as_array().ok_or("expected list")?;
        let mut values = Vec::with_capacity(items.len());
        for item in items {
            let Some(value) = decode_metadata_codec(h, vm, inner, item)? else {
                return Ok(None);
            };
            values.push(value);
        }
        return Ok(Some(vm.sequence("java/util/ArrayList", &values)?));
    }
    if text == "codec" {
        let parent = parent.ok_or("codec() missing parent")?;
        return decode_metadata_codec(h, vm, parent, json);
    }
    if matches!(
        text.as_str(),
        "xmap" | "map" | "comapFlatMap" | "flatXmap" | "flatComapMap" | "flatMap"
    ) {
        let parent = parent.ok_or("mapped codec missing parent")?;
        let function = *elements.first().ok_or("mapped codec missing function")?;
        let Some(decoded) = decode_metadata_codec(h, vm, parent, json)? else {
            return Ok(None);
        };
        let transformed = vm.apply(h, function, &[decoded])?;
        return Ok(Some(unwrap_data_result(vm, transformed)?));
    }
    if text == "unit" {
        let value = *elements.first().ok_or("unit codec missing value")?;
        if vm
            .obj(value)
            .ok()
            .and_then(|obj| obj.lambda.clone())
            .is_some_and(|lambda| lambda.instantiated.starts_with("()"))
        {
            return Ok(Some(vm.apply(h, value, &[])?));
        }
        return Ok(Some(value));
    }
    if matches!(text.as_str(), "intRange" | "floatRange" | "doubleRange") {
        let min = elements.first().copied().ok_or("range codec missing min")?;
        let max = elements.get(1).copied().ok_or("range codec missing max")?;
        let value = json.as_f64().ok_or("expected range number")?;
        let (low, high) = match (min, max) {
            (I(low), I(high)) => (low as f64, high as f64),
            (F(low), F(high)) => (low as f64, high as f64),
            (D(low), D(high)) => (low, high),
            _ => return Err("invalid range bounds".into()),
        };
        if value < low || value > high {
            return Err("range value out of bounds".into());
        }
        return Ok(Some(match text.as_str() {
            "intRange" => boxed_json_value(vm, "java/lang/Integer", I(value as i32))?,
            "floatRange" => boxed_json_value(vm, "java/lang/Float", F(value as f32))?,
            _ => boxed_json_value(vm, "java/lang/Double", D(value))?,
        }));
    }
    if text == "pair" || text == "either" {
        let left = *elements.first().ok_or("pair codec missing left")?;
        let right = *elements.get(1).ok_or("pair codec missing right")?;
        if text == "either" {
            if let Ok(Some(value)) = decode_metadata_codec(h, vm, left, json) {
                let either = vm.alloc("com/mojang/datafixers/util/Either")?;
                vm.set(either, "#left", value)?;
                return Ok(Some(either));
            }
            let Some(value) = decode_metadata_codec(h, vm, right, json)? else {
                return Ok(None);
            };
            let either = vm.alloc("com/mojang/datafixers/util/Either")?;
            vm.set(either, "#right", value)?;
            return Ok(Some(either));
        }
        let items = json.as_array().ok_or("expected pair array")?;
        if items.len() != 2 {
            return Err("pair length".into());
        }
        let left_value = decode_metadata_codec(h, vm, left, &items[0])?
            .ok_or("unsupported pair left codec")?;
        let right_value = decode_metadata_codec(h, vm, right, &items[1])?
            .ok_or("unsupported pair right codec")?;
        let pair = vm.alloc("com/mojang/datafixers/util/Pair")?;
        vm.set(pair, "#first", left_value)?;
        vm.set(pair, "#second", right_value)?;
        return Ok(Some(pair));
    }
    if text == "mapPair" || text == "mapEither" {
        let left = *elements.first().ok_or("mapPair missing left")?;
        let right = *elements.get(1).ok_or("mapPair missing right")?;
        if text == "mapEither" {
            if let Ok(Some(value)) = decode_metadata_codec(h, vm, left, json) {
                let either = vm.alloc("com/mojang/datafixers/util/Either")?;
                vm.set(either, "#left", value)?;
                return Ok(Some(either));
            }
            let Some(value) = decode_metadata_codec(h, vm, right, json)? else {
                return Ok(None);
            };
            let either = vm.alloc("com/mojang/datafixers/util/Either")?;
            vm.set(either, "#right", value)?;
            return Ok(Some(either));
        }
        let left_value = decode_metadata_codec(h, vm, left, json)?
            .ok_or("unsupported mapPair left codec")?;
        let right_value = decode_metadata_codec(h, vm, right, json)?
            .ok_or("unsupported mapPair right codec")?;
        let pair = vm.alloc("com/mojang/datafixers/util/Pair")?;
        vm.set(pair, "#first", left_value)?;
        vm.set(pair, "#second", right_value)?;
        return Ok(Some(pair));
    }
    if !text.is_empty() {
        if text == "net/minecraft/resources/Identifier.CODEC" {
            let value = json.as_str().ok_or("expected identifier string")?;
            return Ok(Some(vm.intern(ID, value)?));
        }
        if text == "net/minecraft/network/chat/ComponentSerialization.CODEC" {
            let value = match json {
                serde_json::Value::String(value) => value.clone(),
                _ => json
                    .get("text")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_owned(),
            };
            return Ok(Some(vm.named("net/minecraft/network/chat/MutableComponent", &value)?));
        }
        return Ok(None);
    }
    if elements.is_empty() {
        if let Some(parent) = parent {
            return decode_metadata_codec(h, vm, parent, json);
        }
    }
    Ok(None)
}

fn metadata_section_for_type(
    h: &mut Host,
    vm: &mut Vm,
    section_type: Value,
    name: &str,
    json: &serde_json::Value,
) -> Result<Option<Value>> {
    if let Some(codec) = vm.obj(section_type).ok().and_then(|obj| obj.get("#codec")) {
        if codec != Null {
            match decode_metadata_codec(h, vm, codec, json) {
                Ok(Some(value)) => return Ok(Some(value)),
                Ok(None) => {}
                Err(_) => return Ok(None),
            }
        }
    }
    Ok(Some(metadata_section_value(vm, name, json)?))
}

fn metadata_section_value(vm: &mut Vm, name: &str, value: &serde_json::Value) -> Result<Value> {
    if name == "pack" && value.is_object() {
        pack_metadata_section(vm, value)
    } else {
        json_to_java(vm, value)
    }
}

fn pack_metadata_section(vm: &mut Vm, value: &serde_json::Value) -> Result<Value> {
    let section = vm.alloc(PACK_METADATA_SECTION)?;
    let description = value
        .get("description")
        .map(|value| match value {
            serde_json::Value::String(text) => text.clone(),
            serde_json::Value::Object(map) => map
                .get("text")
                .and_then(|text| text.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string()),
            other => other.to_string(),
        })
        .unwrap_or_default();
    let description = vm.named("net/minecraft/network/chat/MutableComponent", &description)?;
    vm.set(section, "#description", description)?;
    let format = value
        .get("pack_format")
        .and_then(|value| value.as_i64())
        .unwrap_or(0) as i32;
    vm.set(section, "#packFormat", I(format))?;
    let supported = vm.alloc("java/util/Optional")?;
    if let Some(range) = value.get("supported_formats") {
        let (min, max) = if let Some(range) = range.as_object() {
            (
                range.get("min_inclusive").and_then(|v| v.as_i64()),
                range.get("max_inclusive").and_then(|v| v.as_i64()),
            )
        } else if let Some(format) = range.as_i64() {
            (Some(format), Some(format))
        } else {
            (None, None)
        };
        if let (Some(min), Some(max)) = (min, max) {
            let inclusive = vm.alloc("net/minecraft/util/InclusiveRange")?;
            vm.set(inclusive, "#minInclusive", I(min as i32))?;
            vm.set(inclusive, "#maxInclusive", I(max as i32))?;
            vm.set(supported, "#some", inclusive)?;
        }
    }
    vm.set(section, "#supportedFormats", supported)?;
    Ok(section)
}
fn metadata_section_name(vm: &Vm, section_type: Value) -> String {
    if let Ok(obj) = vm.obj(section_type) {
        if let Some(name) = obj.get("#name") {
            if let Ok(text) = vm.text(name) {
                return text.to_owned();
            }
        }
    }
    vm.text(section_type).unwrap_or("").to_owned()
}
fn metadata_copy_sections(vm: &mut Vm, source: Value, sections: Value) -> Result<Value> {
    let mut copied = Vec::new();
    if sections != Null {
        let kind = vm.kind(sections).unwrap_or("").to_owned();
        let items = if kind.starts_with('[') || kind == "java/util/List" || kind == "java/util/Collection" {
            vm.obj(sections)?.elements.clone()
        } else {
            vec![sections]
        };
        for item in items {
            let name = metadata_section_name(vm, item);
            if name.is_empty() {
                continue;
            }
            if let Some(value) = vm.obj(source)?.get(&format!("#section/{name}")) {
                let raw = vm.obj(source)?.get(&format!("#raw/{name}"));
                copied.push((name, value, raw));
            }
        }
    }
    if copied.is_empty() {
        return resource_metadata_empty(vm);
    }
    let metadata = vm.alloc(RESOURCE_METADATA)?;
    for (name, value, raw) in copied {
        vm.set(metadata, &format!("#section/{name}"), value)?;
        if let Some(raw) = raw {
            vm.set(metadata, &format!("#raw/{name}"), raw)?;
        }
    }
    Ok(metadata)
}
fn resource_pack_object(vm: &mut Vm, id: &str) -> Result<Value> {
    let pack = vm.intern(RESOURCE_PACK, id)?;
    if vm.obj(pack)?.get("#id").is_none() {
        let value = vm.string(id)?;
        vm.set(pack, "#id", value)?;
    }
    Ok(pack)
}
fn read_stream_bytes(vm: &mut Vm, h: &mut dyn Bindings, stream: Value) -> Result<Vec<u8>> {
    if stream == Null {
        return Ok(Vec::new());
    }
    let bytes = vm.call(
        h,
        stream,
        &Method::new("java/io/InputStream", "readAllBytes", "()[B"),
        &[],
    )?;
    let mut out = Vec::new();
    for value in &vm.obj(bytes)?.elements {
        out.push(value.int()? as u8);
    }
    Ok(out)
}
fn resource_manager_entries(h: &Host, starting_path: &str) -> Vec<(String, Vec<u8>)> {
    let prefix = if starting_path.is_empty() {
        String::new()
    } else {
        format!("{}/", starting_path.trim_end_matches('/'))
    };
    let mut out = Vec::new();
    for (key, bytes) in &h.resources {
        let Some((root, rest)) = key.split_once('/') else { continue };
        if root != "assets" && root != "data" {
            continue;
        }
        let Some((ns, tail)) = rest.split_once('/') else { continue };
        if ns.is_empty() || tail.is_empty() {
            continue;
        }
        if !prefix.is_empty() && !tail.starts_with(&prefix) {
            continue;
        }
        out.push((format!("{ns}:{tail}"), bytes.clone()));
        if out.len() >= 4096 {
            break;
        }
    }
    out
}
fn resource_manager_namespaces(h: &Host) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for key in h.resources.keys() {
        let Some((root, rest)) = key.split_once('/') else { continue };
        if root != "assets" && root != "data" {
            continue;
        }
        let Some((ns, _)) = rest.split_once('/') else { continue };
        if !ns.is_empty() {
            out.insert(ns.to_owned());
        }
    }
    out
}
fn resource_manager_find(
    h: &mut Host,
    vm: &mut Vm,
    starting_path: &str,
    predicate: Value,
    stacks: bool,
) -> Result<Value> {
    let mut entries: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
    for (id, bytes) in resource_manager_entries(h, starting_path) {
        if predicate != Null {
            let ident = vm.intern(ID, &id)?;
            let kind = vm.kind(predicate)?.to_owned();
            let result = vm.call(
                h,
                predicate,
                &Method::new(&kind, "test", "(Ljava/lang/Object;)Z"),
                &[ident],
            )?;
            if !result.boolean()? {
                continue;
            }
        }
        entries.entry(id).or_default().push(bytes);
    }
    let mut pairs = Vec::new();
    for (id, list) in entries {
        let ident = vm.intern(ID, &id)?;
        if stacks {
            let mut resources = Vec::new();
            for bytes in list {
                resources.push(resource_object(vm, &id, &bytes)?);
            }
            let resources = vm.sequence("java/util/List", &resources)?;
            pairs.push(ident);
            pairs.push(resources);
        } else {
            let bytes = list.into_iter().next().unwrap_or_default();
            let resource = resource_object(vm, &id, &bytes)?;
            pairs.push(ident);
            pairs.push(resource);
        }
    }
    vm.sequence("java/util/HashMap", &pairs)
}
fn flammable_key(vm: &Vm, value: Value) -> Result<String> {
    if vm.kind(value).ok() == Some(TAG_KEY) {
        let id = vm
            .obj(value)?
            .get("#id")
            .and_then(|v| vm.text(v).ok())
            .map(str::to_owned)
            .unwrap_or_else(|| vm.text(value).unwrap_or("").to_owned());
        return Ok(format!("#tag:{id}"));
    }
    if let Ok(obj) = vm.obj(value) {
        if let Some(id) = obj.get("#id") {
            if let Ok(text) = vm.text(id) {
                return Ok(text.to_owned());
            }
        }
    }
    Ok(vm.text(value).unwrap_or("").to_owned())
}
fn flammable_lookup(vm: &Vm, o: Value, target: Value) -> Result<Option<(i32, i32)>> {
    let key = flammable_key(vm, target)?;
    let burn_key = format!("#burn/{key}");
    let spread_key = format!("#spread/{key}");
    if let Some(burn) = vm.obj(o)?.get(&burn_key) {
        let burn = burn.int().unwrap_or(0);
        let spread = vm.obj(o)?.get(&spread_key).and_then(|v| v.int().ok()).unwrap_or(0);
        return Ok(Some((burn, spread)));
    }
    let tags = vm.obj(target).ok().and_then(|x| x.get("#tags"));
    if let Some(tags) = tags {
        let fields = vm.obj(o)?.fields.clone();
        for (field, burn) in fields {
            let Some(tag_id) = field.strip_prefix("#burn/#tag:") else { continue };
            if tag_set_contains(vm, tags, tag_id) {
                let spread = vm
                    .obj(o)?
                    .get(&format!("#spread/#tag:{tag_id}"))
                    .and_then(|v| v.int().ok())
                    .unwrap_or(0);
                return Ok(Some((burn.int().unwrap_or(0), spread)));
            }
        }
    }
    Ok(None)
}
fn holder(vm: &mut Vm, value: Value) -> Result<Value> {
    let h = vm.alloc(HOLDER_REF)?;
    vm.set(h, "#value", value)?;
    Ok(h)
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
fn stack(vm: &mut Vm, item: Value, count: i32) -> Result<Value> {
    let s = vm.alloc(STACK)?;
    let item = item_of(vm, item)?;
    vm.set(s, "#item", item)?;
    vm.set(s, "#count", I(count))?;
    if let Some(props) = vm.obj(item)?.get("#props") {
        for (k, x) in vm.obj(props)?.fields.clone() {
            if k.starts_with("#component/") {
                vm.set(s, &k, x)?;
            }
        }
    }
    Ok(s)
}
fn item_id(vm: &Vm, item: Value) -> String {
    let item = item_of(vm, item).unwrap_or(item);
    if let Ok(obj) = vm.obj(item) {
        if let Some(ident) = obj.get("#id") {
            if let Ok(s) = vm.text(ident) {
                return s.to_owned();
            }
        }
    }
    vm.text(item).map(str::to_owned).unwrap_or_default()
}
fn item_prop(vm: &Vm, item: Value, key: &str) -> Option<Value> {
    let item = item_of(vm, item).ok()?;
    let props = vm.obj(item).ok()?.get("#props")?;
    vm.obj(props).ok()?.get(key)
}
fn item_description_id(vm: &Vm, item: Value) -> String {
    let id = item_id(vm, item);
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id.as_str()));
    format!("item.{ns}.{}", path.replace('/', "."))
}
fn stack_item(vm: &Vm, o: Value) -> Value {
    vm.obj(o).ok().and_then(|x| x.get("#item")).unwrap_or(Null)
}
fn stack_damage(vm: &Vm, o: Value) -> i32 {
    vm.obj(o).ok().and_then(|x| x.get("#damage")).and_then(|v| v.int().ok()).unwrap_or(0)
}
fn stack_max_damage(vm: &Vm, o: Value) -> i32 {
    item_prop(vm, stack_item(vm, o), "#maxDamage").and_then(|v| v.int().ok()).unwrap_or(0)
}
fn stack_max_stack(vm: &Vm, o: Value) -> i32 {
    item_prop(vm, stack_item(vm, o), "#max").and_then(|v| v.int().ok()).unwrap_or(64)
}
fn tag_matches(vm: &Vm, v: Value, tag_id: &str) -> bool {
    if let Ok(s) = vm.text(v) {
        if s == tag_id {
            return true;
        }
    }
    if let Ok(o) = vm.obj(v) {
        for key in ["#id", "#location"] {
            if let Some(inner) = o.get(key) {
                if let Ok(s) = vm.text(inner) {
                    if s == tag_id {
                        return true;
                    }
                }
            }
        }
    }
    false
}
fn tag_set_contains(vm: &Vm, tags: Value, tag_id: &str) -> bool {
    let Ok(o) = vm.obj(tags) else { return false };
    if o.class.contains("Map") {
        for pair in o.elements.chunks(2) {
            if let Some(k) = pair.first() {
                if tag_matches(vm, *k, tag_id) {
                    return true;
                }
            }
        }
    } else {
        for e in &o.elements {
            if tag_matches(vm, *e, tag_id) {
                return true;
            }
        }
    }
    false
}
fn copy_stack(vm: &mut Vm, o: Value, count: Option<i32>) -> Result<Value> {
    let out = vm.alloc(STACK)?;
    for (k, v) in vm.obj(o)?.fields.clone() {
        vm.set(out, &k, v)?;
    }
    if let Some(n) = count {
        vm.set(out, "#count", I(n))?;
    }
    Ok(out)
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
fn enum_values(vm: &mut Vm, class: &str, names: &[&str]) -> Result<Value> {
    let mut vals = Vec::new();
    for (i, name) in names.iter().enumerate() {
        vals.push(enum_value(vm, class, name, i)?);
    }
    vm.sequence(&format!("[L{class};"), &vals)
}
fn builder(vm: &mut Vm, class: &str, default: Value) -> Result<Value> {
    let b = vm.alloc(class)?;
    vm.set(b, "#default", default)?;
    let __t1 = vm.intern(GAME_RULE_CATEGORY, "minecraft:misc")?;
    vm.set(b, "#category", __t1)?;
    let __t2 = vm.intern(CODEC, "GAME_RULE")?;
    vm.set(b, "#codec", __t2)?;
    let __t3 = vm.intern("com/mojang/brigadier/arguments/ArgumentType", "GAME_RULE")?;
    vm.set(b, "#argumentType", __t3)?;
    vm.set(b, "#commandResultSupplier", Null)?;
    vm.set(b, "#requiredFeatures", Null)?;
    vm.set(b, "#min", Null)?;
    vm.set(b, "#max", Null)?;
    let __t4 = vm.sequence(LIST, &[])?;
    vm.set(b, "#supportedValues", __t4)?;
    Ok(b)
}
fn game_rule(vm: &mut Vm, b: Value) -> Result<Value> {
    let r = vm.alloc(GAME_RULE)?;
    for key in ["#default", "#category", "#codec", "#argumentType", "#commandResultSupplier", "#requiredFeatures"] {
        let __t1 = at(vm, b, key)?;
        vm.set(r, key, __t1)?;
    }
    vm.set(r, "#id", Null)?;
    Ok(r)
}
fn armor_material(vm: &mut Vm, durability: i32, defense: Value, enchant: i32, sound: Value, toughness: f32, knockback: f32, repair: Value, asset: Value) -> Result<Value> {
    let m = vm.alloc(ARMOR_MATERIAL)?;
    vm.set(m, "#durability", I(durability))?;
    vm.set(m, "#defense", defense)?;
    vm.set(m, "#enchantmentValue", I(enchant))?;
    vm.set(m, "#equipSound", sound)?;
    vm.set(m, "#toughness", F(toughness))?;
    vm.set(m, "#knockbackResistance", F(knockback))?;
    vm.set(m, "#repairIngredient", repair)?;
    vm.set(m, "#assetId", asset)?;
    Ok(m)
}
fn tool_material(vm: &mut Vm, incorrect: Value, durability: i32, speed: f32, damage: f32, enchant: i32, repair: Value) -> Result<Value> {
    let m = vm.alloc(TOOL_MATERIAL)?;
    vm.set(m, "#incorrectBlocksForDrops", incorrect)?;
    vm.set(m, "#durability", I(durability))?;
    vm.set(m, "#speed", F(speed))?;
    vm.set(m, "#attackDamageBonus", F(damage))?;
    vm.set(m, "#enchantmentValue", I(enchant))?;
    vm.set(m, "#repairItems", repair)?;
    Ok(m)
}
fn equippable(vm: &mut Vm, slot: Value, sound: Value, asset: Value, camera: Value, allowed: Value, dispensable: bool, swappable: bool, damage: bool, interact: bool, sheared: bool, shear_sound: Value) -> Result<Value> {
    let e = vm.alloc(EQUIPPABLE)?;
    vm.set(e, "#slot", slot)?;
    vm.set(e, "#equipSound", sound)?;
    vm.set(e, "#assetId", asset)?;
    vm.set(e, "#cameraOverlay", camera)?;
    vm.set(e, "#allowedEntities", allowed)?;
    vm.set(e, "#dispensable", I(dispensable as i32))?;
    vm.set(e, "#swappable", I(swappable as i32))?;
    vm.set(e, "#damageOnHurt", I(damage as i32))?;
    vm.set(e, "#equipOnInteract", I(interact as i32))?;
    vm.set(e, "#canBeSheared", I(sheared as i32))?;
    vm.set(e, "#shearingSound", shear_sound)?;
    Ok(e)
}
fn sound_event(vm: &mut Vm, location: Value, range: Option<f32>) -> Result<Value> {
    let s = vm.alloc(SOUND_EVENT)?;
    vm.set(s, "#location", location)?;
    let opt = if let Some(r) = range {
        let f = boxed_float(vm, r)?;
        optional(vm, Some(f))?
    } else {
        optional(vm, None)?
    };
    vm.set(s, "#fixedRange", opt)?;
    Ok(s)
}
fn boxed_float(vm: &mut Vm, v: f32) -> Result<Value> {
    let o = vm.alloc("java/lang/Float")?;
    vm.set(o, "#value", F(v))?;
    Ok(o)
}
fn vec3(vm: &mut Vm, x: f64, y: f64, z: f64) -> Result<Value> {
    let v = vm.alloc(VEC3)?;
    vm.set(v, "x", D(x))?;
    vm.set(v, "y", D(y))?;
    vm.set(v, "z", D(z))?;
    Ok(v)
}
fn vec3_coords(vm: &Vm, v: Value) -> Result<(f64, f64, f64)> {
    let obj = vm.obj(v)?;
    let x = obj.get("x").unwrap_or(D(0.0)).double()?;
    let y = obj.get("y").unwrap_or(D(0.0)).double()?;
    let z = obj.get("z").unwrap_or(D(0.0)).double()?;
    Ok((x, y, z))
}
fn block_pos(vm: &mut Vm, x: i32, y: i32, z: i32) -> Result<Value> {
    let v = vm.alloc(BLOCK_POS)?;
    vm.set(v, "x", I(x))?;
    vm.set(v, "y", I(y))?;
    vm.set(v, "z", I(z))?;
    Ok(v)
}
fn pos_coords(vm: &Vm, v: Value) -> Result<(i32, i32, i32)> {
    let obj = vm.obj(v)?;
    let x = obj.get("x").unwrap_or(I(0)).int()?;
    let y = obj.get("y").unwrap_or(I(0)).int()?;
    let z = obj.get("z").unwrap_or(I(0)).int()?;
    Ok((x, y, z))
}
fn direction_delta(vm: &Vm, dir: Value) -> Result<(i32, i32, i32)> {
    Ok(match vm.text(dir)? {
        "DOWN" => (0, -1, 0),
        "UP" => (0, 1, 0),
        "NORTH" => (0, 0, -1),
        "SOUTH" => (0, 0, 1),
        "WEST" => (-1, 0, 0),
        "EAST" => (1, 0, 0),
        _ => (0, 0, 0),
    })
}
pub(super) fn field(vm: &mut Vm, m: &Method) -> Result<Option<Value>> {
    let v = match (m.owner.as_str(), m.name.as_str()) {
        (RESOURCE_METADATA, "EMPTY" | "EMPTY_SUPPLIER") => resource_metadata_empty(vm)?,
        (RESOURCE_PROVIDER, "EMPTY" | "MISSING") => {
            let v = vm.intern(RESOURCE_PROVIDER, "EMPTY")?;
            if vm.obj(v)?.get("#empty").is_none() {
                vm.set(v, "#empty", I(1))?;
            }
            v
        }
        (RESOURCE_FACTORY, "MISSING") => {
            let v = vm.intern(RESOURCE_FACTORY, "MISSING")?;
            if vm.obj(v)?.get("#empty").is_none() {
                vm.set(v, "#empty", I(1))?;
            }
            v
        }
        (RESOURCE_MANAGER_EMPTY, _) => vm.intern(RESOURCE_MANAGER_EMPTY, m.name.as_str())?,
        (METADATA_SECTION_TYPE, _) => {
            let v = vm.intern(METADATA_SECTION_TYPE, m.name.as_str())?;
            if vm.obj(v)?.get("#name").is_none() {
                let name = vm.string(&m.name.to_ascii_lowercase())?;
                vm.set(v, "#name", name)?;
            }
            v
        }
        (PACK_METADATA_SECTION, "TYPE") => {
            let v = vm.intern(METADATA_SECTION_TYPE, "PACK")?;
            if vm.obj(v)?.get("#name").is_none() {
                let name = vm.string("pack")?;
                vm.set(v, "#name", name)?;
            }
            if vm.obj(v)?.get("#codec").is_none() {
                let codec = vm.intern(CODEC, "PACK_METADATA_SECTION")?;
                vm.set(v, "#codec", codec)?;
            }
            v
        }
        (PACK_METADATA_SECTION, "CODEC") => vm.intern(CODEC, "PACK_METADATA_SECTION")?,
        ("net/minecraft/server/packs/repository/PackSource", _) => {
            vm.intern("net/minecraft/server/packs/repository/PackSource", m.name.as_str())?
        }
        (STAT_FORMATTER, _) => vm.intern(STAT_FORMATTER, m.name.as_str())?,
        (STATS, _) => {
            let class = bindings::class(&m.desc)?;
            if class == "net/minecraft/stats/StatType" {
                vm.intern(STAT_TYPE, m.name.as_str())?
            } else if class == "net/minecraft/resources/Identifier" {
                vm.intern(ID, &format!("minecraft:{}", m.name.to_ascii_lowercase()))?
            } else {
                vm.intern(class, m.name.as_str())?
            }
        }
        ("net/minecraft/server/packs/PackType", _) => {
            let ordinal = match m.name.as_str() {
                "CLIENT_RESOURCES" => 0,
                "SERVER_DATA" => 1,
                "COMMON" => 2,
                _ => 0,
            };
            let v = vm.intern("net/minecraft/server/packs/PackType", m.name.as_str())?;
            if vm.obj(v)?.get("#name").is_none() {
                let text = vm.string(m.name.as_str())?;
                vm.set(v, "#name", text)?;
                vm.set(v, "#ordinal", I(ordinal))?;
            }
            v
        }
        ("net/minecraft/server/packs/repository/Pack$Position", _) => {
            let ordinal = match m.name.as_str() {
                "TOP" => 0,
                "BOTTOM" => 1,
                _ => 0,
            };
            let v = vm.intern("net/minecraft/server/packs/repository/Pack$Position", m.name.as_str())?;
            if vm.obj(v)?.get("#name").is_none() {
                let text = vm.string(m.name.as_str())?;
                vm.set(v, "#name", text)?;
                vm.set(v, "#ordinal", I(ordinal))?;
            }
            v
        }
        ("net/minecraft/network/syncher/EntityDataSerializers", _) => {
            vm.intern("net/minecraft/network/syncher/EntityDataSerializer", m.name.as_str())?
        }
        (VEC3, "ZERO") => vec3(vm, 0.0, 0.0, 0.0)?,
        (BLOCK_POS, "ZERO") => block_pos(vm, 0, 0, 0)?,
        (BLOCK_POS, "CODEC") => vm.intern(CODEC, "BLOCK_POS")?,
        (BLOCK_POS, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "BLOCK_POS")?,
        (BLOCK_POS, "MAX_HORIZONTAL_COORDINATE") => I(30_000_000),
        (SOUND_TYPE, _) => {
            let v = vm.intern(SOUND_TYPE, m.name.as_str())?;
            if vm.obj(v)?.get("#breakSound").is_none() {
                let id = vm.intern(ID, &format!("minecraft:block.{}", m.name.to_ascii_lowercase()))?;
                let sound = sound_event(vm, id, None)?;
                for key in ["#breakSound", "#stepSound", "#placeSound", "#hitSound", "#fallSound"] {
                    vm.set(v, key, sound)?;
                }
                vm.set(v, "#volume", F(1.0))?;
                vm.set(v, "#pitch", F(1.0))?;
            }
            v
        }
        (SOUND_EVENT, "DIRECT_CODEC") => vm.intern(CODEC, "SOUND_EVENT")?,
        (SOUND_EVENT, "CODEC") => vm.intern(CODEC, "SOUND_EVENT_HOLDER")?,
        (SOUND_EVENT, "DIRECT_STREAM_CODEC") => vm.intern(STREAM_CODEC, "SOUND_EVENT")?,
        (SOUND_EVENT, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "SOUND_EVENT_HOLDER")?,
        (MAP_DECORATION, "CODEC") => vm.intern(CODEC, "MAP_DECORATION_TYPE")?,
        (MAP_DECORATION, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "MAP_DECORATION_TYPE")?,
        (EQUIPPABLE, "CODEC") => vm.intern(CODEC, "EQUIPPABLE")?,
        (EQUIPPABLE, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "EQUIPPABLE")?,
        (ITEM_ATTRIBUTE_MODIFIERS, "CODEC") => vm.intern(CODEC, "ITEM_ATTRIBUTE_MODIFIERS")?,
        (ITEM_ATTRIBUTE_MODIFIERS, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "ITEM_ATTRIBUTE_MODIFIERS")?,
        (ITEM_LORE, "CODEC") => vm.intern(CODEC, "ITEM_LORE")?,
        (ITEM_LORE, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "ITEM_LORE")?,
        (TOOLTIP_DISPLAY, "CODEC") => vm.intern(CODEC, "TOOLTIP_DISPLAY")?,
        (TOOLTIP_DISPLAY, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "TOOLTIP_DISPLAY")?,
        (CONSUMABLE, "CODEC") => vm.intern(CODEC, "CONSUMABLE")?,
        (CONSUMABLE, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "CONSUMABLE")?,
        (FOOD, "DIRECT_CODEC") => vm.intern(CODEC, "FOOD_PROPERTIES")?,
        (FOOD, "DIRECT_STREAM_CODEC") => vm.intern(STREAM_CODEC, "FOOD_PROPERTIES")?,
        (BLOCK_ITEM_STATE, "CODEC") => vm.intern(CODEC, "BLOCK_ITEM_STATE_PROPERTIES")?,
        (BLOCK_ITEM_STATE, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "BLOCK_ITEM_STATE_PROPERTIES")?,
        (POTION_CONTENTS, "CODEC") => vm.intern(CODEC, "POTION_CONTENTS")?,
        (POTION_CONTENTS, "STREAM_CODEC") => vm.intern(STREAM_CODEC, "POTION_CONTENTS")?,
        (GAME_RULE_CATEGORY, _) => {
            let full = format!("minecraft:{}", m.name.to_ascii_lowercase());
            let c = vm.intern(GAME_RULE_CATEGORY, &full)?;
            if vm.obj(c)?.get("#id").is_none() {
                let ident = id(vm, &full)?;
                vm.set(c, "#id", ident)?;
            }
            c
        }
        (GRB, "forBoolean") => return Ok(None),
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
        (GRB, "forBoolean", [I(b)]) => builder(vm, GRB_BOOL, I(*b))?,
        (GRB, "forInteger", [I(n)]) => builder(vm, GRB_INT, I(*n))?,
        (GRB, "forDouble", [D(n)]) => builder(vm, GRB_DOUBLE, D(*n))?,
        (GRB, "forEnum", [e]) => builder(vm, GRB_ENUM, *e)?,
        (GRB | GRB_BOOL | GRB_INT | GRB_DOUBLE | GRB_ENUM | GRB_NUMBER, "category", [cat]) => {
            vm.set(o, "#category", *cat)?;
            o
        }
        (GRB | GRB_BOOL | GRB_INT | GRB_DOUBLE | GRB_ENUM | GRB_NUMBER, "codec", [codec]) => {
            vm.set(o, "#codec", *codec)?;
            o
        }
        (GRB | GRB_BOOL | GRB_INT | GRB_DOUBLE | GRB_ENUM | GRB_NUMBER, "argumentType", [arg]) => {
            vm.set(o, "#argumentType", *arg)?;
            o
        }
        (GRB | GRB_BOOL | GRB_INT | GRB_DOUBLE | GRB_ENUM | GRB_NUMBER, "commandResultSupplier", [f]) => {
            vm.set(o, "#commandResultSupplier", *f)?;
            o
        }
        (GRB | GRB_BOOL | GRB_INT | GRB_DOUBLE | GRB_ENUM | GRB_NUMBER, "requiredFeatures", [f]) => {
            vm.set(o, "#requiredFeatures", *f)?;
            o
        }
        (GRB_INT | GRB_DOUBLE | GRB_NUMBER, "minValue", [v]) => {
            vm.set(o, "#min", *v)?;
            o
        }
        (GRB_INT | GRB_DOUBLE | GRB_NUMBER, "range", [lo, hi]) => {
            vm.set(o, "#min", *lo)?;
            vm.set(o, "#max", *hi)?;
            o
        }
        (GRB_ENUM, "supportedValues", [vals]) => {
            vm.set(o, "#supportedValues", *vals)?;
            o
        }
        (GRB | GRB_BOOL | GRB_INT | GRB_DOUBLE | GRB_ENUM | GRB_NUMBER, "build", []) => game_rule(vm, o)?,
        (GRB | GRB_BOOL | GRB_INT | GRB_DOUBLE | GRB_ENUM | GRB_NUMBER, "buildAndRegister", [ident]) => {
            let rule = game_rule(vm, o)?;
            vm.set(rule, "#id", *ident)?;
            let key = text(vm, *ident)?;
            if !h.owns_id(&key) {
                return Err("foreign game rule".into());
            }
            if h.game.registered.len() >= 4096 {
                return Err("registry limit".into());
            }
            h.game.registered.insert(format!("GAME_RULE/{key}"), rule);
            rule
        }
        (GAME_RULE, "id", []) => {
            let ident = at(vm, o, "#id")?;
            if ident == Null {
                vm.string("")?
            } else {
                vm.string(&text(vm, ident)?)?
            }
        }
        (GAME_RULE, "getIdentifier" | "getIdentifierWithFallback", []) => at(vm, o, "#id")?,
        (GAME_RULE, "getDescriptionId", []) => {
            let ident = at(vm, o, "#id")?;
            let s = if ident == Null { String::new() } else { text(vm, ident)? };
            let path = s.split_once(':').map(|(_, p)| p).unwrap_or(&s);
            vm.string(&format!("gamerule.{path}"))?
        }
        (GAME_RULE, "defaultValue", []) => at(vm, o, "#default")?,
        (GAME_RULE, "category", []) => at(vm, o, "#category")?,
        (GAME_RULE, "gameRuleType", []) => at(vm, o, "#type")?,
        (GAME_RULE, "argument", []) => at(vm, o, "#argumentType")?,
        (GAME_RULE, "valueCodec", []) => at(vm, o, "#codec")?,
        (GAME_RULE, "requiredFeatures", []) => at(vm, o, "#requiredFeatures")?,
        (GAME_RULE, "serialize", [v]) => {
            let __t5 = vm.display(*v)?;
            vm.string(&__t5)?
        },
        (GAME_RULE, "deserialize", [_]) => vm.alloc("com/mojang/serialization/DataResult")?,
        (GAME_RULE, "valueClass", []) => vm.intern("java/lang/Class", "java/lang/Object")?,
        (GAME_RULE, "getCommandResult", [_]) => I(0),
        (GAME_RULE, "callVisitor", [_]) => Void,
        (GAME_RULE_CATEGORY, "<init>", [ident]) => {
            vm.set(o, "#id", *ident)?;
            Void
        }
        (GAME_RULE_CATEGORY, "id" | "getDescriptionId", []) => at(vm, o, "#id")?,
        (GAME_RULE_CATEGORY, "register", [ident]) => {
            let key = text(vm, *ident)?;
            let c = vm.intern(GAME_RULE_CATEGORY, &key)?;
            if vm.obj(c)?.get("#id").is_none() {
                vm.set(c, "#id", *ident)?;
            }
            c
        }
        (GAME_RULE_CATEGORY, "label", []) => vm.named("net/minecraft/network/chat/MutableComponent", "")?,
        (MAP_DECORATION, "<init>", [asset, show, track]) => {
            vm.set(o, "#assetId", *asset)?;
            vm.set(o, "#showOnItemFrame", *show)?;
            vm.set(o, "#trackCount", *track)?;
            Void
        }
        (MAP_DECORATION, "assetId", []) => at(vm, o, "#assetId")?,
        (MAP_DECORATION, "showOnItemFrame", []) => at(vm, o, "#showOnItemFrame")?,
        (MAP_DECORATION, "trackCount", []) => at(vm, o, "#trackCount")?,
        (MODEL_LAYER, "<init>", [model, layer]) => {
            vm.set(o, "#model", *model)?;
            vm.set(o, "#layer", *layer)?;
            Void
        }
        (MODEL_LAYER, "model", []) => at(vm, o, "#model")?,
        (MODEL_LAYER, "layer", []) => at(vm, o, "#layer")?,
        (MODEL_LAYER, "toString", []) => {
            let __t2 = at(vm, o, "#model")?;
            let model = text(vm, __t2)?;
            let __t3 = at(vm, o, "#layer")?;
            let layer = text(vm, __t3)?;
            vm.string(&format!("{model}#{layer}"))?
        }
        ("net/minecraft/world/item/component/Consumables", "defaultDrink" | "defaultFood", []) => {
            let b = vm.alloc(CONSUMABLE_BUILDER)?;
            vm.set(b, "#consumeSeconds", F(1.6))?;
            let anim = vm.intern(ITEM_USE_ANIMATION, "DRINK")?;
            vm.set(b, "#animation", anim)?;
            vm.set(b, "#sound", Null)?;
            vm.set(b, "#hasConsumeParticles", I(1))?;
            let effects = vm.sequence(LIST, &[])?;
            vm.set(b, "#onConsumeEffects", effects)?;
            b
        }
        ("net/minecraft/gizmos/GizmoStyle", "strokeAndFill" | "fill" | "stroke", _) => {
            vm.alloc("net/minecraft/gizmos/GizmoStyle")?
        }
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "get", [pack_type]) => {
            let loader = vm.alloc("net/fabricmc/fabric/api/resource/v1/ResourceLoader")?;
            vm.set(loader, "#packType", *pack_type)?;
            loader
        }
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "registerReloadListener" | "addListenerOrdering" | "addReloaderOrdering", _) => Void,
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getResource", a) => {
            let pack_type = resource_pack_type(vm, o, a);
            let id = resource_id_arg(vm, a)?;
            let path = resource_path(&pack_type, &id);
            let found = h.resources.get(&path).cloned();
            let resource = match found {
                Some(bytes) => Some(resource_object(vm, &id, &bytes)?),
                None => None,
            };
            optional(vm, resource)?
        }
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getResourceOrThrow", a) => {
            let pack_type = resource_pack_type(vm, o, a);
            let id = resource_id_arg(vm, a)?;
            let path = resource_path(&pack_type, &id);
            let Some(bytes) = h.resources.get(&path).cloned() else {
                return Err(vm.exception("java/io/FileNotFoundException"));
            };
            resource_object(vm, &id, &bytes)?
        }
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getResourceAsStream", a) => {
            let pack_type = resource_pack_type(vm, o, a);
            let id = resource_id_arg(vm, a)?;
            let path = resource_path(&pack_type, &id);
            match h.resources.get(&path).cloned() {
                Some(bytes) => resource_stream(vm, &bytes)?,
                None => Null,
            }
        }
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getResourceStack" | "getAllResources", a) => {
            let pack_type = resource_pack_type(vm, o, a);
            let id = resource_id_arg(vm, a)?;
            let path = resource_path(&pack_type, &id);
            let mut resources = Vec::new();
            if let Some(bytes) = h.resources.get(&path).cloned() {
                resources.push(resource_object(vm, &id, &bytes)?);
            }
            vm.sequence("java/util/List", &resources)?
        }
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "listResources", a) => {
            let (pack_type, namespace, path, type_arg) = if a.len() >= 4
                && vm.kind(a[0]).ok() == Some("net/minecraft/server/packs/PackType")
            {
                (text(vm, a[0])?, text(vm, a[1])?, text(vm, a[2])?, Some(a[3]))
            } else if a.len() >= 3 {
                (resource_pack_type(vm, o, a), text(vm, a[0])?, text(vm, a[1])?, Some(a[2]))
            } else if a.len() >= 2 {
                (resource_pack_type(vm, o, a), text(vm, a[0])?, text(vm, a[1])?, None)
            } else {
                (resource_pack_type(vm, o, a), String::new(), String::new(), None)
            };
            resource_list_stream(h, vm, &pack_type, &namespace, &path, type_arg)?
        }
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getModContainer", _) => vm.alloc("java/util/Optional")?,
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getModId", []) => vm.string("")?,
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getPackType", []) => at(vm, o, "#packType")?,
        (RESOURCE, "open" | "getInputStream", []) => {
            let bytes = vm.obj(o)?.bytes.clone();
            resource_stream(vm, &bytes)?
        }
        (RESOURCE, "openAsReader" | "getReader", []) => {
            let bytes = vm.obj(o)?.bytes.clone();
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let reader = vm.alloc("java/io/BufferedReader")?;
            let content = vm.string(&text)?;
            vm.set(reader, "#content", content)?;
            vm.set(reader, "#pos", I(0))?;
            reader
        }
        (RESOURCE, "getLocation" | "getResourceLocation", []) => at(vm, o, "#id")?,
        (RESOURCE, "getPackId" | "sourcePackId", []) => at(vm, o, "#packId")?,
        (RESOURCE, "metadata" | "getMetadata", []) => {
            if let Some(metadata) = vm.obj(o)?.get("#metadata") {
                if metadata != Null {
                    metadata
                } else {
                    resource_metadata_empty(vm)?
                }
            } else {
                resource_metadata_empty(vm)?
            }
        }
        (RESOURCE, "getPack" | "source", []) => {
            let pack_id = vm.obj(o)?.get("#packId").and_then(|v| vm.text(v).ok()).map(str::to_owned).unwrap_or_else(|| "nclr".into());
            resource_pack_object(vm, &pack_id)?
        }
        (RESOURCE, "getKnownPackInfo" | "knownPackInfo", []) => optional(vm, None)?,
        (RESOURCE, "close", []) => Void,
        (RESOURCE_PACK, "getId" | "getName", []) => {
            if let Some(id) = vm.obj(o)?.get("#id") {
                id
            } else {
                vm.string("nclr")?
            }
        }
        (RESOURCE_PACK, "getMetadataSection", a) => {
            let section_type = a.first().copied().unwrap_or(Null);
            let name = if section_type == Null {
                String::new()
            } else {
                metadata_section_name(vm, section_type)
            };
            let section = h.resources.get("pack.mcmeta").and_then(|bytes| {
                serde_json::from_slice::<serde_json::Value>(bytes)
                    .ok()
                    .and_then(|json| json.get(&name).cloned())
            });
            let value = match section {
                Some(value) => {
                    metadata_section_for_type(h, vm, section_type, &name, &value)?
                }
                None => None,
            };
            optional(vm, value)?
        }
        (RESOURCE_PACK, "listResources", a) => {
            let (pack_type, namespace, path, type_arg) = if a.len() >= 4 {
                (
                    text(vm, a[0])?,
                    text(vm, a[1])?,
                    text(vm, a[2])?,
                    Some(a[3]),
                )
            } else if a.len() == 3 {
                (
                    resource_pack_type(vm, o, a),
                    text(vm, a[0])?,
                    text(vm, a[1])?,
                    Some(a[2]),
                )
            } else if a.len() == 2 {
                (
                    resource_pack_type(vm, o, a),
                    text(vm, a[0])?,
                    text(vm, a[1])?,
                    None,
                )
            } else {
                (resource_pack_type(vm, o, a), String::new(), String::new(), None)
            };
            resource_list_stream(h, vm, &pack_type, &namespace, &path, type_arg)?
        }
        (RESOURCE_PACK, "getResource", a) => {
            let (pack_type, id) = if a.len() >= 2 {
                (text(vm, a[0])?, text(vm, a[1])?)
            } else if a.len() == 1 {
                (resource_pack_type(vm, o, a), text(vm, a[0])?)
            } else {
                (resource_pack_type(vm, o, a), String::new())
            };
            let path = resource_path(&pack_type, &id);
            let resource = match h.resources.get(&path).cloned() {
                Some(bytes) => Some(resource_object(vm, &id, &bytes)?),
                None => None,
            };
            optional(vm, resource)?
        }
        (RESOURCE_PACK, "getNamespaces", []) => {
            let names = resource_manager_namespaces(h);
            let mut values = Vec::new();
            for name in names {
                values.push(vm.string(&name)?);
            }
            vm.sequence("java/util/HashSet", &values)?
        }
        (RESOURCE_PACK, "close", []) => Void,
        (RESOURCE_METADATA, "fromJsonStream" | "create" | "fromInputStream", [stream]) => {
            let bytes = read_stream_bytes(vm, h, *stream)?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let metadata = vm.alloc(RESOURCE_METADATA)?;
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(obj) = json.as_object() {
                    for (key, value) in obj {
                        let stored = metadata_section_value(vm, key, value)?;
                        vm.set(metadata, &format!("#section/{key}"), stored)?;
                        let raw = vm.string(&value.to_string())?;
                        vm.set(metadata, &format!("#raw/{key}"), raw)?;
                    }
                }
            }
            metadata
        }
        (RESOURCE_METADATA, "getSection" | "decode" | "readSection", [section_type]) => {
            let name = metadata_section_name(vm, *section_type);
            let raw = vm.obj(o)?.get(&format!("#raw/{name}"));
            if let Some(raw) = raw.filter(|value| *value != Null) {
                let text = vm.text(raw)?.to_owned();
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                    let value = metadata_section_for_type(h, vm, *section_type, &name, &json)?;
                    optional(vm, value)?
                } else {
                    optional(vm, None)?
                }
            } else {
                let value = vm.obj(o)?.get(&format!("#section/{name}"));
                optional(vm, value)?
            }
        }
        (RESOURCE_METADATA, "copySections" | "copy", [sections]) => {
            metadata_copy_sections(vm, o, *sections)?
        }
        (RESOURCE_METADATA_BUILDER, "<init>", _) => Void,
        (RESOURCE_METADATA_BUILDER, "put", [section_type, value]) => {
            let name = metadata_section_name(vm, *section_type);
            vm.set(o, &format!("#section/{name}"), *value)?;
            o
        }
        (RESOURCE_METADATA_BUILDER, "build", []) => {
            let fields = vm.obj(o)?.fields.clone();
            let mut count = 0;
            let metadata = vm.alloc(RESOURCE_METADATA)?;
            for (key, value) in fields {
                if key.starts_with("#section/") {
                    vm.set(metadata, &key, value)?;
                    count += 1;
                }
            }
            if count == 0 {
                resource_metadata_empty(vm)?
            } else {
                metadata
            }
        }
        (PACK_METADATA_SECTION, "<init>", [description, I(format), supported]) => {
            vm.set(o, "#description", *description)?;
            vm.set(o, "#packFormat", I(*format))?;
            vm.set(o, "#supportedFormats", *supported)?;
            Void
        }
        (PACK_METADATA_SECTION, "description", []) => at(vm, o, "#description")?,
        (PACK_METADATA_SECTION, "packFormat", []) => at(vm, o, "#packFormat")?,
        (PACK_METADATA_SECTION, "supportedFormats", []) => {
            if let Some(supported) = vm.obj(o)?.get("#supportedFormats") {
                supported
            } else {
                vm.alloc("java/util/Optional")?
            }
        }
        (METADATA_SECTION_TYPE, "<init>", [name, codec]) => {
            vm.set(o, "#name", *name)?;
            vm.set(o, "#codec", *codec)?;
            Void
        }
        (METADATA_SECTION_TYPE, "name" | "getName", []) => {
            if let Some(name) = vm.obj(o)?.get("#name") {
                name
            } else {
                vm.string(&text(vm, o)?)?
            }
        }
        (METADATA_SECTION_TYPE, "codec" | "getCodec", []) => {
            if let Some(codec) = vm.obj(o)?.get("#codec") {
                codec
            } else {
                vm.intern(CODEC, "METADATA_SECTION")?
            }
        }
        (RESOURCE_MANAGER | RESOURCE_PROVIDER | RESOURCE_FACTORY, "fromMap", [map]) => {
            let provider = vm.alloc(c)?;
            vm.set(provider, "#map", *map)?;
            provider
        }
        (RESOURCE_MANAGER_EMPTY, "getResource", [_]) => optional(vm, None)?,
        (RESOURCE_MANAGER_EMPTY, "getResourceOrThrow" | "open" | "openAsReader", [_]) => {
            return Err(vm.exception("java/io/FileNotFoundException"));
        }
        (RESOURCE_MANAGER_EMPTY, "getAllNamespaces" | "getNamespaces", []) => {
            vm.sequence("java/util/HashSet", &[])?
        }
        (RESOURCE_MANAGER_EMPTY, "getAllResources" | "getResourceStack", [_]) => {
            vm.sequence("java/util/List", &[])?
        }
        (RESOURCE_MANAGER_EMPTY, "findResources" | "listResources" | "findAllResources" | "listResourceStacks", [_, _]) => {
            vm.sequence("java/util/HashMap", &[])?
        }
        (RESOURCE_MANAGER_EMPTY, "streamResourcePacks", []) => {
            vm.sequence("java/util/stream/Stream", &[])?
        }
        (RESOURCE_MANAGER | RESOURCE_PROVIDER | RESOURCE_FACTORY, "getResource", [id]) => {
            if vm.obj(o)?.get("#empty").is_some() {
                return Ok(Some(optional(vm, None)?));
            }
            let id = text(vm, *id)?;
            let resource = match resource_bytes_for(h, &id) {
                Some(bytes) => Some(resource_object(vm, &id, &bytes)?),
                None => None,
            };
            optional(vm, resource)?
        }
        (RESOURCE_MANAGER | RESOURCE_PROVIDER | RESOURCE_FACTORY, "getResourceOrThrow", [id]) => {
            if vm.obj(o)?.get("#empty").is_some() {
                return Err(vm.exception("java/io/FileNotFoundException"));
            }
            let id = text(vm, *id)?;
            let Some(bytes) = resource_bytes_for(h, &id) else {
                return Err(vm.exception("java/io/FileNotFoundException"));
            };
            resource_object(vm, &id, &bytes)?
        }
        (RESOURCE_MANAGER | RESOURCE_PROVIDER | RESOURCE_FACTORY, "open", [id]) => {
            if vm.obj(o)?.get("#empty").is_some() {
                return Err(vm.exception("java/io/FileNotFoundException"));
            }
            let id = text(vm, *id)?;
            let Some(bytes) = resource_bytes_for(h, &id) else {
                return Err(vm.exception("java/io/FileNotFoundException"));
            };
            resource_stream(vm, &bytes)?
        }
        (RESOURCE_MANAGER | RESOURCE_PROVIDER | RESOURCE_FACTORY, "openAsReader", [id]) => {
            if vm.obj(o)?.get("#empty").is_some() {
                return Err(vm.exception("java/io/FileNotFoundException"));
            }
            let id = text(vm, *id)?;
            let Some(bytes) = resource_bytes_for(h, &id) else {
                return Err(vm.exception("java/io/FileNotFoundException"));
            };
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let reader = vm.alloc("java/io/BufferedReader")?;
            let content = vm.string(&text)?;
            vm.set(reader, "#content", content)?;
            vm.set(reader, "#pos", I(0))?;
            reader
        }
        (RESOURCE_MANAGER, "getAllNamespaces" | "getNamespaces", []) => {
            let names = resource_manager_namespaces(h);
            let mut values = Vec::new();
            for name in names {
                values.push(vm.string(&name)?);
            }
            vm.sequence("java/util/HashSet", &values)?
        }
        (RESOURCE_MANAGER, "getAllResources" | "getResourceStack", [id]) => {
            let id = text(vm, *id)?;
            let mut resources = Vec::new();
            if let Some(bytes) = resource_bytes_for(h, &id) {
                resources.push(resource_object(vm, &id, &bytes)?);
            }
            vm.sequence("java/util/List", &resources)?
        }
        (RESOURCE_MANAGER, "findResources" | "listResources", [starting_path, predicate]) => {
            let starting_path = text(vm, *starting_path)?;
            resource_manager_find(h, vm, &starting_path, *predicate, false)?
        }
        (RESOURCE_MANAGER, "findAllResources" | "listResourceStacks", [starting_path, predicate]) => {
            let starting_path = text(vm, *starting_path)?;
            resource_manager_find(h, vm, &starting_path, *predicate, true)?
        }
        (RESOURCE_MANAGER, "streamResourcePacks", []) => {
            let pack = resource_pack_object(vm, "nclr")?;
            vm.sequence("java/util/stream/Stream", &[pack])?
        }
        (STAT_FORMATTER, "format", [I(v)]) => vm.string(&v.to_string())?,
        (STAT_TYPE, "get", _) => vm.alloc("net/minecraft/stats/Stat")?,
        ("net/minecraft/stats/Stat", "format", [I(v)]) => vm.string(&v.to_string())?,
        ("net/minecraft/server/packs/repository/PackSource", "create", _) => {
            vm.alloc("net/minecraft/server/packs/repository/PackSource")?
        }
        ("net/minecraft/server/packs/PackSelectionConfig", "<init>", _) => Void,
        ("com/geckolib/constant/dataticket/DataTicket", "create", [_, _]) => {
            vm.alloc("com/geckolib/constant/dataticket/DataTicket")?
        }
        ("com/geckolib/animation/RawAnimation", "begin", []) => {
            vm.alloc("com/geckolib/animation/RawAnimation")?
        }
        ("com/geckolib/animation/RawAnimation", _, _)
            if m.desc.ends_with(")Lcom/geckolib/animation/RawAnimation;") =>
        {
            o
        }
        ("net/minecraft/network/syncher/SynchedEntityData", "defineId", [_, _]) => {
            vm.alloc("net/minecraft/network/syncher/EntityDataAccessor")?
        }
        (MTH, "ceil", [D(v)]) => I(v.ceil() as i32),
        (MTH, "floor", [D(v)]) => I(v.floor() as i32),
        (MTH, "round", [D(v)]) => I((v + 0.5).floor() as i32),
        (MTH, "sqrt", [D(v)]) => D(v.sqrt()),
        (MTH, "sin", [D(v)]) => D(v.sin()),
        (MTH, "cos", [D(v)]) => D(v.cos()),
        (MTH, "abs", [F(v)]) => F(v.abs()),
        (MTH, "abs", [D(v)]) => D(v.abs()),
        (MTH, "abs", [I(v)]) => I(v.abs()),
        (MTH, "min", [F(a), F(b)]) => F(a.min(*b)),
        (MTH, "min", [D(a), D(b)]) => D(a.min(*b)),
        (MTH, "min", [I(a), I(b)]) => I(*a.min(b)),
        (MTH, "max", [F(a), F(b)]) => F(a.max(*b)),
        (MTH, "max", [D(a), D(b)]) => D(a.max(*b)),
        (MTH, "max", [I(a), I(b)]) => I(*a.max(b)),
        (MTH, "clamp", [F(v), F(lo), F(hi)]) => F(v.clamp(*lo, *hi)),
        (MTH, "clamp", [D(v), D(lo), D(hi)]) => D(v.clamp(*lo, *hi)),
        (MTH, "clamp", [I(v), I(lo), I(hi)]) => I((*v).clamp(*lo, *hi)),
        (MTH, "lerp", [F(delta), F(a), F(b)]) => F(a + delta * (b - a)),
        (MTH, "lerp", [D(delta), D(a), D(b)]) => D(a + delta * (b - a)),
        (MTH, "square", [F(v)]) => F(v * v),
        (MTH, "square", [D(v)]) => D(v * v),
        (MTH, "frac", [F(v)]) => F(v - v.floor()),
        (MTH, "frac", [D(v)]) => D(v - v.floor()),
        (MTH, "wrapDegrees", [F(v)]) => F(((v + 180.0).rem_euclid(360.0)) - 180.0),
        (MTH, "wrapDegrees", [D(v)]) => D(((v + 180.0).rem_euclid(360.0)) - 180.0),
        (MTH, "hsvToRgb", [F(h), F(s), F(v)]) => {
            let (h, s, v) = (*h, *s, *v);
            let i = (h * 6.0).floor() as i32;
            let f = h * 6.0 - i as f32;
            let p = v * (1.0 - s);
            let q = v * (1.0 - f * s);
            let t = v * (1.0 - (1.0 - f) * s);
            let (r, g, b) = match i.rem_euclid(6) {
                0 => (v, t, p),
                1 => (q, v, p),
                2 => (p, v, t),
                3 => (p, q, v),
                4 => (t, p, v),
                _ => (v, p, q),
            };
            I(((r * 255.0) as i32) << 16 | ((g * 255.0) as i32) << 8 | ((b * 255.0) as i32))
        }
        (VEC3, "<init>", [D(x), D(y), D(z)]) => {
            vm.set(o, "x", D(*x))?;
            vm.set(o, "y", D(*y))?;
            vm.set(o, "z", D(*z))?;
            Void
        }
        (VEC3, "x" | "y" | "z", []) => {
            let key = match n {
                "x" => "x",
                "y" => "y",
                _ => "z",
            };
            vm.obj(o)?.get(key).unwrap_or(D(0.0))
        }
        (VEC3, "add" | "subtract", [other]) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            let (ox, oy, oz) = vec3_coords(vm, *other)?;
            if n == "add" {
                vec3(vm, x + ox, y + oy, z + oz)?
            } else {
                vec3(vm, x - ox, y - oy, z - oz)?
            }
        }
        (VEC3, "add" | "subtract", [D(dx), D(dy), D(dz)]) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            if n == "add" {
                vec3(vm, x + dx, y + dy, z + dz)?
            } else {
                vec3(vm, x - dx, y - dy, z - dz)?
            }
        }
        (VEC3, "scale" | "multiply", [D(k)]) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            vec3(vm, x * k, y * k, z * k)?
        }
        (VEC3, "length", []) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            D((x * x + y * y + z * z).sqrt())
        }
        (VEC3, "lengthSqr", []) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            D(x * x + y * y + z * z)
        }
        (VEC3, "distanceTo" | "distanceToSqr", [other]) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            let (ox, oy, oz) = vec3_coords(vm, *other)?;
            let d = (x - ox).powi(2) + (y - oy).powi(2) + (z - oz).powi(2);
            if n == "distanceTo" { D(d.sqrt()) } else { D(d) }
        }
        (VEC3, "normalize", []) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            let len = (x * x + y * y + z * z).sqrt();
            if len < 1.0e-4 { vec3(vm, 0.0, 0.0, 0.0)? } else { vec3(vm, x / len, y / len, z / len)? }
        }
        (VEC3, "dot", [other]) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            let (ox, oy, oz) = vec3_coords(vm, *other)?;
            D(x * ox + y * oy + z * oz)
        }
        (VEC3, "cross", [other]) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            let (ox, oy, oz) = vec3_coords(vm, *other)?;
            vec3(vm, y * oz - z * oy, z * ox - x * oz, x * oy - y * ox)?
        }
        (VEC3, "lerp", [other, D(delta)]) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            let (ox, oy, oz) = vec3_coords(vm, *other)?;
            vec3(vm, x + delta * (ox - x), y + delta * (oy - y), z + delta * (oz - z))?
        }
        (VEC3, "equals", [other]) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            let (ox, oy, oz) = vec3_coords(vm, *other)?;
            I((x == ox && y == oy && z == oz) as i32)
        }
        (VEC3, "toString", []) => {
            let (x, y, z) = vec3_coords(vm, o)?;
            vm.string(&format!("({x}, {y}, {z})"))?
        }
        (BLOCK_POS, "<init>", [I(x), I(y), I(z)]) => {
            vm.set(o, "x", I(*x))?;
            vm.set(o, "y", I(*y))?;
            vm.set(o, "z", I(*z))?;
            Void
        }
        (BLOCK_POS, "<init>", [D(x), D(y), D(z)]) => {
            vm.set(o, "x", I(x.floor() as i32))?;
            vm.set(o, "y", I(y.floor() as i32))?;
            vm.set(o, "z", I(z.floor() as i32))?;
            Void
        }
        (BLOCK_POS | VEC3I, "getX" | "getY" | "getZ", []) => {
            let key = match n {
                "getX" => "x",
                "getY" => "y",
                _ => "z",
            };
            vm.obj(o)?.get(key).unwrap_or(I(0))
        }
        (BLOCK_POS | VEC3I, "offset", [I(dx), I(dy), I(dz)]) => {
            let (x, y, z) = pos_coords(vm, o)?;
            block_pos(vm, x + dx, y + dy, z + dz)?
        }
        (BLOCK_POS | VEC3I, "offset", [other]) => {
            let (x, y, z) = pos_coords(vm, o)?;
            let (dx, dy, dz) = pos_coords(vm, *other)?;
            block_pos(vm, x + dx, y + dy, z + dz)?
        }
        (BLOCK_POS | VEC3I, "subtract", [other]) => {
            let (x, y, z) = pos_coords(vm, o)?;
            let (dx, dy, dz) = pos_coords(vm, *other)?;
            block_pos(vm, x - dx, y - dy, z - dz)?
        }
        (BLOCK_POS | VEC3I, "multiply", [I(k)]) => {
            let (x, y, z) = pos_coords(vm, o)?;
            block_pos(vm, x * k, y * k, z * k)?
        }
        (BLOCK_POS | VEC3I, "above" | "below" | "north" | "south" | "east" | "west", []) => {
            let (x, y, z) = pos_coords(vm, o)?;
            let (dx, dy, dz) = match n {
                "above" => (0, 1, 0),
                "below" => (0, -1, 0),
                "north" => (0, 0, -1),
                "south" => (0, 0, 1),
                "east" => (1, 0, 0),
                _ => (-1, 0, 0),
            };
            block_pos(vm, x + dx, y + dy, z + dz)?
        }
        (BLOCK_POS | VEC3I, "above" | "below" | "north" | "south" | "east" | "west", [I(k)]) => {
            let (x, y, z) = pos_coords(vm, o)?;
            let (dx, dy, dz) = match n {
                "above" => (0, 1, 0),
                "below" => (0, -1, 0),
                "north" => (0, 0, -1),
                "south" => (0, 0, 1),
                "east" => (1, 0, 0),
                _ => (-1, 0, 0),
            };
            block_pos(vm, x + dx * k, y + dy * k, z + dz * k)?
        }
        (BLOCK_POS | VEC3I, "relative", [dir]) => {
            let (x, y, z) = pos_coords(vm, o)?;
            let (dx, dy, dz) = direction_delta(vm, *dir)?;
            block_pos(vm, x + dx, y + dy, z + dz)?
        }
        (BLOCK_POS | VEC3I, "relative", [dir, I(k)]) => {
            let (x, y, z) = pos_coords(vm, o)?;
            let (dx, dy, dz) = direction_delta(vm, *dir)?;
            block_pos(vm, x + dx * k, y + dy * k, z + dz * k)?
        }
        (BLOCK_POS | VEC3I, "atY", [I(y)]) => {
            let (x, _, z) = pos_coords(vm, o)?;
            block_pos(vm, x, *y, z)?
        }
        (BLOCK_POS | VEC3I, "immutable", []) => o,
        (BLOCK_POS | VEC3I, "mutable", []) => {
            let (x, y, z) = pos_coords(vm, o)?;
            block_pos(vm, x, y, z)?
        }
        (BLOCK_POS | VEC3I, "asLong", []) => {
            let (x, y, z) = pos_coords(vm, o)?;
            J(((x as i64 & 0x3ffffff) << 38) | ((z as i64 & 0x3ffffff) << 12) | (y as i64 & 0xfff))
        }
        (BLOCK_POS, "containing", [D(x), D(y), D(z)]) => {
            block_pos(vm, x.floor() as i32, y.floor() as i32, z.floor() as i32)?
        }
        (BLOCK_POS, "of", [J(packed)]) => {
            let x = ((*packed >> 38) as i32) << 6 >> 6;
            let y = (*packed & 0xfff) as i32;
            let z = ((*packed << 26) >> 38) as i32;
            block_pos(vm, x, y, z)?
        }
        (BLOCK_POS, "asLong", [I(x), I(y), I(z)]) => {
            J(((*x as i64 & 0x3ffffff) << 38) | ((*z as i64 & 0x3ffffff) << 12) | (*y as i64 & 0xfff))
        }
        (BLOCK_POS, "min", [a, b]) => {
            let (ax, ay, az) = pos_coords(vm, *a)?;
            let (bx, by, bz) = pos_coords(vm, *b)?;
            block_pos(vm, ax.min(bx), ay.min(by), az.min(bz))?
        }
        (BLOCK_POS, "max", [a, b]) => {
            let (ax, ay, az) = pos_coords(vm, *a)?;
            let (bx, by, bz) = pos_coords(vm, *b)?;
            block_pos(vm, ax.max(bx), ay.max(by), az.max(bz))?
        }
        ("net/minecraft/util/valueproviders/UniformInt", "of", [I(min), I(max)]) => {
            let v = vm.alloc("net/minecraft/util/valueproviders/UniformInt")?;
            vm.set(v, "#min", I(*min))?;
            vm.set(v, "#max", I(*max))?;
            v
        }
        ("net/minecraft/util/valueproviders/UniformInt", "<init>", [I(min), I(max)]) => {
            vm.set(o, "#min", I(*min))?;
            vm.set(o, "#max", I(*max))?;
            Void
        }
        ("net/minecraft/util/valueproviders/UniformInt", "minInclusive" | "min", []) => at(vm, o, "#min")?,
        ("net/minecraft/util/valueproviders/UniformInt", "maxInclusive" | "max", []) => at(vm, o, "#max")?,
        ("net/minecraft/util/valueproviders/UniformInt", "sample", [_]) => at(vm, o, "#min")?,
        ("net/minecraft/util/valueproviders/UniformFloat", "of", [F(min), F(max)]) => {
            let v = vm.alloc("net/minecraft/util/valueproviders/UniformFloat")?;
            vm.set(v, "#min", F(*min))?;
            vm.set(v, "#max", F(*max))?;
            v
        }
        ("net/minecraft/util/valueproviders/ConstantInt", "of", [I(value)]) => {
            let v = vm.alloc("net/minecraft/util/valueproviders/ConstantInt")?;
            vm.set(v, "#min", I(*value))?;
            vm.set(v, "#max", I(*value))?;
            v
        }
        ("net/minecraft/util/valueproviders/ConstantFloat", "of", [F(value)]) => {
            let v = vm.alloc("net/minecraft/util/valueproviders/ConstantFloat")?;
            vm.set(v, "#min", F(*value))?;
            vm.set(v, "#max", F(*value))?;
            v
        }
        ("net/minecraft/world/phys/shapes/Shapes", "box" | "or" | "join" | "create" | "rotate" | "rotateAll", _) => {
            vm.alloc("net/minecraft/world/phys/shapes/VoxelShape")?
        }
        ("net/minecraft/world/phys/shapes/Shapes", "block" | "empty", []) => {
            let shape = vm.alloc("net/minecraft/world/phys/shapes/VoxelShape")?;
            if n == "empty" {
                vm.set(shape, "#empty", I(1))?;
            }
            shape
        }
        ("net/minecraft/world/phys/shapes/VoxelShape", "isEmpty", []) => {
            vm.obj(o)?.get("#empty").unwrap_or(I(0))
        }
        ("net/minecraft/world/phys/shapes/VoxelShape", "move" | "optimize" | "simplify", _) => o,
        (SOUND_TYPE, "<init>", [F(volume), F(pitch), break_sound, step_sound, place_sound, hit_sound, fall_sound]) => {
            vm.set(o, "#volume", F(*volume))?;
            vm.set(o, "#pitch", F(*pitch))?;
            vm.set(o, "#breakSound", *break_sound)?;
            vm.set(o, "#stepSound", *step_sound)?;
            vm.set(o, "#placeSound", *place_sound)?;
            vm.set(o, "#hitSound", *hit_sound)?;
            vm.set(o, "#fallSound", *fall_sound)?;
            Void
        }
        (SOUND_TYPE, "getBreakSound" | "getStepSound" | "getPlaceSound" | "getHitSound" | "getFallSound", []) => {
            let key = match n {
                "getBreakSound" => "#breakSound",
                "getStepSound" => "#stepSound",
                "getPlaceSound" => "#placeSound",
                "getHitSound" => "#hitSound",
                _ => "#fallSound",
            };
            if let Some(v) = vm.obj(o)?.get(key) {
                v
            } else {
                let id = vm.intern(ID, "minecraft:block.stone")?;
                sound_event(vm, id, None)?
            }
        }
        (SOUND_TYPE, "getVolume", []) => vm.obj(o)?.get("#volume").unwrap_or(F(1.0)),
        (SOUND_TYPE, "getPitch", []) => vm.obj(o)?.get("#pitch").unwrap_or(F(1.0)),
        (SOUND_EVENT, "<init>", [location, range]) => {
            vm.set(o, "#location", *location)?;
            vm.set(o, "#fixedRange", *range)?;
            Void
        }
        (SOUND_EVENT, "createVariableRangeEvent", [location]) => sound_event(vm, *location, None)?,
        (SOUND_EVENT, "createFixedRangeEvent", [location, F(range)]) => sound_event(vm, *location, Some(*range))?,
        (SOUND_EVENT, "getRange", [F(default)]) => {
            let opt = at(vm, o, "#fixedRange")?;
            if let Some(v) = vm.obj(opt)?.get("#some") {
                v
            } else {
                F(*default)
            }
        }
        (SOUND_EVENT, "location", []) => at(vm, o, "#location")?,
        (SOUND_EVENT, "fixedRange", []) => at(vm, o, "#fixedRange")?,
        (SOUND_EVENT, "toString", []) => {
            let __t4 = text(vm, o)?;
            vm.string(&__t4)?
        },
        (BUCKET, "<init>", [fluid, props]) => {
            vm.set(o, "#fluid", *fluid)?;
            vm.set(o, "#props", *props)?;
            Void
        }
        (BUCKET, "getContent", []) => at(vm, o, "#fluid")?,
        (BUCKET, "getFluidContext", []) => vm.intern(CLIP_FLUID, "NONE")?,
        (BUCKET, "getEmptySuccessItem", [stack, _]) => *stack,
        (BUCKET, "emptyContents", _) => I(0),
        (BUCKET, "playEmptySound" | "checkExtraContent", _) => Void,
        (SPAWN_EGG, "<init>", [props]) => {
            vm.set(o, "#props", *props)?;
            Void
        }
        (MAP_ITEM, "<init>", [props]) => {
            vm.set(o, "#props", *props)?;
            Void
        }
        (BOAT_ITEM, "<init>", [ty, props]) => {
            vm.set(o, "#entityType", *ty)?;
            vm.set(o, "#props", *props)?;
            Void
        }
        (STANDING_WALL, "<init>", [standing, wall, ..]) => {
            vm.set(o, "#block", *standing)?;
            vm.set(o, "#wallBlock", *wall)?;
            if let Some(props) = a.last() {
                vm.set(o, "#props", *props)?;
            }
            Void
        }
        (HANGING_SIGN_ITEM, "<init>", [ceiling, wall, props]) => {
            vm.set(o, "#block", *ceiling)?;
            vm.set(o, "#wallBlock", *wall)?;
            vm.set(o, "#props", *props)?;
            Void
        }
        (BLOCK_ITEM, "<init>", [block, props]) => {
            vm.set(o, "#block", *block)?;
            vm.set(o, "#props", *props)?;
            Void
        }
        (FABRIC_ATTRIBUTES, "register", [_, _]) => Void,
        (ATTRIBUTE_BUILDER, "<init>", []) => {
            let __t6 = vm.sequence(LIST, &[])?;
            vm.set(o, "#attributes", __t6)?;
            Void
        }
        (ATTRIBUTE_BUILDER, "add", [attr]) => {
            let list = at(vm, o, "#attributes")?;
            let entry = vm.sequence("java/util/Map$Entry", &[*attr, D(0.0)])?;
            vm.obj_mut(list)?.elements.push(entry);
            o
        }
        (ATTRIBUTE_BUILDER, "add", [attr, D(value)]) => {
            let list = at(vm, o, "#attributes")?;
            let entry = vm.sequence("java/util/Map$Entry", &[*attr, D(*value)])?;
            vm.obj_mut(list)?.elements.push(entry);
            o
        }
        (ATTRIBUTE_BUILDER, "build", []) => {
            let s = vm.alloc(ATTRIBUTE_SUPPLIER)?;
            let __t5 = at(vm, o, "#attributes")?;
            vm.set(s, "#attributes", __t5)?;
            s
        }
        (ATTRIBUTE_SUPPLIER, "getValue" | "getBaseValue", [attr]) => {
            let list = at(vm, o, "#attributes")?;
            let mut found = D(0.0);
            for entry in vm.obj(list)?.elements.clone() {
                let pair = vm.obj(entry)?.elements.clone();
                if pair.len() == 2 && pair[0] == *attr {
                    found = pair[1];
                    break;
                }
            }
            found
        }
        (ATTRIBUTE_SUPPLIER, "hasAttribute", [attr]) => {
            let list = at(vm, o, "#attributes")?;
            let mut has = false;
            for entry in vm.obj(list)?.elements.clone() {
                let pair = vm.obj(entry)?.elements.clone();
                if pair.len() == 2 && pair[0] == *attr {
                    has = true;
                    break;
                }
            }
            I(has as i32)
        }
        (ATTRIBUTE_SUPPLIER, "hasModifier", _) => I(0),
        (ATTRIBUTE_SUPPLIER, "createInstance", _) => Null,
        (_, "createAttributes" | "createMobAttributes" | "createMonsterAttributes" | "createLivingAttributes", [])
            if c.starts_with("net/minecraft/world/entity/") =>
        {
            let b = vm.alloc(ATTRIBUTE_BUILDER)?;
            let list = vm.sequence(LIST, &[])?;
            vm.set(b, "#attributes", list)?;
            b
        }
        (PATHFINDER | MONSTER | MOB | GOLEM | LIVING, "createMobAttributes" | "createMonsterAttributes" | "createLivingAttributes", []) => {
            let b = vm.alloc(ATTRIBUTE_BUILDER)?;
            let __t7 = vm.sequence(LIST, &[])?;
            vm.set(b, "#attributes", __t7)?;
            b
        }
        (SPAWN_PLACEMENTS, "register", _) => Void,
        (SPAWN_PLACEMENTS, "getPlacementType", _) => vm.intern(SPAWN_PLACEMENT_TYPE, "ON_GROUND")?,
        (SPAWN_PLACEMENTS, "getHeightmapType", _) => vm.intern(HEIGHTMAP_TYPES, "MOTION_BLOCKING_NO_LEAVES")?,
        (SPAWN_PLACEMENTS, "isSpawnPositionOk" | "checkSpawnRules", _) => I(1),
        (SPAWN_PLACEMENT_TYPE, "isSpawnPositionOk", _) => I(1),
        (SPAWN_PLACEMENT_TYPE, "adjustSpawnPosition", [_, pos]) => *pos,
        (HEIGHTMAP_TYPES, "getSerializationKey" | "getSerializedName", []) => vm.string(&text(vm, o)?)?,
        (HEIGHTMAP_TYPES, "sendToClient" | "keepAfterWorldgen", []) => I(1),
        (HEIGHTMAP_TYPES, "isOpaque", []) => I(0),
        (HEIGHTMAP_TYPES, "values", []) => enum_values(vm, HEIGHTMAP_TYPES, &["WORLD_SURFACE_WG", "WORLD_SURFACE", "OCEAN_FLOOR_WG", "OCEAN_FLOOR", "MOTION_BLOCKING", "MOTION_BLOCKING_NO_LEAVES"])?,
        (HEIGHTMAP_TYPES, "valueOf", [name]) => {
            let __t6 = text(vm, *name)?;
            vm.intern(HEIGHTMAP_TYPES, &__t6)?
        },
        (PARTICLE_REGISTRY, "getInstance", []) => vm.intern(PARTICLE_REGISTRY, "instance")?,
        (PARTICLE_REGISTRY, "register", [_, _]) => Void,
        (FABRIC_PARTICLES, "simple", []) => {
            let p = vm.alloc(SIMPLE_PARTICLE)?;
            vm.set(p, "#overrideLimiter", I(0))?;
            let __t8 = vm.intern(MAP_CODEC, "SIMPLE_PARTICLE")?;
            vm.set(p, "#codec", __t8)?;
            let __t9 = vm.intern(STREAM_CODEC, "SIMPLE_PARTICLE")?;
            vm.set(p, "#streamCodec", __t9)?;
            p
        }
        (FABRIC_PARTICLES, "simple", [I(flag)]) => {
            let p = vm.alloc(SIMPLE_PARTICLE)?;
            vm.set(p, "#overrideLimiter", I(*flag))?;
            let __t10 = vm.intern(MAP_CODEC, "SIMPLE_PARTICLE")?;
            vm.set(p, "#codec", __t10)?;
            let __t11 = vm.intern(STREAM_CODEC, "SIMPLE_PARTICLE")?;
            vm.set(p, "#streamCodec", __t11)?;
            p
        }
        (FABRIC_PARTICLES, "complex", args) => {
            let p = vm.alloc(PARTICLE_TYPE)?;
            let flag = args.first().and_then(|v| v.int().ok()).unwrap_or(0);
            vm.set(p, "#overrideLimiter", I(flag))?;
            let __t12 = vm.intern(MAP_CODEC, "COMPLEX_PARTICLE")?;
            vm.set(p, "#codec", __t12)?;
            let __t13 = vm.intern(STREAM_CODEC, "COMPLEX_PARTICLE")?;
            vm.set(p, "#streamCodec", __t13)?;
            p
        }
        (SIMPLE_PARTICLE, "<init>", [I(flag)]) => {
            vm.set(o, "#overrideLimiter", I(*flag))?;
            let __t14 = vm.intern(MAP_CODEC, "SIMPLE_PARTICLE")?;
            vm.set(o, "#codec", __t14)?;
            let __t15 = vm.intern(STREAM_CODEC, "SIMPLE_PARTICLE")?;
            vm.set(o, "#streamCodec", __t15)?;
            Void
        }
        (SIMPLE_PARTICLE, "getType", []) => o,
        (SIMPLE_PARTICLE | PARTICLE_TYPE, "codec", []) => {
            if let Some(codec) = vm.obj(o)?.get("#codec") {
                codec
            } else {
                vm.intern(MAP_CODEC, "PARTICLE_TYPE")?
            }
        }
        (SIMPLE_PARTICLE | PARTICLE_TYPE, "streamCodec", []) => {
            if let Some(codec) = vm.obj(o)?.get("#streamCodec") {
                codec
            } else {
                vm.intern(STREAM_CODEC, "PARTICLE_TYPE")?
            }
        }
        (PARTICLE_TYPE, "getOverrideLimiter", []) => vm.obj(o)?.get("#overrideLimiter").unwrap_or(I(0)),
        (MODEL_LAYER_REGISTRY, "registerModelLayer" | "registerArmorModelLayers", _) => Void,
        (ENTITY_RENDERERS | ENTITY_RENDERER_REGISTRY, "register", _) => Void,
        (BLOCK_ENTITY_RENDERER_REGISTRY, "register", _) => Void,
        (FLAMMABLE, "getDefaultInstance", []) => vm.intern(FLAMMABLE, "default")?,
        (FLAMMABLE, "getInstance", [_]) => vm.intern(FLAMMABLE, "default")?,
        (FLAMMABLE, "add", [target, I(burn), I(spread), ..]) => {
            let key = flammable_key(vm, *target)?;
            vm.set(o, &format!("#burn/{key}"), I(*burn))?;
            vm.set(o, &format!("#spread/{key}"), I(*spread))?;
            Void
        }
        (FLAMMABLE, "remove", [target]) => {
            let key = flammable_key(vm, *target)?;
            vm.obj_mut(o)?.fields.remove(&format!("#burn/{key}"));
            vm.obj_mut(o)?.fields.remove(&format!("#spread/{key}"));
            Void
        }
        (FLAMMABLE, "get", [target]) => match flammable_lookup(vm, o, *target)? {
            Some((burn, spread)) => {
                let entry = vm.alloc(FLAMMABLE_ENTRY)?;
                vm.set(entry, "#burn", I(burn))?;
                vm.set(entry, "#spread", I(spread))?;
                entry
            }
            None => Null,
        },
        (FLAMMABLE, "contains", [target]) => {
            I(flammable_lookup(vm, o, *target)?.is_some() as i32)
        }
        (FLAMMABLE_ENTRY, "getBurnChance", []) => at(vm, o, "#burn")?,
        (FLAMMABLE_ENTRY, "getSpreadChance", []) => at(vm, o, "#spread")?,
        (TRANSFORMER, "registerStripping", _) => Void,
        (FABRIC_BE_TYPE, "addValidBlock", [block]) => {
            let blocks = if let Some(list) = vm.obj(o)?.get("#blocks") {
                list
            } else {
                let list = vm.sequence(LIST, &[])?;
                vm.set(o, "#blocks", list)?;
                list
            };
            if !vm.obj(blocks)?.elements.contains(block) {
                vm.obj_mut(blocks)?.elements.push(*block);
            }
            Void
        }
        (BLOCK_ENTITY_TYPE, "<init>", [factory, blocks]) => {
            vm.set(o, "#factory", *factory)?;
            let list = if vm.kind(*blocks).is_ok_and(|k| k.starts_with('[') || k == "java/util/Set" || k == "java/util/List") {
                vm.sequence(LIST, &vm.obj(*blocks)?.elements.clone())?
            } else {
                vm.sequence(LIST, &[])?
            };
            vm.set(o, "#blocks", list)?;
            Void
        }
        (BLOCK_ENTITY_TYPE, "builtInRegistryHolder", []) => holder(vm, o)?,
        (BLOCK_ENTITY_TYPE, "isValid", [state]) => {
            let block = at(vm, *state, "#block")?;
            let blocks = vm.obj(o)?.get("#blocks").unwrap_or(Null);
            let valid = blocks != Null && vm.obj(blocks)?.elements.contains(&block);
            I(valid as i32)
        }
        (BLOCK_ENTITY_TYPE, "create" | "getBlockEntity", _) => Null,
        (BLOCK_ENTITY_TYPE, "onlyOpCanSetNbt", []) => I(0),
        (EQUIPPABLE, "builder", [slot]) => {
            let b = vm.alloc(EQUIPPABLE_BUILDER)?;
            vm.set(b, "#slot", *slot)?;
            vm.set(b, "#equipSound", Null)?;
            let __t7 = optional(vm, None)?;
            vm.set(b, "#assetId", __t7)?;
            let __t8 = optional(vm, None)?;
            vm.set(b, "#cameraOverlay", __t8)?;
            let __t9 = optional(vm, None)?;
            vm.set(b, "#allowedEntities", __t9)?;
            vm.set(b, "#dispensable", I(1))?;
            vm.set(b, "#swappable", I(1))?;
            vm.set(b, "#damageOnHurt", I(1))?;
            vm.set(b, "#equipOnInteract", I(0))?;
            vm.set(b, "#canBeSheared", I(0))?;
            vm.set(b, "#shearingSound", Null)?;
            b
        }
        (EQUIPPABLE, "llamaSwag" | "saddle" | "harness", _) => {
            let slot = vm.intern(EQUIPMENT_SLOT, "BODY")?;
            let asset = optional(vm, None)?;
            let camera = optional(vm, None)?;
            let allowed = optional(vm, None)?;
            equippable(vm, slot, Null, asset, camera, allowed, true, true, true, false, false, Null)?
        }
        (EQUIPPABLE_BUILDER, "setEquipSound", [sound]) => {
            vm.set(o, "#equipSound", *sound)?;
            o
        }
        (EQUIPPABLE_BUILDER, "setAsset", [asset]) => {
            let __t10 = optional(vm, Some(*asset))?;
            vm.set(o, "#assetId", __t10)?;
            o
        }
        (EQUIPPABLE_BUILDER, "setCameraOverlay", [overlay]) => {
            let __t11 = optional(vm, Some(*overlay))?;
            vm.set(o, "#cameraOverlay", __t11)?;
            o
        }
        (EQUIPPABLE_BUILDER, "setAllowedEntities", [entities]) => {
            let __t12 = optional(vm, Some(*entities))?;
            vm.set(o, "#allowedEntities", __t12)?;
            o
        }
        (EQUIPPABLE_BUILDER, "setDispensable", [I(b)]) => {
            vm.set(o, "#dispensable", I(*b))?;
            o
        }
        (EQUIPPABLE_BUILDER, "setSwappable", [I(b)]) => {
            vm.set(o, "#swappable", I(*b))?;
            o
        }
        (EQUIPPABLE_BUILDER, "setDamageOnHurt", [I(b)]) => {
            vm.set(o, "#damageOnHurt", I(*b))?;
            o
        }
        (EQUIPPABLE_BUILDER, "setEquipOnInteract", [I(b)]) => {
            vm.set(o, "#equipOnInteract", I(*b))?;
            o
        }
        (EQUIPPABLE_BUILDER, "setCanBeSheared", [I(b)]) => {
            vm.set(o, "#canBeSheared", I(*b))?;
            o
        }
        (EQUIPPABLE_BUILDER, "setShearingSound", [sound]) => {
            vm.set(o, "#shearingSound", *sound)?;
            o
        }
        (EQUIPPABLE_BUILDER, "build", []) => {
            let slot = at(vm, o, "#slot")?;
            let sound = at(vm, o, "#equipSound")?;
            let asset = at(vm, o, "#assetId")?;
            let camera = at(vm, o, "#cameraOverlay")?;
            let allowed = at(vm, o, "#allowedEntities")?;
            let disp = at(vm, o, "#dispensable")?.boolean()?;
            let swap = at(vm, o, "#swappable")?.boolean()?;
            let dmg = at(vm, o, "#damageOnHurt")?.boolean()?;
            let interact = at(vm, o, "#equipOnInteract")?.boolean()?;
            let sheared = at(vm, o, "#canBeSheared")?.boolean()?;
            let shear_sound = at(vm, o, "#shearingSound")?;
            equippable(vm, slot, sound, asset, camera, allowed, disp, swap, dmg, interact, sheared, shear_sound)?
        }
        (EQUIPPABLE, "slot", []) => at(vm, o, "#slot")?,
        (EQUIPPABLE, "equipSound", []) => at(vm, o, "#equipSound")?,
        (EQUIPPABLE, "assetId", []) => at(vm, o, "#assetId")?,
        (EQUIPPABLE, "cameraOverlay", []) => at(vm, o, "#cameraOverlay")?,
        (EQUIPPABLE, "allowedEntities", []) => at(vm, o, "#allowedEntities")?,
        (EQUIPPABLE, "dispensable", []) => at(vm, o, "#dispensable")?,
        (EQUIPPABLE, "swappable", []) => at(vm, o, "#swappable")?,
        (EQUIPPABLE, "damageOnHurt", []) => at(vm, o, "#damageOnHurt")?,
        (EQUIPPABLE, "equipOnInteract", []) => at(vm, o, "#equipOnInteract")?,
        (EQUIPPABLE, "canBeSheared", []) => at(vm, o, "#canBeSheared")?,
        (EQUIPPABLE, "shearingSound", []) => at(vm, o, "#shearingSound")?,
        (
            "net/minecraft/world/item/equipment/ArmorMaterials",
            "makeDefense",
            [I(boots), I(leggings), I(chest), I(helmet), I(body)],
        ) => {
            let map = vm.sequence("java/util/EnumMap", &[])?;
            for (name, value) in [
                ("BOOTS", *boots),
                ("LEGGINGS", *leggings),
                ("CHESTPLATE", *chest),
                ("HELMET", *helmet),
                ("BODY", *body),
            ] {
                let key = vm.intern(ARMOR_TYPE, name)?;
                let val = state::boxed_int(vm, value)?;
                vm.reserve(16)?;
                vm.obj_mut(map)?.elements.extend([key, val]);
            }
            map
        }
        (ARMOR_MATERIAL, "<init>", [I(durability), defense, I(enchant), sound, F(toughness), F(knockback), repair, asset]) => {
            let m = armor_material(vm, *durability, *defense, *enchant, *sound, *toughness, *knockback, *repair, *asset)?;
            for (k, v) in vm.obj(m)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            Void
        }
        (ARMOR_MATERIAL, "durability", []) => at(vm, o, "#durability")?,
        (ARMOR_MATERIAL, "defense", []) => at(vm, o, "#defense")?,
        (ARMOR_MATERIAL, "enchantmentValue", []) => at(vm, o, "#enchantmentValue")?,
        (ARMOR_MATERIAL, "equipSound", []) => at(vm, o, "#equipSound")?,
        (ARMOR_MATERIAL, "toughness", []) => at(vm, o, "#toughness")?,
        (ARMOR_MATERIAL, "knockbackResistance", []) => at(vm, o, "#knockbackResistance")?,
        (ARMOR_MATERIAL, "repairIngredient", []) => at(vm, o, "#repairIngredient")?,
        (ARMOR_MATERIAL, "assetId", []) => at(vm, o, "#assetId")?,
        (ARMOR_MATERIAL, "createAttributes", [_]) => vm.intern(ITEM_ATTRIBUTE_MODIFIERS, "EMPTY")?,
        (ARMOR_TYPE, "getDurability", [I(base)]) => I(*base),
        (ARMOR_TYPE, "getSlot", []) => {
            let name = text(vm, o)?;
            let slot = match name.as_str() {
                "HELMET" => "HEAD",
                "CHESTPLATE" => "CHEST",
                "LEGGINGS" => "LEGS",
                "BOOTS" => "FEET",
                _ => "BODY",
            };
            vm.intern(EQUIPMENT_SLOT, slot)?
        }
        (ARMOR_TYPE, "getName" | "getSerializedName", []) => vm.string(&text(vm, o)?.to_ascii_lowercase())?,
        (ARMOR_TYPE, "values", []) => enum_values(vm, ARMOR_TYPE, &["HELMET", "CHESTPLATE", "LEGGINGS", "BOOTS", "BODY"])?,
        (ARMOR_TYPE, "valueOf", [name]) => {
            let __t13 = text(vm, *name)?;
            vm.intern(ARMOR_TYPE, &__t13)?
        },
        (EQUIPMENT_SLOT, "getIndex" | "getId", []) => at(vm, o, "#ordinal")?,
        (EQUIPMENT_SLOT, "getName" | "getSerializedName", []) => vm.string(&text(vm, o)?.to_ascii_lowercase())?,
        (EQUIPMENT_SLOT, "isArmor", []) => {
            let name = text(vm, o)?;
            I(matches!(name.as_str(), "FEET" | "LEGS" | "CHEST" | "HEAD" | "BODY") as i32)
        }
        (EQUIPMENT_SLOT, "getType", []) => vm.intern("net/minecraft/world/entity/EquipmentSlot$Type", "HUMANOID")?,
        (EQUIPMENT_SLOT, "byName", [name]) => {
            let __t14 = text(vm, *name)?;
            vm.intern(EQUIPMENT_SLOT, &__t14.to_ascii_uppercase())?
        },
        (EQUIPMENT_SLOT, "values", []) => enum_values(vm, EQUIPMENT_SLOT, &["MAINHAND", "OFFHAND", "FEET", "LEGS", "CHEST", "HEAD", "BODY", "SADDLE"])?,
        (EQUIPMENT_SLOT, "limit", [stack]) => *stack,
        (EQUIPMENT_SLOT_GROUP, "getSerializedName" | "getName", []) => vm.string(&text(vm, o)?.to_ascii_lowercase())?,
        (EQUIPMENT_SLOT_GROUP, "values", []) => enum_values(vm, EQUIPMENT_SLOT_GROUP, &["ANY", "MAINHAND", "OFFHAND", "HAND", "FEET", "LEGS", "CHEST", "HEAD", "ARMOR", "BODY", "SADDLE"])?,
        (EQUIPMENT_SLOT_GROUP, "test", [_]) => I(1),
        (TOOL_MATERIAL, "<init>", [incorrect, I(durability), F(speed), F(damage), I(enchant), repair]) => {
            let m = tool_material(vm, *incorrect, *durability, *speed, *damage, *enchant, *repair)?;
            for (k, v) in vm.obj(m)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            Void
        }
        (TOOL_MATERIAL, "incorrectBlocksForDrops", []) => at(vm, o, "#incorrectBlocksForDrops")?,
        (TOOL_MATERIAL, "durability", []) => at(vm, o, "#durability")?,
        (TOOL_MATERIAL, "speed", []) => at(vm, o, "#speed")?,
        (TOOL_MATERIAL, "attackDamageBonus", []) => at(vm, o, "#attackDamageBonus")?,
        (TOOL_MATERIAL, "enchantmentValue", []) => at(vm, o, "#enchantmentValue")?,
        (TOOL_MATERIAL, "repairItems", []) => at(vm, o, "#repairItems")?,
        (TOOL_MATERIAL, "applyToolProperties" | "applySwordProperties", [props, ..]) => *props,
        (POTION_CONTENTS, "<init>", [holder]) => {
            let __t15 = optional(vm, Some(*holder))?;
            vm.set(o, "#potion", __t15)?;
            let __t16 = optional(vm, None)?;
            vm.set(o, "#customColor", __t16)?;
            let __t16 = vm.sequence(LIST, &[])?;
            vm.set(o, "#customEffects", __t16)?;
            let __t17 = optional(vm, None)?;
            vm.set(o, "#customName", __t17)?;
            Void
        }
        (POTION_CONTENTS, "<init>", [potion, color, effects, name]) => {
            vm.set(o, "#potion", *potion)?;
            vm.set(o, "#customColor", *color)?;
            vm.set(o, "#customEffects", *effects)?;
            vm.set(o, "#customName", *name)?;
            Void
        }
        (POTION_CONTENTS, "potion", []) => at(vm, o, "#potion")?,
        (POTION_CONTENTS, "customColor", []) => at(vm, o, "#customColor")?,
        (POTION_CONTENTS, "customEffects", []) => at(vm, o, "#customEffects")?,
        (POTION_CONTENTS, "customName", []) => at(vm, o, "#customName")?,
        (POTION_CONTENTS, "is", [holder]) => {
            let potion = at(vm, o, "#potion")?;
            let same = vm.obj(potion)?.get("#some") == Some(*holder);
            I(same as i32)
        }
        (POTION_CONTENTS, "isPotionWithoutCustomEffects", []) => I(1),
        (POTION_CONTENTS, "getAllEffects", []) => vm.sequence("java/lang/Iterable", &[])?,
        (POTION_CONTENTS, "forEachEffect" | "applyToLivingEntity" | "onConsume" | "addToTooltip", _) => Void,
        (POTION_CONTENTS, "withPotion", [holder]) => {
            let p = vm.alloc(POTION_CONTENTS)?;
            let __t18 = optional(vm, Some(*holder))?;
            vm.set(p, "#potion", __t18)?;
            let __t19 = at(vm, o, "#customColor")?;
            vm.set(p, "#customColor", __t19)?;
            let __t20 = at(vm, o, "#customEffects")?;
            vm.set(p, "#customEffects", __t20)?;
            let __t21 = at(vm, o, "#customName")?;
            vm.set(p, "#customName", __t21)?;
            p
        }
        (POTION_CONTENTS, "withEffectAdded", [_]) => o,
        (POTION_CONTENTS, "getColor", []) => I(0),
        (POTION_CONTENTS, "getColorOr", [I(default)]) => I(*default),
        (POTION_CONTENTS, "getName", [_]) => vm.named("net/minecraft/network/chat/MutableComponent", "")?,
        (POTION_CONTENTS, "getColorOptional", _) => vm.alloc("java/util/OptionalInt")?,
        (POTION_CONTENTS, "hasEffects", []) => I(0),
        (POTION_CONTENTS, "addPotionTooltip", _) => Void,
        (POTION_CONTENTS, "getPotionDescription", _) => vm.named("net/minecraft/network/chat/MutableComponent", "")?,
        (POTION_CONTENTS, "createItemStack", [item, _]) => stack(vm, *item, 1)?,
        (BLOCK_ITEM_STATE, "<init>", [map]) => {
            vm.set(o, "#properties", *map)?;
            Void
        }
        (BLOCK_ITEM_STATE, "with", _) => o,
        (BLOCK_ITEM_STATE, "get", _) => Null,
        (BLOCK_ITEM_STATE, "apply", [state]) => *state,
        (BLOCK_ITEM_STATE, "isEmpty", []) => {
            let map = at(vm, o, "#properties")?;
            I(vm.obj(map)?.elements.is_empty() as i32)
        }
        (BLOCK_ITEM_STATE, "properties", []) => at(vm, o, "#properties")?,
        (BLOCK_ITEM_STATE, "addToTooltip", _) => Void,
        (ITEM_ATTRIBUTE_MODIFIERS, "builder", []) => {
            let b = vm.alloc(ITEM_ATTRIBUTE_BUILDER)?;
            let __t17 = vm.sequence(LIST, &[])?;
            vm.set(b, "#modifiers", __t17)?;
            b
        }
        (ITEM_ATTRIBUTE_BUILDER, "add", [attr, modifier, slot]) => {
            let list = at(vm, o, "#modifiers")?;
            let entry = vm.sequence("net/minecraft/world/item/component/ItemAttributeModifiers$Entry", &[*attr, *modifier, *slot])?;
            vm.obj_mut(list)?.elements.push(entry);
            o
        }
        (ITEM_ATTRIBUTE_BUILDER, "build", []) => {
            let m = vm.alloc(ITEM_ATTRIBUTE_MODIFIERS)?;
            let __t22 = at(vm, o, "#modifiers")?;
            vm.set(m, "#modifiers", __t22)?;
            m
        }
        (ITEM_ATTRIBUTE_MODIFIERS, "withModifierAdded", _) => o,
        (ITEM_ATTRIBUTE_MODIFIERS, "modifiers", []) => at(vm, o, "#modifiers")?,
        (ITEM_ATTRIBUTE_MODIFIERS, "forEach", _) => Void,
        (ITEM_ATTRIBUTE_MODIFIERS, "compute", _) => D(0.0),
        (ITEM_LORE, "<init>", [lines]) => {
            vm.set(o, "#lines", *lines)?;
            vm.set(o, "#styledLines", *lines)?;
            Void
        }
        (ITEM_LORE, "<init>", [lines, styled]) => {
            vm.set(o, "#lines", *lines)?;
            vm.set(o, "#styledLines", *styled)?;
            Void
        }
        (ITEM_LORE, "withLineAdded", [line]) => {
            let l = vm.alloc(ITEM_LORE)?;
            let __t23 = at(vm, o, "#lines")?;
            let lines = vm.obj(__t23)?.elements.clone();
            let mut lines = lines;
            lines.push(*line);
            let __t18 = vm.sequence(LIST, &lines)?;
            vm.set(l, "#lines", __t18)?;
            let __t19 = vm.sequence(LIST, &lines)?;
            vm.set(l, "#styledLines", __t19)?;
            l
        }
        (ITEM_LORE, "lines", []) => at(vm, o, "#lines")?,
        (ITEM_LORE, "styledLines", []) => at(vm, o, "#styledLines")?,
        (ITEM_LORE, "addToTooltip", _) => Void,
        (TOOLTIP_DISPLAY, "<init>", [hide, hidden]) => {
            vm.set(o, "#hideTooltip", *hide)?;
            vm.set(o, "#hiddenComponents", *hidden)?;
            Void
        }
        (TOOLTIP_DISPLAY, "withHidden", [ty, I(show)]) => {
            let d = vm.alloc(TOOLTIP_DISPLAY)?;
            let __t24 = at(vm, o, "#hideTooltip")?;
            vm.set(d, "#hideTooltip", __t24)?;
            let __t25 = at(vm, o, "#hiddenComponents")?;
            let mut hidden = vm.obj(__t25)?.elements.clone();
            if *show != 0 {
                if !hidden.contains(ty) {
                    hidden.push(*ty);
                }
            } else {
                hidden.retain(|v| v != ty);
            }
            let __t20 = vm.sequence(SET, &hidden)?;
            vm.set(d, "#hiddenComponents", __t20)?;
            d
        }
        (TOOLTIP_DISPLAY, "shows", [ty]) => {
            let hidden = at(vm, o, "#hiddenComponents")?;
            I((!vm.obj(hidden)?.elements.contains(ty)) as i32)
        }
        (TOOLTIP_DISPLAY, "hideTooltip", []) => at(vm, o, "#hideTooltip")?,
        (TOOLTIP_DISPLAY, "hiddenComponents", []) => at(vm, o, "#hiddenComponents")?,
        (CONSUMABLE, "builder", []) => {
            let b = vm.alloc(CONSUMABLE_BUILDER)?;
            vm.set(b, "#consumeSeconds", F(1.6))?;
            let __t21 = vm.intern(ITEM_USE_ANIMATION, "EAT")?;
            vm.set(b, "#animation", __t21)?;
            vm.set(b, "#sound", Null)?;
            vm.set(b, "#hasConsumeParticles", I(1))?;
            let __t22 = vm.sequence(LIST, &[])?;
            vm.set(b, "#onConsumeEffects", __t22)?;
            b
        }
        (CONSUMABLE_BUILDER, "animation", [a]) => {
            vm.set(o, "#animation", *a)?;
            o
        }
        (CONSUMABLE_BUILDER, "sound", [s]) => {
            vm.set(o, "#sound", *s)?;
            o
        }
        (CONSUMABLE_BUILDER, "hasConsumeParticles", [I(b)]) => {
            vm.set(o, "#hasConsumeParticles", I(*b))?;
            o
        }
        (CONSUMABLE_BUILDER, "onConsume", [e]) => {
            let list = at(vm, o, "#onConsumeEffects")?;
            vm.obj_mut(list)?.elements.push(*e);
            o
        }
        (CONSUMABLE_BUILDER, "build", []) => {
            let c = vm.alloc(CONSUMABLE)?;
            for key in ["#consumeSeconds", "#animation", "#sound", "#hasConsumeParticles", "#onConsumeEffects"] {
                let __t26 = at(vm, o, key)?;
                vm.set(c, key, __t26)?;
            }
            c
        }
        (CONSUMABLE, "consumeSeconds", []) => at(vm, o, "#consumeSeconds")?,
        (CONSUMABLE, "animation", []) => at(vm, o, "#animation")?,
        (CONSUMABLE, "sound", []) => at(vm, o, "#sound")?,
        (CONSUMABLE, "hasConsumeParticles", []) => at(vm, o, "#hasConsumeParticles")?,
        (CONSUMABLE, "onConsumeEffects", []) => at(vm, o, "#onConsumeEffects")?,
        (CONSUMABLE, "consumeTicks", []) => I(32),
        (CONSUMABLE, "startConsuming", _) => vm.intern(INTERACTION_RESULT, "PASS")?,
        (CONSUMABLE, "onConsume", [_, _, stack]) => *stack,
        (CONSUMABLE, "canConsume", _) => I(1),
        (CONSUMABLE, "shouldEmitParticlesAndSounds", _) => I(1),
        (CONSUMABLE, "emitParticlesAndSounds", _) => Void,
        (FOOD, "<init>", [I(nutrition), F(saturation), I(eat)]) => {
            vm.set(o, "#nutrition", I(*nutrition))?;
            vm.set(o, "#saturation", F(*saturation))?;
            vm.set(o, "#canAlwaysEat", I(*eat))?;
            Void
        }
        (FOOD, "nutrition", []) => at(vm, o, "#nutrition")?,
        (FOOD, "saturation", []) => at(vm, o, "#saturation")?,
        (FOOD, "canAlwaysEat", []) => at(vm, o, "#canAlwaysEat")?,
        (FOOD, "onConsume", _) => Void,
        (TAG_KEY, "create", [registry, location]) => {
            let t = vm.alloc(TAG_KEY)?;
            vm.set(t, "#registry", *registry)?;
            vm.set(t, "#id", *location)?;
            t
        }
        (TAG_KEY, "location", []) => at(vm, o, "#id")?,
        (TAG_KEY, "registry", []) => at(vm, o, "#registry")?,
        (TAG_KEY, "isFor", [registry]) => I((at(vm, o, "#registry")? == *registry) as i32),
        (TAG_KEY, "toString", []) => {
            let __t27 = at(vm, o, "#id")?;
            let __t28 = text(vm, __t27)?;
            vm.string(&__t28)?
        },
        (LOADER, "getModContainer", [name]) => {
            let key = text(vm, *name)?;
            if key == "minecraft" || h.enabled.contains(&key) {
                let meta = vm.alloc(MOD_METADATA)?;
                let version = vm.named(VERSION, if key == "minecraft" { "26.3" } else { "1.0.0" })?;
                vm.set(meta, "#id", *name)?;
                vm.set(meta, "#version", version)?;
                let container = vm.alloc(MOD_CONTAINER)?;
                vm.set(container, "#id", *name)?;
                vm.set(container, "#metadata", meta)?;
                optional(vm, Some(container))?
            } else {
                optional(vm, None)?
            }
        }
        (MOD_CONTAINER, "getMetadata", []) => at(vm, o, "#metadata")?,
        (MOD_CONTAINER, "getId", []) => at(vm, o, "#id")?,
        (MOD_METADATA, "getVersion", []) => at(vm, o, "#version")?,
        (MOD_METADATA, "getId", []) => at(vm, o, "#id")?,
        (MOD_METADATA, "getName", []) => at(vm, o, "#id")?,
        (MOD_METADATA, "getDescription", []) => vm.string("")?,
        (MOD_METADATA, "getLicense" | "getAuthors" | "getContributors" | "getDepends" | "getRecommends" | "getSuggests" | "getConflicts" | "getBreaks" | "getProvides" | "getJars", []) => {
            vm.sequence("java/util/List", &[])?
        }
        (MOD_METADATA, "getContact" | "getCustom" | "getEntrypoints", []) => vm.alloc("java/util/Map")?,
        (MOD_METADATA, "getEnvironment", []) => vm.intern("net/fabricmc/loader/api/metadata/EnvironmentType", "ANY")?,
        (MOD_METADATA, "getIconPath", []) => vm.alloc("java/util/Optional")?,
        (MOD_METADATA, "getLanguageAdapter", []) => vm.string("")?,
        (MOD_METADATA, "getMixins" | "getAccessWidener", []) => Null,
        (MOD_CONTAINER, "getRootPaths", []) => vm.sequence("java/util/List", &[])?,
        (MOD_CONTAINER, "getOrigin", []) => vm.alloc("net/fabricmc/loader/api/metadata/ModOrigin")?,
        (MOD_CONTAINER, "getContainingMod", []) => vm.alloc("java/util/Optional")?,
        (MOD_CONTAINER, "getKind", []) => vm.intern("net/fabricmc/loader/api/ModContainer$Type", "MOD")?,
        (VERSION, "getFriendlyString" | "toString", []) => vm.string(&text(vm, o)?)?,
        (STACK, "<init>", [holder]) => {
            let item = item_of(vm, *holder)?;
            let s = stack(vm, item, 1)?;
            for (k, v) in vm.obj(s)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            Void
        }
        (STACK, "<init>", [holder, I(count)]) => {
            let item = item_of(vm, *holder)?;
            let s = stack(vm, item, *count)?;
            for (k, v) in vm.obj(s)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            Void
        }
        (STACK, "<init>", [holder, I(count), patch]) => {
            let item = item_of(vm, *holder)?;
            let s = stack(vm, item, *count)?;
            for (k, v) in vm.obj(s)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            vm.set(o, "#components", *patch)?;
            Void
        }
        (STACK, "typeHolder", []) => {
            let item = vm.obj(o)?.get("#item").unwrap_or(Null);
            holder(vm, item)?
        }
        (STACK, "getComponentsPatch", []) => empty_patch(vm)?,
        (STACK, "copy", []) => copy_stack(vm, o, None)?,
        (STACK, "copyWithCount", [I(count)]) => copy_stack(vm, o, Some(*count))?,
        (STACK, "setCount", [I(count)]) => {
            vm.set(o, "#count", I(*count))?;
            Void
        }
        (STACK, "shrink", [I(n)]) => {
            let cur = vm.obj(o)?.get("#count").unwrap_or(I(0)).int()?;
            vm.set(o, "#count", I(cur.saturating_sub(*n)))?;
            Void
        }
        (STACK, "consume", [I(n), _]) => {
            let cur = vm.obj(o)?.get("#count").unwrap_or(I(0)).int()?;
            vm.set(o, "#count", I(cur.saturating_sub(*n)))?;
            Void
        }
        (STACK, "getMaxStackSize", []) => I(stack_max_stack(vm, o)),
        (STACK, "is", [holder]) if vm.kind(*holder)? == HOLDER || vm.kind(*holder)? == HOLDER_REF => {
            let item = stack_item(vm, o);
            I((item == item_of(vm, *holder)?) as i32)
        }
        (STACK, "is", [tag]) if vm.kind(*tag)? == TAG_KEY => {
            let item = stack_item(vm, o);
            let item_id = item_id(vm, item);
            let tag_id = vm.obj(*tag)?.get("#id").and_then(|v| vm.text(v).ok()).map(str::to_owned).unwrap_or_default();
            let mut found = h.item_tags.get(&tag_id).is_some_and(|set| set.contains(&item_id));
            if !found {
                if let Some(tags) = vm.obj(item)?.get("#tags") {
                    found = tag_set_contains(vm, tags, &tag_id);
                }
            }
            I(found as i32)
        }
        (STACK, "is", [item]) => {
            let cur = stack_item(vm, o);
            I((cur == item_of(vm, *item)?) as i32)
        }
        (STACK, "getHoverName", []) => {
            let item = stack_item(vm, o);
            vm.named("net/minecraft/network/chat/MutableComponent", &item_description_id(vm, item))?
        }
        (STACK, "getDescriptionId", []) => {
            let item = stack_item(vm, o);
            vm.string(&item_description_id(vm, item))?
        }
        (STACK, "getRarity", []) => {
            let item = stack_item(vm, o);
            item_prop(vm, item, "#rarity").unwrap_or(vm.intern(RARITY, "COMMON")?)
        }
        (STACK, "isEnchanted", []) => {
            let enchanted = vm.obj(o)?.get("#enchantments").is_some_and(|v| v != Null)
                || vm.obj(o)?.get("#component/enchantments").is_some_and(|v| v != Null);
            I(enchanted as i32)
        }
        (STACK, "getEnchantments", []) => {
            if let Some(e) = vm.obj(o)?.get("#enchantments") {
                if e != Null {
                    e
                } else {
                    vm.alloc("net/minecraft/world/item/enchantment/ItemEnchantments")?
                }
            } else {
                vm.alloc("net/minecraft/world/item/enchantment/ItemEnchantments")?
            }
        }
        (STACK, "getDamageValue", []) => I(stack_damage(vm, o)),
        (STACK, "isDamaged", []) => I((stack_damage(vm, o) > 0) as i32),
        (STACK, "getMaxDamage", []) => I(stack_max_damage(vm, o)),
        (STACK, "hurtAndBreak", [I(amount), ..]) => {
            let max = stack_max_damage(vm, o);
            if max > 0 {
                let next = stack_damage(vm, o).saturating_add(*amount);
                if next >= max {
                    vm.set(o, "#damage", I(max))?;
                    vm.set(o, "#count", I(0))?;
                } else {
                    vm.set(o, "#damage", I(next))?;
                }
            }
            Void
        }
        (STACK, "getPrototype", []) => vm.alloc("net/minecraft/core/component/DataComponentMap")?,
        (STACK, "hasNonDefault", []) => {
            let non_default = stack_damage(vm, o) > 0
                || vm.obj(o)?.fields.keys().any(|k| k.starts_with("#component/"));
            I(non_default as i32)
        }
        (STACK, "isItemEnabled", []) => I(1),
        (STACK, "isStackable", []) => I((stack_max_stack(vm, o) > 1) as i32),
        (STACK, "isDamageableItem", []) => I((stack_max_damage(vm, o) > 0) as i32),
        (STACK, "getTooltipImage", []) => optional(vm, None)?,
        (STACK, "split", [I(n)]) => {
            let cur = vm.obj(o)?.get("#count").unwrap_or(I(0)).int()?;
            let take = (*n).min(cur);
            vm.set(o, "#count", I(cur - take))?;
            copy_stack(vm, o, Some(take))?
        }
        (STACK, "copyAndClear", []) => {
            let cur = vm.obj(o)?.get("#count").unwrap_or(I(0)).int()?;
            let out = copy_stack(vm, o, Some(cur))?;
            vm.set(o, "#count", I(0))?;
            out
        }
        (STACK, "transmuteCopy", [item]) => stack(vm, *item, 1)?,
        (STACK, "transmuteCopy", [item, I(count)]) => stack(vm, *item, *count)?,
        (STACK, "matches", [a, b]) => {
            let ia = vm.obj(*a)?.get("#item").unwrap_or(Null);
            let ib = vm.obj(*b)?.get("#item").unwrap_or(Null);
            I((ia == ib) as i32)
        }
        (STACK, "isSameItemSameComponents", [a, b]) => {
            let ia = vm.obj(*a)?.get("#item").unwrap_or(Null);
            let ib = vm.obj(*b)?.get("#item").unwrap_or(Null);
            I((ia == ib) as i32)
        }
        (ITEM, "asItem", []) => o,
        (ITEM, "getName", []) => {
            let desc = item_description_id(vm, o);
            vm.named("net/minecraft/network/chat/MutableComponent", &desc)?
        }
        (ITEM, "getDescriptionId", []) => {
            let desc = item_description_id(vm, o);
            vm.string(&desc)?
        }
        (ITEM, "getDefaultAttributeModifiers", []) => vm.intern(ITEM_ATTRIBUTE_MODIFIERS, "EMPTY")?,
        (ITEM, "getMaxStackSize", []) => I(item_prop(vm, o, "#max").and_then(|v| v.int().ok()).unwrap_or(64)),
        (ITEM, "getMaxDamage", []) => I(item_prop(vm, o, "#maxDamage").and_then(|v| v.int().ok()).unwrap_or(0)),
        (ITEM, "getCraftingRemainder", []) => item_prop(vm, o, "#craftingRemainder").unwrap_or(Null),
        (ITEM, "getUseDuration", _) => I(item_prop(vm, o, "#useDuration").and_then(|v| v.int().ok()).unwrap_or(0)),
        (ITEM, "getUseAnimation", _) => item_prop(vm, o, "#useAnimation").unwrap_or(vm.intern(ITEM_USE_ANIMATION, "NONE")?),
        (ITEM, "use" | "useOn" | "interactLivingEntity", _) => vm.intern(INTERACTION_RESULT, "PASS")?,
        (ITEM, "finishUsingItem", [stack, ..]) => *stack,
        (ITEM, "inventoryTick" | "appendHoverText" | "releaseUsing" | "onUseTick" | "hurtEnemy" | "postHurtEnemy" | "mineBlock", _) => Void,
        (ITEM, "isFoil", _) => I(item_prop(vm, o, "#foil").and_then(|v| v.int().ok()).unwrap_or(0)),
        (ITEM, "isEnchantable", _) => I((item_prop(vm, o, "#enchantmentValue").and_then(|v| v.int().ok()).unwrap_or(0) > 0) as i32),
        (ITEM, "isValidRepairItem", [_, repair]) => {
            let repair_item = stack_item(vm, *repair);
            let ok = match item_prop(vm, o, "#repairable") {
                Some(v) if v != Null => {
                    if vm.kind(v)? == TAG_KEY {
                        let tag_id = vm.obj(v)?.get("#id").and_then(|x| vm.text(x).ok()).map(str::to_owned).unwrap_or_default();
                        let rid = item_id(vm, repair_item);
                        h.item_tags.get(&tag_id).is_some_and(|set| set.contains(&rid))
                            || vm.obj(repair_item)?.get("#tags").is_some_and(|tags| tag_set_contains(vm, tags, &tag_id))
                    } else {
                        v == repair_item || v == item_of(vm, *repair)?
                    }
                }
                _ => false,
            };
            I(ok as i32)
        }
        (ITEM, "canBeDepleted", _) => I((item_prop(vm, o, "#maxDamage").and_then(|v| v.int().ok()).unwrap_or(0) > 0) as i32),
        (ITEM, "isBarVisible", [stack]) => I((stack_damage(vm, *stack) > 0) as i32),
        (ITEM, "hasCraftingRemainingItem", _) => I((item_prop(vm, o, "#craftingRemainder").is_some_and(|v| v != Null)) as i32),
        (ITEM, "getEnchantmentValue", []) => I(item_prop(vm, o, "#enchantmentValue").and_then(|v| v.int().ok()).unwrap_or(0)),
        (ITEM, "getBarWidth", [stack]) => {
            let max = stack_max_damage(vm, *stack);
            let width = if max > 0 {
                13 - ((stack_damage(vm, *stack) as f64 * 13.0 / max as f64).round() as i32)
            } else {
                13
            };
            I(width.clamp(0, 13))
        }
        (ITEM, "getBarColor", [..]) => I(0xFF0000),
        (ITEM, "getRarity", []) => item_prop(vm, o, "#rarity").unwrap_or(vm.intern(RARITY, "COMMON")?),
        (ITEM, "getItemStackLimit", []) => I(item_prop(vm, o, "#max").and_then(|v| v.int().ok()).unwrap_or(64)),
        (ITEM, "getDrinkingSound", []) => item_prop(vm, o, "#drinkingSound").unwrap_or(vm.intern(SOUND_EVENT, "minecraft:entity.generic.drink")?),
        (ITEM, "getEatingSound", []) => item_prop(vm, o, "#eatingSound").unwrap_or(vm.intern(SOUND_EVENT, "minecraft:entity.generic.eat")?),
        (ITEM, "getSound", []) => item_prop(vm, o, "#sound").unwrap_or(vm.intern(SOUND_EVENT, "minecraft:entity.item.pickup")?),
        (ITEM, "toString", []) => {
            let __t29 = text(vm, o)?;
            vm.string(&__t29)?
        },
        (ITEM_PROPS, "effectiveModel", []) => {
            let ident = vm.obj(o)?.get("#id").unwrap_or(Null);
            if ident != Null {
                let s = text(vm, ident)?;
                let path = s.split_once(':').map(|(_, p)| p).unwrap_or(&s);
                id(vm, &format!("item/{path}"))?
            } else {
                id(vm, "air")?
            }
        }
        (ITEM_PROPS, "effectiveDescriptionId", []) => vm.string("item.minecraft.air")?,
        (ITEM_PROPS, "itemIdOrThrow", []) => at(vm, o, "#id")?,
        (BLOCK_PROPS, "ofLegacyCopy", [_]) => vm.alloc(BLOCK_PROPS)?,
        (BLOCK_PROPS, "effectiveDrops", []) => optional(vm, None)?,
        (BLOCK_PROPS, "effectiveDescriptionId", []) => vm.string("block.minecraft.air")?,
        (DEFAULTED, "addAlias", [_, _]) => Void,
        (DEFAULTED, "getDefaultKey", []) => id(vm, "air")?,
        (DEFAULTED, "byId", [_]) => Null,
        (ID, "withPath", [path]) if m.desc.contains("Ljava/lang/String;") => {
            let s = text(vm, o)?;
            let ns = s.split_once(':').map(|(n, _)| n).unwrap_or("minecraft");
            let p = text(vm, *path)?;
            vm.intern(ID, &format!("{ns}:{p}"))?
        }
        (ID, "withPath", [op]) if m.desc.contains("Ljava/util/function/") => {
            let s = text(vm, o)?;
            let ns = s.split_once(':').map(|(n, _)| n).unwrap_or("minecraft");
            let p = s.split_once(':').map(|(_, p)| p).unwrap_or(&s).to_owned();
            let path = vm.string(&p)?;
            let out = vm.apply(h, *op, &[path])?;
            let p = text(vm, out)?;
            vm.intern(ID, &format!("{ns}:{p}"))?
        }
        (ID, "withPrefix", [prefix]) => {
            let s = text(vm, o)?;
            let (ns, p) = s.split_once(':').unwrap_or(("minecraft", &s));
            vm.intern(ID, &format!("{ns}:{}{p}", text(vm, *prefix)?))?
        }
        (ID, "withSuffix", [suffix]) => {
            let s = text(vm, o)?;
            let (ns, p) = s.split_once(':').unwrap_or(("minecraft", &s));
            vm.intern(ID, &format!("{ns}:{p}{}", text(vm, *suffix)?))?
        }
        (ID, "toLanguageKey", []) => {
            let s = text(vm, o)?;
            let (ns, p) = s.split_once(':').unwrap_or(("minecraft", &s));
            vm.string(&format!("{ns}.{}", p.replace('/', ".")))?
        }
        (ID, "toLanguageKey", [prefix]) => {
            let s = text(vm, o)?;
            let (ns, p) = s.split_once(':').unwrap_or(("minecraft", &s));
            vm.string(&format!("{ns}.{}.{}", text(vm, *prefix)?, p.replace('/', ".")))?
        }
        (ID, "toShortLanguageKey", []) => {
            let s = text(vm, o)?;
            let (_, p) = s.split_once(':').unwrap_or(("minecraft", &s));
            vm.string(&p.replace('/', "."))?
        }
        (ID, "toShortString", []) => {
            let s = text(vm, o)?;
            let (ns, p) = s.split_once(':').unwrap_or(("minecraft", &s));
            vm.string(if ns == "minecraft" { p } else { &s })?
        }
        (ID, "toDebugFileName", []) => {
            let s = text(vm, o)?;
            let (ns, p) = s.split_once(':').unwrap_or(("minecraft", &s));
            vm.string(&format!("{ns}_{}", p.replace('/', "_")))?
        }
        (ID, "bySeparator" | "tryBySeparator", [s, _]) => {
            let s = text(vm, *s)?;
            let full = if s.contains(':') { s } else { format!("minecraft:{s}") };
            vm.intern(ID, &full)?
        }
        (ID, "isValidPath" | "isValidNamespace", _) => I(1),
        (ID, "compareTo", [other]) => I(super::bindings::java_string_compare(text(vm, o)?.as_str(), text(vm, *other)?.as_str())),
        (ID, "hashCode", []) => I(super::bindings::identifier_hash(vm, o)),
        (RC, "createRegistryKey", [ident]) => {
            let __t30 = text(vm, *ident)?;
            let key = vm.intern(RC, &__t30)?;
            vm.set(key, "#id", *ident)?;
            vm.set(key, "#registry", Null)?;
            vm.set(key, "#registryName", *ident)?;
            key
        }
        (RC, "registry", []) => {
            if let Some(name) = vm.obj(o)?.get("#registryName") {
                name
            } else {
                at(vm, o, "#registry")?
            }
        }
        (RC, "registryKey", []) => at(vm, o, "#registry")?,
        (RC, "isFor", [registry]) => I((at(vm, o, "#registry")? == *registry) as i32),
        (RC, "cast", [registry]) => {
            if at(vm, o, "#registry")? == *registry {
                optional(vm, Some(o))?
            } else {
                optional(vm, None)?
            }
        }
        (RC, "dependent", [registry, suffix]) => {
            let ident = at(vm, o, "#id")?;
            let s = text(vm, ident)?;
            let (ns, p) = s.split_once(':').unwrap_or(("minecraft", &s));
            let suffix = text(vm, *suffix)?;
            let new_id = vm.intern(ID, &format!("{ns}:{p}/{suffix}"))?;
            let key = vm.intern(RC, &format!("{ns}:{p}/{suffix}"))?;
            vm.set(key, "#id", new_id)?;
            vm.set(key, "#registry", *registry)?;
            let __t31 = at(vm, *registry, "#id");
            vm.set(key, "#registryName", __t31.unwrap_or(Null))?;
            key
        }
        (RC, "toString", []) => {
            let __t32 = at(vm, o, "#id")?;
            let __t33 = text(vm, __t32)?;
            vm.string(&__t33)?
        },
        _ => return Ok(None),
    };
    Ok(Some(v))
}
