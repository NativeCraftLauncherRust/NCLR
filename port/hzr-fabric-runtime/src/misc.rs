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
            let loader = vm.intern("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "client")?;
            vm.set(loader, "#packType", *pack_type)?;
            loader
        }
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "registerReloadListener", _) => Void,
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getResource" | "getResourceOrThrow" | "getResourceAsStream", _) => Null,
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getResourceStack" | "getAllResources", _) => vm.sequence("java/util/List", &[])?,
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "listResources", _) => vm.sequence("java/util/stream/Stream", &[])?,
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getModContainer", _) => vm.alloc("java/util/Optional")?,
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getModId", []) => vm.string("")?,
        ("net/fabricmc/fabric/api/resource/v1/ResourceLoader", "getPackType", []) => at(vm, o, "#packType")?,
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
        (HEIGHTMAP_TYPES, "isOpaque", []) => Null,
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
        (FLAMMABLE, "getInstance", [_]) => vm.intern(FLAMMABLE, "instance")?,
        (FLAMMABLE, "add" | "remove", _) => Void,
        (FLAMMABLE, "get", _) => Null,
        (FLAMMABLE, "contains", _) => I(0),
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
        (STACK, "getMaxStackSize", []) => I(64),
        (STACK, "is", [holder]) if vm.kind(*holder)? == HOLDER || vm.kind(*holder)? == HOLDER_REF => {
            let item = vm.obj(o)?.get("#item").unwrap_or(Null);
            I((item == item_of(vm, *holder)?) as i32)
        }
        (STACK, "is", [tag]) if vm.kind(*tag)? == TAG_KEY => I(0),
        (STACK, "is", [item]) => {
            let cur = vm.obj(o)?.get("#item").unwrap_or(Null);
            I((cur == *item) as i32)
        }
        (STACK, "getHoverName", []) => vm.named("net/minecraft/network/chat/MutableComponent", "")?,
        (STACK, "getDescriptionId", []) => vm.string("item.minecraft.air")?,
        (STACK, "getRarity", []) => vm.intern(RARITY, "COMMON")?,
        (STACK, "isEnchanted", []) => I(0),
        (STACK, "getEnchantments", []) => vm.alloc("net/minecraft/world/item/enchantment/ItemEnchantments")?,
        (STACK, "getDamageValue", []) => I(0),
        (STACK, "isDamaged", []) => I(0),
        (STACK, "getMaxDamage", []) => I(0),
        (STACK, "hurtAndBreak", _) => Void,
        (STACK, "getPrototype", []) => vm.alloc("net/minecraft/core/component/DataComponentMap")?,
        (STACK, "hasNonDefault", []) => I(0),
        (STACK, "isItemEnabled", []) => I(1),
        (STACK, "isStackable", []) => I(1),
        (STACK, "isDamageableItem", []) => I(0),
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
        (ITEM, "getName", []) => vm.named("net/minecraft/network/chat/MutableComponent", "")?,
        (ITEM, "getDescriptionId", []) => vm.string("item.minecraft.air")?,
        (ITEM, "getDefaultAttributeModifiers", []) => vm.intern(ITEM_ATTRIBUTE_MODIFIERS, "EMPTY")?,
        (ITEM, "getMaxStackSize", []) => I(64),
        (ITEM, "getMaxDamage", []) => I(0),
        (ITEM, "getCraftingRemainder", []) => Null,
        (ITEM, "getUseDuration", _) => I(0),
        (ITEM, "getUseAnimation", _) => vm.intern(ITEM_USE_ANIMATION, "NONE")?,
        (ITEM, "use" | "useOn" | "interactLivingEntity", _) => vm.intern(INTERACTION_RESULT, "PASS")?,
        (ITEM, "finishUsingItem", [stack, ..]) => *stack,
        (ITEM, "inventoryTick" | "appendHoverText" | "releaseUsing" | "onUseTick" | "hurtEnemy" | "postHurtEnemy" | "mineBlock", _) => Void,
        (ITEM, "isFoil" | "isEnchantable" | "isValidRepairItem" | "canBeDepleted" | "isBarVisible" | "hasCraftingRemainingItem", _) => I(0),
        (ITEM, "getEnchantmentValue", []) => I(0),
        (ITEM, "getBarWidth" | "getBarColor", []) => I(0),
        (ITEM, "getRarity", []) => vm.intern(RARITY, "COMMON")?,
        (ITEM, "getItemStackLimit", []) => I(64),
        (ITEM, "getCraftingRemainingItem", []) => Null,
        (ITEM, "getDrinkingSound", []) => vm.intern(SOUND_EVENT, "minecraft:entity.generic.drink")?,
        (ITEM, "getEatingSound", []) => vm.intern(SOUND_EVENT, "minecraft:entity.generic.eat")?,
        (ITEM, "getSound", []) => vm.intern(SOUND_EVENT, "minecraft:entity.item.pickup")?,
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
        (ID, "compareTo", _) => I(0),
        (ID, "hashCode", []) => I(0),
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
