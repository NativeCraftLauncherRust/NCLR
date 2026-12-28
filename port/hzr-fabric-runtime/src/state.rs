//! Block and fluid state definitions, properties and the vanilla static
//! registries that mods read while registering their own content.
use super::*;
use bindings::class;
use game::at;

pub(super) const BLOCK_STATE: &str = "net/minecraft/world/level/block/state/BlockState";
pub(super) const FLUID_STATE: &str = "net/minecraft/world/level/material/FluidState";
pub(super) const STATE_HOLDER: &str = "net/minecraft/world/level/block/state/StateHolder";
pub(super) const DEF: &str = "net/minecraft/world/level/block/state/StateDefinition";
pub(super) const BUILDER: &str = "net/minecraft/world/level/block/state/StateDefinition$Builder";
pub(super) const PROP: &str = "net/minecraft/world/level/block/state/properties/Property";
pub(super) const BOOL_PROP: &str = "net/minecraft/world/level/block/state/properties/BooleanProperty";
pub(super) const INT_PROP: &str = "net/minecraft/world/level/block/state/properties/IntegerProperty";
pub(super) const ENUM_PROP: &str = "net/minecraft/world/level/block/state/properties/EnumProperty";
pub(super) const FLUID: &str = "net/minecraft/world/level/material/Fluid";
pub(super) const FLOWING: &str = "net/minecraft/world/level/material/FlowingFluid";
pub(super) const LIQUID: &str = "net/minecraft/world/level/block/LiquidBlock";
pub(super) const BLOCK: &str = "net/minecraft/world/level/block/Block";
pub(super) const ID: &str = "net/minecraft/resources/Identifier";

const BLOCK_PROPERTIES: &str = "net/minecraft/world/level/block/state/properties/BlockStateProperties";
const BLOCKS: &str = "net/minecraft/world/level/block/Blocks";
const BLOCK_ENTITY_TYPES: &str = "net/minecraft/world/level/block/entity/BlockEntityTypes";
const BLOCK_ENTITY_TYPE: &str = "net/minecraft/world/level/block/entity/BlockEntityType";
const FLUIDS: &str = "net/minecraft/world/level/material/Fluids";
const GAME_RULE_CATEGORY: &str = "net/minecraft/world/level/gamerules/GameRuleCategory";
const ATTRIBUTES: &str = "net/minecraft/world/entity/ai/attributes/Attributes";
const ATTRIBUTE: &str = "net/minecraft/world/entity/ai/attributes/Attribute";
const MOB_EFFECTS: &str = "net/minecraft/world/effect/MobEffects";
const MOB_EFFECT: &str = "net/minecraft/world/effect/MobEffect";
const MOB_EFFECT_CATEGORY: &str = "net/minecraft/world/effect/MobEffectCategory";
const POTIONS: &str = "net/minecraft/world/item/alchemy/Potions";
const POTION: &str = "net/minecraft/world/item/alchemy/Potion";
const MAP_DECORATION_TYPES: &str = "net/minecraft/world/level/saveddata/maps/MapDecorationTypes";
const MAP_DECORATION_TYPE: &str = "net/minecraft/world/level/saveddata/maps/MapDecorationType";
const PARTICLE_TYPES: &str = "net/minecraft/core/particles/ParticleTypes";
const SPAWN_PLACEMENT_TYPES: &str = "net/minecraft/world/entity/SpawnPlacementTypes";
const SPAWN_PLACEMENT_TYPE: &str = "net/minecraft/world/entity/SpawnPlacementType";
const HEIGHTMAP_TYPES: &str = "net/minecraft/world/level/levelgen/Heightmap$Types";
const FOODS: &str = "net/minecraft/world/food/Foods";
const FOOD_PROPERTIES: &str = "net/minecraft/world/food/FoodProperties";
const CONSUMABLES: &str = "net/minecraft/world/item/component/Consumables";
const CONSUMABLE: &str = "net/minecraft/world/item/component/Consumable";
const ARMOR_MATERIALS: &str = "net/minecraft/world/item/equipment/ArmorMaterials";
const ARMOR_MATERIAL: &str = "net/minecraft/world/item/equipment/ArmorMaterial";
const ARMOR_TYPE: &str = "net/minecraft/world/item/equipment/ArmorType";
const EQUIPMENT_SLOT: &str = "net/minecraft/world/entity/EquipmentSlot";
const EQUIPMENT_SLOT_GROUP: &str = "net/minecraft/world/entity/EquipmentSlotGroup";
const TOOL_MATERIAL: &str = "net/minecraft/world/item/ToolMaterial";
const EQUIPMENT_ASSETS: &str = "net/minecraft/world/item/equipment/EquipmentAssets";
const BLOCK_TAGS: &str = "net/minecraft/tags/BlockTags";
const UNIT: &str = "net/minecraft/util/Unit";
const TOOLTIP_DISPLAY: &str = "net/minecraft/world/item/component/TooltipDisplay";
const BLOCK_ITEM_STATE_PROPERTIES: &str = "net/minecraft/world/item/component/BlockItemStateProperties";
const ITEM_ATTRIBUTE_MODIFIERS: &str = "net/minecraft/world/item/component/ItemAttributeModifiers";
const ITEM_LORE: &str = "net/minecraft/world/item/component/ItemLore";
const POTION_CONTENTS: &str = "net/minecraft/world/item/alchemy/PotionContents";
const ITEM_USE_ANIMATION: &str = "net/minecraft/world/item/ItemUseAnimation";
const ROTATED_PILLAR: &str = "net/minecraft/world/level/block/RotatedPillarBlock";
const LAYERED_CAULDRON: &str = "net/minecraft/world/level/block/LayeredCauldronBlock";
const HOLDER: &str = "net/minecraft/core/Holder$Reference";
const RC: &str = "net/minecraft/resources/ResourceKey";
const TAG_KEY: &str = "net/minecraft/tags/TagKey";
const MAP_COLOR: &str = "net/minecraft/world/level/material/MapColor";
const DOUBLE_BLOCK_HALF: &str = "net/minecraft/world/level/block/state/properties/DoubleBlockHalf";
const BIOME_PRECIPITATION: &str = "net/minecraft/world/level/biome/Biome$Precipitation";
const WOOD_TYPE: &str = "net/minecraft/world/level/block/state/properties/WoodType";
const BLOCK_SET_TYPE: &str = "net/minecraft/world/level/block/state/properties/BlockSetType";

pub(super) fn boxed(vm: &mut Vm, class: &str, value: Value) -> Result<Value> {
    let o = vm.alloc(class)?;
    vm.set(o, "#value", value)?;
    Ok(o)
}
pub(super) fn boxed_bool(vm: &mut Vm, value: bool) -> Result<Value> {
    boxed(vm, "java/lang/Boolean", I(value as i32))
}
pub(super) fn boxed_int(vm: &mut Vm, value: i32) -> Result<Value> {
    boxed(vm, "java/lang/Integer", I(value))
}
fn identifier(vm: &mut Vm, id: &str) -> Result<Value> {
    vm.intern(ID, id)
}
fn intern_id(vm: &mut Vm, class: &str, id: &str) -> Result<Value> {
    let v = vm.intern(class, id)?;
    if vm.obj(v)?.get("#id").is_none() {
        let ident = identifier(vm, id)?;
        vm.set(v, "#id", ident)?;
    }
    Ok(v)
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
fn property(vm: &mut Vm, class: &str, name: &str, default: Option<Value>) -> Result<Value> {
    let prop = vm.intern(class, name)?;
    if vm.obj(prop)?.get("#name").is_none() {
        let text = vm.string(name)?;
        vm.set(prop, "#name", text)?;
    }
    if vm.obj(prop)?.get("#default").is_none() {
        let value = match default {
            Some(v) => v,
            None if class == BOOL_PROP => boxed_bool(vm, false)?,
            None if class == INT_PROP => boxed_int(vm, 0)?,
            None => Null,
        };
        vm.set(prop, "#default", value)?;
    }
    Ok(prop)
}
fn enum_property(vm: &mut Vm, name: &str, enum_class: &str, values: &[&str], default: &str) -> Result<Value> {
    let prop = vm.intern(ENUM_PROP, name)?;
    if vm.obj(prop)?.get("#name").is_none() {
        let text = vm.string(name)?;
        vm.set(prop, "#name", text)?;
    }
    if vm.obj(prop)?.get("#values").is_none() {
        let mut vals = Vec::new();
        for value in values {
            let v = vm.intern(enum_class, value)?;
            vals.push(v);
        }
        let list = vm.sequence("java/util/List", &vals)?;
        vm.set(prop, "#values", list)?;
    }
    if vm.obj(prop)?.get("#default").is_none() {
        let d = vm.intern(enum_class, default)?;
        vm.set(prop, "#default", d)?;
    }
    Ok(prop)
}
fn int_property(vm: &mut Vm, name: &str, min: i32, max: i32, default: i32) -> Result<Value> {
    let prop = vm.intern(INT_PROP, name)?;
    if vm.obj(prop)?.get("#name").is_none() {
        let text = vm.string(name)?;
        vm.set(prop, "#name", text)?;
    }
    if vm.obj(prop)?.get("#min").is_none() {
        vm.set(prop, "#min", I(min))?;
        vm.set(prop, "#max", I(max))?;
    }
    if vm.obj(prop)?.get("#default").is_none() {
        let d = boxed_int(vm, default)?;
        vm.set(prop, "#default", d)?;
    }
    Ok(prop)
}
pub(super) fn property_name(vm: &Vm, prop: Value) -> Result<String> {
    if let Some(name) = vm.obj(prop)?.get("#name") {
        return Ok(vm.text(name)?.to_owned());
    }
    Ok(vm.text(prop)?.to_owned())
}
pub(super) fn property_default(vm: &mut Vm, prop: Value) -> Result<Value> {
    if let Some(v) = vm.obj(prop)?.get("#default") {
        return Ok(v);
    }
    match vm.kind(prop)? {
        BOOL_PROP => boxed_bool(vm, false),
        INT_PROP => {
            let min = vm.obj(prop)?.get("#min").and_then(|v| v.int().ok()).unwrap_or(0);
            boxed_int(vm, min)
        }
        ENUM_PROP => Ok(vm
            .obj(prop)?
            .get("#values")
            .and_then(|v| vm.obj(v).ok())
            .and_then(|o| o.elements.first().copied())
            .unwrap_or(Null)),
        _ => Ok(Null),
    }
}
pub(super) fn property_values(vm: &mut Vm, prop: Value) -> Result<Vec<Value>> {
    if let Some(list) = vm.obj(prop)?.get("#values") {
        return Ok(vm.obj(list)?.elements.clone());
    }
    match vm.kind(prop)? {
        BOOL_PROP => {
            let __t1 = boxed_bool(vm, false)?;
            Ok(vec![boxed_bool(vm, true)?, __t1])
        },
        INT_PROP => {
            let min = vm.obj(prop)?.get("#min").and_then(|v| v.int().ok()).unwrap_or(0);
            let max = vm.obj(prop)?.get("#max").and_then(|v| v.int().ok()).unwrap_or(min);
            let mut values = Vec::new();
            for i in min..=max.min(min.saturating_add(255)) {
                values.push(boxed_int(vm, i)?);
            }
            Ok(values)
        }
        _ => Ok(Vec::new()),
    }
}
pub(super) fn set_property(vm: &mut Vm, state: Value, prop: Value, value: Value) -> Result<()> {
    vm.set(state, &format!("#p{}", prop.id()?), value)
}
pub(super) fn get_property(vm: &mut Vm, state: Value, prop: Value) -> Result<Value> {
    if let Some(v) = vm.obj(state)?.get(&format!("#p{}", prop.id()?)) {
        return Ok(v);
    }
    property_default(vm, prop)
}
fn make_state(vm: &mut Vm, def: Value, kind: &str) -> Result<Value> {
    let owner = at(vm, def, "#owner")?;
    let state = vm.alloc(if kind == "fluid" { FLUID_STATE } else { BLOCK_STATE })?;
    vm.set(state, "#owner", owner)?;
    if kind == "fluid" {
        vm.set(state, "#fluid", owner)?;
    } else {
        vm.set(state, "#block", owner)?;
    }
    let props = vm
        .obj(def)?
        .get("#properties")
        .and_then(|v| vm.obj(v).ok())
        .map(|o| o.elements.clone())
        .unwrap_or_default();
    for &prop in &props {
        let value = property_default(vm, prop)?;
        set_property(vm, state, prop, value)?;
    }
    let list = vm.sequence("java/util/List", &props)?;
    vm.set(state, "#properties", list)?;
    Ok(state)
}
pub(super) fn init_block(h: &mut Host, vm: &mut Vm, o: Value) -> Result<()> {
    if vm.obj(o)?.get("stateDefinition").is_some() {
        return Ok(());
    }
    let builder = vm.alloc(BUILDER)?;
    vm.set(builder, "#owner", o)?;
    let __t1 = vm.string("block")?;
    vm.set(builder, "#kind", __t1)?;
    let empty = vm.sequence("java/util/List", &[])?;
    vm.set(builder, "#properties", empty)?;
    vm.call(
        h,
        o,
        &Method::new(
            BLOCK,
            "createBlockStateDefinition",
            "(Lnet/minecraft/world/level/block/state/StateDefinition$Builder;)V",
        ),
        &[builder],
    )?;
    let def = vm.alloc(DEF)?;
    vm.set(def, "#owner", o)?;
    let __t2 = vm.string("block")?;
    vm.set(def, "#kind", __t2)?;
    let props = at(vm, builder, "#properties")?;
    vm.set(def, "#properties", props)?;
    vm.set(o, "stateDefinition", def)?;
    let state = make_state(vm, def, "block")?;
    vm.set(o, "#state", state)?;
    Ok(())
}
pub(super) fn init_fluid(h: &mut Host, vm: &mut Vm, o: Value) -> Result<()> {
    if vm.obj(o)?.get("stateDefinition").is_some() {
        return Ok(());
    }
    let builder = vm.alloc(BUILDER)?;
    vm.set(builder, "#owner", o)?;
    let __t3 = vm.string("fluid")?;
    vm.set(builder, "#kind", __t3)?;
    let empty = vm.sequence("java/util/List", &[])?;
    vm.set(builder, "#properties", empty)?;
    vm.call(
        h,
        o,
        &Method::new(
            FLUID,
            "createFluidStateDefinition",
            "(Lnet/minecraft/world/level/block/state/StateDefinition$Builder;)V",
        ),
        &[builder],
    )?;
    let def = vm.alloc(DEF)?;
    vm.set(def, "#owner", o)?;
    let __t4 = vm.string("fluid")?;
    vm.set(def, "#kind", __t4)?;
    let props = at(vm, builder, "#properties")?;
    vm.set(def, "#properties", props)?;
    vm.set(o, "stateDefinition", def)?;
    let state = make_state(vm, def, "fluid")?;
    vm.set(o, "#state", state)?;
    let holder = vm.alloc(HOLDER)?;
    vm.set(holder, "#value", o)?;
    vm.set(o, "#holder", holder)?;
    Ok(())
}
fn add_property(vm: &mut Vm, builder: Value, prop: Value) -> Result<()> {
    let list = at(vm, builder, "#properties")?;
    if !vm.obj(list)?.elements.contains(&prop) {
        vm.reserve(32)?;
        vm.obj_mut(list)?.elements.push(prop);
    }
    Ok(())
}
fn holder_field(vm: &mut Vm, owner: &str, name: &str, inner: &str) -> Result<Value> {
    let id = format!("minecraft:{}", name.to_ascii_lowercase());
    let value = intern_id(vm, inner, &id)?;
    let holder = vm.intern(HOLDER, &format!("{owner}.{name}"))?;
    if vm.obj(holder)?.get("#value").is_none() {
        vm.set(holder, "#value", value)?;
    }
    Ok(holder)
}
fn enum_field(vm: &mut Vm, class: &str, name: &str, ordinal: usize) -> Result<Value> {
    let v = vm.intern(class, name)?;
    if vm.obj(v)?.get("#name").is_none() {
        let text = vm.string(name)?;
        vm.set(v, "#name", text)?;
        vm.set(v, "#ordinal", I(ordinal as i32))?;
    }
    Ok(v)
}
fn effect_id(vm: &Vm, effect: Value) -> String {
    if let Ok(o) = vm.obj(effect) {
        if let Some(id) = o.get("#id") {
            if let Ok(s) = vm.text(id) {
                return s.to_owned();
            }
        }
    }
    vm.text(effect).map(str::to_owned).unwrap_or_default()
}
fn effect_description(vm: &Vm, effect: Value) -> String {
    let id = effect_id(vm, effect);
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id.as_str()));
    format!("effect.{ns}.{}", path.replace('/', "."))
}
pub(super) fn field(vm: &mut Vm, m: &Method) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let n = m.name.as_str();
    let v = match (c, n) {
        (BLOCK_PROPERTIES, "FALLING") => {
            let __t1 = boxed_bool(vm, false)?;
            property(vm, BOOL_PROP, "FALLING", Some(__t1))?
        },
        (BLOCK_PROPERTIES, "LEVEL") => int_property(vm, "LEVEL", 0, 15, 0)?,
        (BLOCK_PROPERTIES, "LEVEL_1_8") => int_property(vm, "LEVEL_1_8", 1, 8, 1)?,
        (BLOCK_PROPERTIES, "LEVEL_CAULDRON") => int_property(vm, "LEVEL_CAULDRON", 1, 3, 1)?,
        (BLOCK_PROPERTIES, "AXIS") => enum_property(vm, "AXIS", "net/minecraft/core/Direction$Axis", &["X", "Y", "Z"], "Y")?,
        (BLOCK_PROPERTIES, _) => {
            let class = class(&m.desc)?;
            let prop = vm.intern(class, n)?;
            if vm.obj(prop)?.get("#name").is_none() {
                let text = vm.string(n)?;
                vm.set(prop, "#name", text)?;
            }
            prop
        }
        (FLOWING | "net/minecraft/world/level/material/WaterFluid"
            | "net/minecraft/world/level/material/LavaFluid", "FALLING") => {
            let __t2 = boxed_bool(vm, false)?;
            property(vm, BOOL_PROP, "FALLING", Some(__t2))?
        },
        (FLOWING | "net/minecraft/world/level/material/WaterFluid"
            | "net/minecraft/world/level/material/LavaFluid", "LEVEL") => {
            int_property(vm, "LEVEL", 0, 15, 0)?
        },
        (LIQUID, "LEVEL") => int_property(vm, "LEVEL", 0, 15, 0)?,
        (ROTATED_PILLAR, "AXIS") => enum_property(vm, "AXIS", "net/minecraft/core/Direction$Axis", &["X", "Y", "Z"], "Y")?,
        ("net/minecraft/world/level/block/DoublePlantBlock", "HALF") => {
            enum_property(vm, "HALF", DOUBLE_BLOCK_HALF, &["LOWER", "UPPER"], "LOWER")?
        }
        ("net/minecraft/core/cauldron/CauldronInteractions", _) => {
            vm.intern("net/minecraft/core/cauldron/CauldronInteraction$Dispatcher", n)?
        }
        ("net/minecraft/world/level/block/DispenserBlock", "DISPENSER_REGISTRY") => {
            let map = vm.intern("java/util/Map", "DISPENSER_REGISTRY")?;
            if vm.obj(map)?.elements.is_empty() {
                let name = vm.string("dispenser")?;
                vm.set(map, "#registry", name)?;
            }
            map
        }
        (WOOD_TYPE, _) => {
            let v = vm.intern(WOOD_TYPE, n)?;
            if vm.obj(v)?.get("#name").is_none() {
                let name = vm.string(&n.to_ascii_lowercase())?;
                vm.set(v, "#name", name)?;
                let set = vm.intern(BLOCK_SET_TYPE, n)?;
                vm.set(v, "#setType", set)?;
                let sound = vm.intern("net/minecraft/world/level/block/SoundType", "WOOD")?;
                vm.set(v, "#soundType", sound)?;
                vm.set(v, "#hangingSignSoundType", sound)?;
            }
            v
        }
        (BLOCK_SET_TYPE, _) => vm.intern(BLOCK_SET_TYPE, n)?,
        (BIOME_PRECIPITATION, _) => {
            let ordinal = match n {
                "NONE" => 0,
                "RAIN" => 1,
                "SNOW" => 2,
                _ => 0,
            };
            enum_field(vm, BIOME_PRECIPITATION, n, ordinal)?
        }
        (DOUBLE_BLOCK_HALF, _) => {
            let ordinal = match n {
                "UPPER" => 0,
                "LOWER" => 1,
                _ => 0,
            };
            enum_field(vm, DOUBLE_BLOCK_HALF, n, ordinal)?
        }
        (MAP_COLOR, _) => {
            let v = vm.intern(MAP_COLOR, n)?;
            if vm.obj(v)?.get("col").is_none() {
                vm.set(v, "col", I(0))?;
                vm.set(v, "id", I(0))?;
            }
            v
        }
        (LAYERED_CAULDRON, "LEVEL") => int_property(vm, "LEVEL_CAULDRON", 1, 3, 1)?,
        (BLOCKS, _) => {
            let id = format!("minecraft:{}", n.to_ascii_lowercase());
            intern_id(vm, BLOCK, &id)?
        }
        (BLOCK_ENTITY_TYPES, _) => {
            let id = format!("minecraft:{}", n.to_ascii_lowercase());
            let ty = intern_id(vm, BLOCK_ENTITY_TYPE, &id)?;
            if vm.obj(ty)?.get("#blocks").is_none() {
                let blocks = vm.sequence("java/util/List", &[])?;
                vm.set(ty, "#blocks", blocks)?;
            }
            ty
        }
        (FLUIDS, _) => {
            let id = format!("minecraft:{}", n.to_ascii_lowercase());
            let class = class(&m.desc)?;
            let fluid = intern_id(vm, class, &id)?;
            let (source, flowing) = match n {
                "WATER" => ("minecraft:water", "minecraft:flowing_water"),
                "FLOWING_WATER" => ("minecraft:water", "minecraft:flowing_water"),
                "LAVA" => ("minecraft:lava", "minecraft:flowing_lava"),
                "FLOWING_LAVA" => ("minecraft:lava", "minecraft:flowing_lava"),
                _ => ("minecraft:empty", "minecraft:empty"),
            };
            let flow_class = if n == "EMPTY" { FLUID } else { FLOWING };
            let source = vm.intern(flow_class, source)?;
            let flowing = vm.intern(flow_class, flowing)?;
            if vm.obj(fluid)?.get("#source").is_none() {
                vm.set(fluid, "#source", source)?;
                vm.set(fluid, "#flowing", flowing)?;
            }
            fluid
        }
        (GAME_RULE_CATEGORY, _) => {
            let id = format!("minecraft:{}", n.to_ascii_lowercase());
            intern_id(vm, GAME_RULE_CATEGORY, &id)?
        }
        (ATTRIBUTES, _) => holder_field(vm, ATTRIBUTES, n, ATTRIBUTE)?,
        (MOB_EFFECTS, _) => holder_field(vm, MOB_EFFECTS, n, MOB_EFFECT)?,
        (MOB_EFFECT_CATEGORY, _) => {
            let ordinal = match n {
                "BENEFICIAL" => 0,
                "HARMFUL" => 1,
                "NEUTRAL" => 2,
                _ => 0,
            };
            enum_field(vm, MOB_EFFECT_CATEGORY, n, ordinal)?
        }
        (POTIONS, _) => holder_field(vm, POTIONS, n, POTION)?,
        (MAP_DECORATION_TYPES, _) => holder_field(vm, MAP_DECORATION_TYPES, n, MAP_DECORATION_TYPE)?,
        (PARTICLE_TYPES, _) => {
            let id = format!("minecraft:{}", n.to_ascii_lowercase());
            let class = class(&m.desc)?;
            let p = intern_id(vm, class, &id)?;
            if vm.obj(p)?.get("#overrideLimiter").is_none() {
                vm.set(p, "#overrideLimiter", I(0))?;
            }
            p
        }
        (SPAWN_PLACEMENT_TYPES, _) => vm.intern(SPAWN_PLACEMENT_TYPE, n)?,
        (HEIGHTMAP_TYPES, _) => vm.intern(HEIGHTMAP_TYPES, n)?,
        (FOODS, _) => vm.intern(FOOD_PROPERTIES, n)?,
        (CONSUMABLES, _) => vm.intern(CONSUMABLE, n)?,
        (ARMOR_MATERIALS, _) => {
            let mat = vm.intern(ARMOR_MATERIAL, n)?;
            if vm.obj(mat)?.get("#enchantmentValue").is_none() {
                vm.set(mat, "#durability", I(0))?;
                let __t5 = vm.sequence("java/util/Map", &[])?;
                vm.set(mat, "#defense", __t5)?;
                vm.set(mat, "#enchantmentValue", I(0))?;
                let sound = vm.intern("net/minecraft/sounds/SoundEvent", "minecraft:item.armor.equip_generic")?;
                let holder = vm.alloc(HOLDER)?;
                vm.set(holder, "#value", sound)?;
                vm.set(mat, "#equipSound", holder)?;
                vm.set(mat, "#toughness", F(0.0))?;
                vm.set(mat, "#knockbackResistance", F(0.0))?;
                vm.set(mat, "#repairIngredient", Null)?;
                vm.set(mat, "#assetId", Null)?;
            }
            mat
        }
        (ARMOR_TYPE, _) => {
            let names = ["HELMET", "CHESTPLATE", "LEGGINGS", "BOOTS", "BODY"];
            let ordinal = names.iter().position(|x| *x == n).unwrap_or(0);
            enum_field(vm, ARMOR_TYPE, n, ordinal)?
        }
        (EQUIPMENT_SLOT, _) => {
            let names = ["MAINHAND", "OFFHAND", "FEET", "LEGS", "CHEST", "HEAD", "BODY", "SADDLE"];
            let ordinal = names.iter().position(|x| *x == n).unwrap_or(0);
            enum_field(vm, EQUIPMENT_SLOT, n, ordinal)?
        }
        (EQUIPMENT_SLOT_GROUP, _) => {
            let names = ["ANY", "MAINHAND", "OFFHAND", "HAND", "FEET", "LEGS", "CHEST", "HEAD", "ARMOR", "BODY", "SADDLE"];
            let ordinal = names.iter().position(|x| *x == n).unwrap_or(0);
            enum_field(vm, EQUIPMENT_SLOT_GROUP, n, ordinal)?
        }
        (ITEM_USE_ANIMATION, _) => {
            let names = ["NONE", "EAT", "DRINK", "BLOCK", "BOW", "SPEAR", "CROSSBOW", "SPYGLASS", "TOOT_HORN", "BRUSH", "BUNDLE"];
            let ordinal = names.iter().position(|x| *x == n).unwrap_or(0);
            enum_field(vm, ITEM_USE_ANIMATION, n, ordinal)?
        }
        (TOOL_MATERIAL, _) => {
            let mat = vm.intern(TOOL_MATERIAL, n)?;
            if vm.obj(mat)?.get("#durability").is_none() {
                vm.set(mat, "#durability", I(0))?;
                vm.set(mat, "#speed", F(0.0))?;
                vm.set(mat, "#attackDamageBonus", F(0.0))?;
                vm.set(mat, "#enchantmentValue", I(0))?;
                vm.set(mat, "#incorrectBlocksForDrops", Null)?;
                vm.set(mat, "#repairItems", Null)?;
            }
            mat
        }
        (EQUIPMENT_ASSETS, _) => {
            let id = format!("minecraft:{}", n.to_ascii_lowercase());
            let key = vm.intern(RC, &id)?;
            if vm.obj(key)?.get("#id").is_none() {
                let ident = identifier(vm, &id)?;
                vm.set(key, "#id", ident)?;
                vm.set(key, "#registryName", ident)?;
            }
            key
        }
        (BLOCK_TAGS, _) => {
            let id = format!("minecraft:{}", n.to_ascii_lowercase());
            let tag = vm.intern(TAG_KEY, &id)?;
            if vm.obj(tag)?.get("#id").is_none() {
                let ident = identifier(vm, &id)?;
                vm.set(tag, "#id", ident)?;
            }
            tag
        }
        (UNIT, "INSTANCE") => vm.intern(UNIT, "INSTANCE")?,
        (TOOLTIP_DISPLAY, "DEFAULT") => {
            let v = vm.intern(TOOLTIP_DISPLAY, "DEFAULT")?;
            if vm.obj(v)?.get("#hideTooltip").is_none() {
                vm.set(v, "#hideTooltip", I(0))?;
                let __t6 = vm.sequence("java/util/Set", &[])?;
                vm.set(v, "#hiddenComponents", __t6)?;
            }
            v
        }
        (BLOCK_ITEM_STATE_PROPERTIES, "EMPTY") => {
            let v = vm.intern(BLOCK_ITEM_STATE_PROPERTIES, "EMPTY")?;
            if vm.obj(v)?.get("#properties").is_none() {
                let __t7 = vm.sequence("java/util/Map", &[])?;
                vm.set(v, "#properties", __t7)?;
            }
            v
        }
        (ITEM_ATTRIBUTE_MODIFIERS, "EMPTY") => {
            let v = vm.intern(ITEM_ATTRIBUTE_MODIFIERS, "EMPTY")?;
            if vm.obj(v)?.get("#modifiers").is_none() {
                let __t8 = vm.sequence("java/util/List", &[])?;
                vm.set(v, "#modifiers", __t8)?;
            }
            v
        }
        (ITEM_LORE, "EMPTY") => {
            let v = vm.intern(ITEM_LORE, "EMPTY")?;
            if vm.obj(v)?.get("#lines").is_none() {
                let __t9 = vm.sequence("java/util/List", &[])?;
                vm.set(v, "#lines", __t9)?;
                let __t10 = vm.sequence("java/util/List", &[])?;
                vm.set(v, "#styledLines", __t10)?;
            }
            v
        }
        (POTION_CONTENTS, "EMPTY") => {
            let v = vm.intern(POTION_CONTENTS, "EMPTY")?;
            if vm.obj(v)?.get("#potion").is_none() {
                let __t11 = vm.alloc("java/util/Optional")?;
                vm.set(v, "#potion", __t11)?;
                let __t12 = vm.alloc("java/util/Optional")?;
                vm.set(v, "#customColor", __t12)?;
                let __t13 = vm.sequence("java/util/List", &[])?;
                vm.set(v, "#customEffects", __t13)?;
                let __t14 = vm.alloc("java/util/Optional")?;
                vm.set(v, "#customName", __t14)?;
            }
            v
        }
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
        (BLOCK | LIQUID, "<init>", args)
            if m.desc.ends_with("Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;)V") =>
        {
            if let Some(props) = args.last() {
                vm.set(o, "#props", *props)?;
            }
            if c == LIQUID && !args.is_empty() {
                vm.set(o, "#fluid", args[0])?;
            }
            init_block(h, vm, o)?;
            Void
        }
        (FLUID | FLOWING | "net/minecraft/world/level/material/WaterFluid"
            | "net/minecraft/world/level/material/LavaFluid"
            | "net/minecraft/world/level/material/EmptyFluid", "<init>", []) => {
            init_fluid(h, vm, o)?;
            Void
        }
        (_, "createBlockStateDefinition", [_])
            if c.starts_with("net/minecraft/world/level/block/") =>
        {
            Void
        }
        (LIQUID, "createBlockStateDefinition", [builder]) => {
            let level = int_property(vm, "LEVEL", 0, 15, 0)?;
            add_property(vm, *builder, level)?;
            Void
        }
        (FLUID, "createFluidStateDefinition", [_]) => Void,
        (FLOWING | "net/minecraft/world/level/material/WaterFluid"
            | "net/minecraft/world/level/material/LavaFluid", "createFluidStateDefinition", [builder]) => {
            let __t3 = boxed_bool(vm, false)?;
            let falling = property(vm, BOOL_PROP, "FALLING", Some(__t3))?;
            add_property(vm, *builder, falling)?;
            Void
        }
        (FLUID, "registerDefaultState", [state]) => {
            vm.set(o, "#state", *state)?;
            Void
        }
        (FLUID, "defaultFluidState", []) => {
            if let Some(state) = vm.obj(o)?.get("#state") {
                state
            } else {
                let def = vm.alloc(DEF)?;
                vm.set(def, "#owner", o)?;
                let __t15 = vm.string("fluid")?;
                vm.set(def, "#kind", __t15)?;
                let __t16 = vm.sequence("java/util/List", &[])?;
                vm.set(def, "#properties", __t16)?;
                let state = make_state(vm, def, "fluid")?;
                vm.set(o, "#state", state)?;
                state
            }
        }
        (FLUID, "getStateDefinition", []) => {
            if let Some(def) = vm.obj(o)?.get("stateDefinition") {
                def
            } else {
                let def = vm.alloc(DEF)?;
                vm.set(def, "#owner", o)?;
                let __t17 = vm.string("fluid")?;
                vm.set(def, "#kind", __t17)?;
                let __t18 = vm.sequence("java/util/List", &[])?;
                vm.set(def, "#properties", __t18)?;
                vm.set(o, "stateDefinition", def)?;
                def
            }
        }
        (FLUID, "builtInRegistryHolder", []) => {
            if let Some(holder) = vm.obj(o)?.get("#holder") {
                holder
            } else {
                let holder = vm.alloc(HOLDER)?;
                vm.set(holder, "#value", o)?;
                vm.set(o, "#holder", holder)?;
                holder
            }
        }
        (FLUID, "isSame", [other]) => I((o == *other) as i32),
        (FLUID, "isEmpty", []) => {
            let empty = vm.kind(o)? == "net/minecraft/world/level/material/EmptyFluid"
                || vm.text(o)? == "minecraft:empty";
            I(empty as i32)
        }
        (FLUID, "getPickupSound", []) => vm.alloc("java/util/Optional")?,
        (FLUID, "getBucket", []) => {
            let id = match vm.text(o)? {
                "minecraft:water" | "minecraft:flowing_water" => "minecraft:water_bucket",
                "minecraft:lava" | "minecraft:flowing_lava" => "minecraft:lava_bucket",
                _ => "minecraft:air",
            };
            vm.intern("net/minecraft/world/item/Item", id)?
        }
        (FLOWING, "getSource", []) => vm.obj(o)?.get("#source").unwrap_or(o),
        (FLOWING, "getFlowing", []) => vm.obj(o)?.get("#flowing").unwrap_or(o),
        (FLOWING, "getSource", [falling]) => {
            let source = vm.call(
                h,
                o,
                &Method::new(FLOWING, "getSource", "()Lnet/minecraft/world/level/material/Fluid;"),
                &[],
            )?;
            let state = vm.call(
                h,
                source,
                &Method::new(FLUID, "defaultFluidState", "()Lnet/minecraft/world/level/material/FluidState;"),
                &[],
            )?;
            let __t4 = boxed_bool(vm, false)?;
            let prop = property(vm, BOOL_PROP, "FALLING", Some(__t4))?;
            let value = boxed_bool(vm, falling.boolean()?)?;
            set_property(vm, state, prop, value)?;
            state
        }
        (FLOWING, "getFlowing", [level, falling]) => {
            let flowing = vm.call(
                h,
                o,
                &Method::new(FLOWING, "getFlowing", "()Lnet/minecraft/world/level/material/Fluid;"),
                &[],
            )?;
            let state = vm.call(
                h,
                flowing,
                &Method::new(FLUID, "defaultFluidState", "()Lnet/minecraft/world/level/material/FluidState;"),
                &[],
            )?;
            let level_prop = int_property(vm, "LEVEL", 0, 15, 0)?;
            let __t5 = boxed_bool(vm, false)?;
            let falling_prop = property(vm, BOOL_PROP, "FALLING", Some(__t5))?;
            let __t6 = boxed_int(vm, level.int()?)?;
            set_property(vm, state, level_prop, __t6)?;
            let __t7 = boxed_bool(vm, falling.boolean()?)?;
            set_property(vm, state, falling_prop, __t7)?;
            state
        }
        (FLOWING, "getLegacyLevel", [state]) => {
            let source = vm.call(
                h,
                *state,
                &Method::new(FLUID_STATE, "isSource", "()Z"),
                &[],
            )?;
            if source.boolean()? {
                I(0)
            } else {
                let amount = vm.call(
                    h,
                    *state,
                    &Method::new(FLUID_STATE, "getAmount", "()I"),
                    &[],
                )?;
                let __t8 = boxed_bool(vm, false)?;
                let falling_prop = property(vm, BOOL_PROP, "FALLING", Some(__t8))?;
                let falling = vm.call(
                    h,
                    *state,
                    &Method::new(
                        FLUID_STATE,
                        "getValue",
                        "(Lnet/minecraft/world/level/block/state/properties/Property;)Ljava/lang/Comparable;",
                    ),
                    &[falling_prop],
                )?;
                let amount = amount.int()?.min(8);
                I(8 - amount + if falling.boolean()? { 8 } else { 0 })
            }
        }
        (FLUID_STATE, "getType", []) => at(vm, o, "#fluid")?,
        (FLUID_STATE, "isSource", []) => {
            let fluid = at(vm, o, "#fluid")?;
            vm.call(
                h,
                fluid,
                &Method::new(FLUID, "isSource", "(Lnet/minecraft/world/level/material/FluidState;)Z"),
                &[o],
            )?
        }
        (FLUID_STATE, "getAmount", []) => {
            let fluid = at(vm, o, "#fluid")?;
            vm.call(
                h,
                fluid,
                &Method::new(FLUID, "getAmount", "(Lnet/minecraft/world/level/material/FluidState;)I"),
                &[o],
            )?
        }
        (FLUID_STATE, "isEmpty", []) => {
            let fluid = at(vm, o, "#fluid")?;
            vm.call(h, fluid, &Method::new(FLUID, "isEmpty", "()Z"), &[])?
        }
        (FLUID_STATE, "isSourceOfType", [fluid]) => {
            let ty = at(vm, o, "#fluid")?;
            let source = vm.call(h, o, &Method::new(FLUID_STATE, "isSource", "()Z"), &[])?;
            I((ty == *fluid && source.boolean()?) as i32)
        }
        (FLUID_STATE, "isFull", []) => {
            let amount = vm.call(h, o, &Method::new(FLUID_STATE, "getAmount", "()I"), &[])?;
            I((amount.int()? >= 8) as i32)
        }
        (FLUID_STATE, "typeHolder", []) => {
            let fluid = at(vm, o, "#fluid")?;
            let holder = vm.alloc(HOLDER)?;
            vm.set(holder, "#value", fluid)?;
            holder
        }
        (FLUID_STATE, "getOwnHeight", []) => {
            let fluid = at(vm, o, "#fluid")?;
            vm.call(
                h,
                fluid,
                &Method::new(FLUID, "getOwnHeight", "(Lnet/minecraft/world/level/material/FluidState;)F"),
                &[o],
            )?
        }
        (FLUID_STATE, "getHeight", [getter, pos]) => {
            let fluid = at(vm, o, "#fluid")?;
            vm.call(
                h,
                fluid,
                &Method::new(
                    FLUID,
                    "getHeight",
                    "(Lnet/minecraft/world/level/material/FluidState;Lnet/minecraft/world/level/BlockGetter;Lnet/minecraft/core/BlockPos;)F",
                ),
                &[o, *getter, *pos],
            )?
        }
        (FLUID_STATE, "createLegacyBlock", []) => {
            let fluid = at(vm, o, "#fluid")?;
            vm.call(
                h,
                fluid,
                &Method::new(
                    FLUID,
                    "createLegacyBlock",
                    "(Lnet/minecraft/world/level/material/FluidState;)Lnet/minecraft/world/level/block/state/BlockState;",
                ),
                &[o],
            )?
        }
        (FLUID, "isSource", _) => {
            let source = vm.obj(o)?.get("#source").is_some_and(|s| s == o);
            I(source as i32)
        }
        (FLUID, "getAmount", _) => I(8),
        (FLUID, "getOwnHeight", _) => F(0.0),
        (FLUID, "getHeight", _) => F(0.0),
        (FLUID, "createLegacyBlock", _) => {
            let block = vm.intern(BLOCK, "minecraft:air")?;
            let state = vm.alloc(BLOCK_STATE)?;
            vm.set(state, "#block", block)?;
            state
        }
        (BUILDER, "<init>", [owner]) => {
            vm.set(o, "#owner", *owner)?;
            let __t19 = vm.string("block")?;
            vm.set(o, "#kind", __t19)?;
            let __t20 = vm.sequence("java/util/List", &[])?;
            vm.set(o, "#properties", __t20)?;
            Void
        }
        (BUILDER, "add", [props]) => {
            for prop in vm.obj(*props)?.elements.clone() {
                add_property(vm, o, prop)?;
            }
            o
        }
        (BUILDER, "create", [_, _]) => {
            let def = vm.alloc(DEF)?;
            let __t9 = at(vm, o, "#owner")?;
            vm.set(def, "#owner", __t9)?;
            let __t10 = at(vm, o, "#kind")?;
            vm.set(def, "#kind", __t10)?;
            let __t11 = at(vm, o, "#properties")?;
            vm.set(def, "#properties", __t11)?;
            def
        }
        (DEF, "any", []) => {
            if let Some(state) = vm.obj(o)?.get("#any") {
                state
            } else {
                let kind = vm
                    .obj(o)?
                    .get("#kind")
                    .and_then(|v| vm.text(v).ok())
                    .unwrap_or("block")
                    .to_owned();
                let state = make_state(vm, o, &kind)?;
                vm.set(o, "#any", state)?;
                state
            }
        }
        (DEF, "getOwner", []) => at(vm, o, "#owner")?,
        (DEF, "getProperties", []) => at(vm, o, "#properties")?,
        (DEF, "getProperty", [name]) => {
            let want = vm.text(*name)?;
            let props = at(vm, o, "#properties")?;
            let mut found = Null;
            for prop in vm.obj(props)?.elements.clone() {
                if property_name(vm, prop)? == want {
                    found = prop;
                    break;
                }
            }
            found
        }
        (DEF, "getPossibleStates", []) => {
            let state = vm.call(h, o, &Method::new(DEF, "any", "()Lnet/minecraft/world/level/block/state/StateHolder;"), &[])?;
            vm.sequence("java/util/List", &[state])?
        }
        (DEF, "isSingletonState", []) => {
            let props = at(vm, o, "#properties")?;
            I((vm.obj(props)?.elements.len() <= 1) as i32)
        }
        (PROP, "getName", []) => {
            let name = property_name(vm, o)?;
            vm.string(&name)?
        }
        (PROP, "getPossibleValues", []) => {
            let values = property_values(vm, o)?;
            vm.sequence("java/util/List", &values)?
        }
        (BOOL_PROP, "create", [name]) => {
            let prop = vm.alloc(BOOL_PROP)?;
            vm.set(prop, "#name", *name)?;
            let __t12 = boxed_bool(vm, false)?;
            vm.set(prop, "#default", __t12)?;
            let __t13 = boxed_bool(vm, false)?;
            let __t14 = boxed_bool(vm, true)?;
            let values = vm.sequence("java/util/List", &[__t14, __t13])?;
            vm.set(prop, "#values", values)?;
            prop
        }
        (INT_PROP, "create", [name, I(min), I(max)]) if *min >= 0 && *max >= *min && *max - *min <= 255 => {
            let prop = vm.alloc(INT_PROP)?;
            vm.set(prop, "#name", *name)?;
            vm.set(prop, "#min", I(*min))?;
            vm.set(prop, "#max", I(*max))?;
            let __t15 = boxed_int(vm, *min)?;
            vm.set(prop, "#default", __t15)?;
            prop
        }
        (ENUM_PROP, "create", [name, class, ..]) => {
            let prop = vm.alloc(ENUM_PROP)?;
            vm.set(prop, "#name", *name)?;
            vm.set(prop, "#class", *class)?;
            let vals = if let Some(values) = a.get(2) {
                if vm.kind(*values).is_ok_and(|k| k.starts_with('[') || k == "java/util/List") {
                    vm.obj(*values)?.elements.clone()
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            let default = vals.first().copied().unwrap_or(Null);
            let __t21 = vm.sequence("java/util/List", &vals)?;
            vm.set(prop, "#values", __t21)?;
            vm.set(prop, "#default", default)?;
            prop
        }
        (STATE_HOLDER | BLOCK_STATE | FLUID_STATE, "getValue", [prop]) => get_property(vm, o, *prop)?,
        (STATE_HOLDER | BLOCK_STATE | FLUID_STATE, "setValue", [prop, value]) => {
            set_property(vm, o, *prop, *value)?;
            o
        }
        (STATE_HOLDER | BLOCK_STATE | FLUID_STATE, "hasProperty", [prop]) => {
            let props = vm.obj(o)?.get("#properties");
            let has = props.is_some_and(|list| {
                vm.obj(list)
                    .ok()
                    .is_some_and(|l| l.elements.contains(prop))
            });
            I(has as i32)
        }
        (BLOCK_STATE, "getBlock", []) => at(vm, o, "#block")?,
        (BLOCK_STATE, "is", [tag]) if vm.kind(*tag)? == TAG_KEY => {
            let block = at(vm, o, "#block")?;
            let block_id = vm
                .obj(block)?
                .get("#id")
                .and_then(|v| vm.text(v).ok())
                .map(str::to_owned)
                .unwrap_or_else(|| vm.text(block).unwrap_or("").to_owned());
            let tag_id = vm
                .obj(*tag)?
                .get("#id")
                .and_then(|v| vm.text(v).ok())
                .map(str::to_owned)
                .unwrap_or_else(|| vm.text(*tag).unwrap_or("").to_owned());
            let mut found = h.block_tags.get(&tag_id).is_some_and(|set| set.contains(&block_id));
            if !found {
                if let Some(tags) = vm.obj(block)?.get("#tags") {
                    found = tag_set_contains(vm, tags, &tag_id);
                }
            }
            I(found as i32)
        }
        (BLOCK_STATE, "is", [block, tag]) if vm.kind(*tag)? == TAG_KEY => {
            let actual = at(vm, o, "#block")?;
            if actual != *block {
                I(0)
            } else {
                let block_id = vm
                    .obj(actual)?
                    .get("#id")
                    .and_then(|v| vm.text(v).ok())
                    .map(str::to_owned)
                    .unwrap_or_else(|| vm.text(actual).unwrap_or("").to_owned());
                let tag_id = vm
                    .obj(*tag)?
                    .get("#id")
                    .and_then(|v| vm.text(v).ok())
                    .map(str::to_owned)
                    .unwrap_or_else(|| vm.text(*tag).unwrap_or("").to_owned());
                let mut found = h.block_tags.get(&tag_id).is_some_and(|set| set.contains(&block_id));
                if !found {
                    if let Some(tags) = vm.obj(actual)?.get("#tags") {
                        found = tag_set_contains(vm, tags, &tag_id);
                    }
                }
                I(found as i32)
            }
        }
        (BLOCK_STATE, "is", [block]) => I((at(vm, o, "#block")? == *block) as i32),
        (BLOCK_STATE, "isAir", []) => {
            let block = at(vm, o, "#block")?;
            I((vm.text(block).ok() == Some("minecraft:air")) as i32)
        }
        ("net/minecraft/world/effect/MobEffectInstance", "<init>", [effect, I(duration), ..]) => {
            vm.set(o, "#effect", *effect)?;
            vm.set(o, "#duration", I(*duration))?;
            if let Some(amplifier) = a.get(2) {
                vm.set(o, "#amplifier", *amplifier)?;
            }
            if let Some(ambient) = a.get(3) {
                vm.set(o, "#ambient", *ambient)?;
            }
            if let Some(visible) = a.get(4) {
                vm.set(o, "#visible", *visible)?;
            }
            if let Some(show_icon) = a.get(5) {
                vm.set(o, "#showIcon", *show_icon)?;
            }
            Void
        }
        ("net/minecraft/world/effect/MobEffectInstance", "getEffect", []) => at(vm, o, "#effect")?,
        ("net/minecraft/world/effect/MobEffectInstance", "getDuration", []) => at(vm, o, "#duration")?,
        ("net/minecraft/world/effect/MobEffectInstance", "getAmplifier", []) => vm.obj(o)?.get("#amplifier").unwrap_or(I(0)),
        ("net/minecraft/world/effect/MobEffectInstance", "isAmbient", []) => vm.obj(o)?.get("#ambient").unwrap_or(I(0)),
        ("net/minecraft/world/effect/MobEffectInstance", "isVisible", []) => vm.obj(o)?.get("#visible").unwrap_or(I(1)),
        ("net/minecraft/world/effect/MobEffectInstance", "showIcon", []) => vm.obj(o)?.get("#showIcon").unwrap_or(I(1)),
        ("net/minecraft/world/effect/MobEffectInstance", "mapDuration", [op]) => {
            let duration = vm.obj(o)?.get("#duration").unwrap_or(I(0)).int()?;
            let class = vm.kind(*op)?.to_owned();
            match vm.call(h, *op, &Method::new(&class, "applyAsInt", "(I)I"), &[I(duration)]) {
                Ok(v) => v,
                Err(_) => I(duration),
            }
        }
        ("net/minecraft/world/effect/MobEffectInstance", "endsWithin", [I(ticks)]) => {
            let duration = vm.obj(o)?.get("#duration").unwrap_or(I(0)).int()?;
            I((duration <= *ticks) as i32)
        }
        ("net/minecraft/world/effect/MobEffectInstance", "toString", []) => vm.string("MobEffectInstance")?,
        (POTION, "<init>", [name, effects]) => {
            vm.set(o, "#name", *name)?;
            vm.set(o, "#effects", *effects)?;
            Void
        }
        (POTION, "getName", []) => at(vm, o, "#name")?,
        (POTION, "getEffects", []) => at(vm, o, "#effects")?,
        (POTION, "getEffect", [effect]) => {
            let mut found = Null;
            if let Some(effects) = vm.obj(o)?.get("#effects") {
                for instance in vm.obj(effects)?.elements.clone() {
                    if vm.obj(instance)?.get("#effect") == Some(*effect) {
                        found = instance;
                        break;
                    }
                }
            }
            found
        }
        (POTION, "hasInstantEffect", []) => {
            let mut instant = false;
            if let Some(effects) = vm.obj(o)?.get("#effects") {
                for instance in vm.obj(effects)?.elements.clone() {
                    if let Some(effect) = vm.obj(instance)?.get("#effect") {
                        if vm.obj(effect)?.get("#instant") == Some(I(1)) || effect_id(vm, effect).contains("instant") {
                            instant = true;
                            break;
                        }
                    }
                }
            }
            I(instant as i32)
        }
        (POTION, "getBaseName", []) => at(vm, o, "#name")?,
        (POTION, "toString", []) => at(vm, o, "#name")?,
        (MOB_EFFECT, "<init>", [category, I(color), ..]) => {
            vm.set(o, "#category", *category)?;
            vm.set(o, "#color", I(*color))?;
            Void
        }
        (MOB_EFFECT, "getCategory", []) => at(vm, o, "#category")?,
        (MOB_EFFECT, "getColor", []) => at(vm, o, "#color")?,
        (MOB_EFFECT, "isBeneficial", []) => {
            let category = at(vm, o, "#category")?;
            I((vm.text(category).ok() == Some("BENEFICIAL")) as i32)
        }
        (MOB_EFFECT, "isInstantaneous", []) => {
            let instant = vm.obj(o)?.get("#instant").map(|v| v == I(1)).unwrap_or_else(|| effect_id(vm, o).contains("instant"));
            I(instant as i32)
        }
        (MOB_EFFECT, "getDescriptionId", []) => {
            let desc = effect_description(vm, o);
            vm.string(&desc)?
        }
        (MOB_EFFECT, "getDisplayName", []) => {
            let desc = effect_description(vm, o);
            vm.named("net/minecraft/network/chat/MutableComponent", &desc)?
        }
        (MOB_EFFECT, "addAttributeModifier", _) => o,
        (MOB_EFFECT, "setBlendDuration", _) => o,
        (MOB_EFFECT, "withSoundOnAdded", _) => o,
        (MOB_EFFECT, "requiredFeatures", _) => o,
        (MOB_EFFECT, "createModifiers" | "removeAttributeModifiers" | "addAttributeModifiers" | "onEffectStarted" | "onEffectAdded" | "onMobRemoved" | "onMobHurt", _) => Void,
        (MOB_EFFECT, "applyEffectTick" | "shouldApplyEffectTickThisTick", _) => I(0),
        (MOB_EFFECT, "createParticleOptions", _) => Null,
        (MAP_COLOR, "byId", [I(id)]) => {
            if *id == 0 {
                vm.intern(MAP_COLOR, "NONE")?
            } else {
                let v = vm.intern(MAP_COLOR, &format!("BY_ID_{id}"))?;
                vm.set(v, "id", I(*id))?;
                vm.set(v, "col", I(0))?;
                v
            }
        }
        (WOOD_TYPE, "<init>", [name, set_type, ..]) => {
            vm.set(o, "#name", *name)?;
            vm.set(o, "#setType", *set_type)?;
            if let Some(sound) = a.get(2) {
                vm.set(o, "#soundType", *sound)?;
            }
            if let Some(sound) = a.get(3) {
                vm.set(o, "#hangingSignSoundType", *sound)?;
            }
            if let Some(sound) = a.get(4) {
                vm.set(o, "#fenceGateClose", *sound)?;
            }
            if let Some(sound) = a.get(5) {
                vm.set(o, "#fenceGateOpen", *sound)?;
            }
            Void
        }
        (WOOD_TYPE, "name" | "toString", []) => at(vm, o, "#name")?,
        (WOOD_TYPE, "setType", []) => at(vm, o, "#setType")?,
        (WOOD_TYPE, "soundType", []) => at(vm, o, "#soundType")?,
        (WOOD_TYPE, "hangingSignSoundType", []) => at(vm, o, "#hangingSignSoundType")?,
        (WOOD_TYPE, "fenceGateClose" | "fenceGateOpen", []) => {
            let key = if n == "fenceGateClose" { "#fenceGateClose" } else { "#fenceGateOpen" };
            if let Some(v) = vm.obj(o)?.get(key) {
                v
            } else {
                vm.intern("net/minecraft/sounds/SoundEvent", "minecraft:block.fence_gate.close")?
            }
        }
        (_, n, []) if c.contains("/mixin/") && n.ends_with("$getItems") => {
            if let Some(map) = vm.obj(o)?.get("#items") {
                map
            } else {
                let map = vm.sequence("java/util/Map", &[])?;
                vm.set(o, "#items", map)?;
                map
            }
        }
        (_, n, []) if c.contains("/mixin/") && n.ends_with("$getTags") => {
            if let Some(map) = vm.obj(o)?.get("#tags") {
                map
            } else {
                let map = vm.sequence("java/util/Map", &[])?;
                vm.set(o, "#tags", map)?;
                map
            }
        }
        ("net/minecraft/core/cauldron/CauldronInteractions", "addDefaultInteractions", [_]) => Void,
        ("net/minecraft/world/level/block/DispenserBlock", "registerProjectileBehavior" | "registerBehavior", _) => Void,
        (_, "<init>", _) if c.starts_with("net/minecraft/core/dispenser/") => Void,
        ("net/minecraft/core/cauldron/CauldronInteraction$Dispatcher", "<init>", []) => Void,
        ("net/minecraft/core/cauldron/CauldronInteraction$Dispatcher", "put", [_, _]) => Void,
        ("net/minecraft/core/cauldron/CauldronInteraction$Dispatcher", "get", [_]) => {
            vm.intern("net/minecraft/core/cauldron/CauldronInteraction", "DEFAULT")?
        }
        (BLOCK, "box" | "cube" | "column" | "boxZ", _) => {
            vm.alloc("net/minecraft/world/phys/shapes/VoxelShape")?
        }
        (BLOCK, "isFaceFull" | "isShapeFullBlock", _) => I(0),
        (BLOCK | "net/minecraft/world/level/block/state/BlockBehaviour", "defaultDestroyTime", []) => F(1.0),
        (BLOCK, "defaultBlockState", []) => {
            if let Some(state) = vm.obj(o)?.get("#state") {
                state
            } else {
                let state = vm.alloc(BLOCK_STATE)?;
                vm.set(state, "#block", o)?;
                vm.set(o, "#state", state)?;
                state
            }
        }
        (_, "defaultBlockState", [])
            if c.starts_with("net/minecraft/world/level/block/") =>
        {
            if let Some(state) = vm.obj(o)?.get("#state") {
                state
            } else {
                let state = vm.alloc(BLOCK_STATE)?;
                vm.set(state, "#block", o)?;
                vm.set(o, "#state", state)?;
                state
            }
        }
        (BLOCK, "registerDefaultState", [state]) => {
            vm.set(o, "#state", *state)?;
            Void
        }
        (_, "registerDefaultState", [state])
            if c.starts_with("net/minecraft/world/level/block/") =>
        {
            vm.set(o, "#state", *state)?;
            Void
        }
        (BLOCK, "getStateDefinition", []) => {
            if let Some(def) = vm.obj(o)?.get("stateDefinition") {
                def
            } else {
                let def = vm.alloc(DEF)?;
                vm.set(def, "#owner", o)?;
                let __t22 = vm.string("block")?;
                vm.set(def, "#kind", __t22)?;
                let __t23 = vm.sequence("java/util/List", &[])?;
                vm.set(def, "#properties", __t23)?;
                vm.set(o, "stateDefinition", def)?;
                def
            }
        }
        (_, "createBlockStateDefinition", [_])
            if c.starts_with("net/minecraft/world/level/block/") =>
        {
            Void
        }
        (BLOCK, "asItem", []) => {
            let id = vm
                .obj(o)?
                .get("#id")
                .and_then(|v| vm.text(v).ok())
                .map(str::to_owned)
                .unwrap_or_else(|| "minecraft:air".into());
            vm.intern("net/minecraft/world/item/Item", &id)?
        }
        (owner, "<init>", args)
            if owner.starts_with("net/minecraft/world/level/block/")
                && m.desc.ends_with("Lnet/minecraft/world/level/block/state/BlockBehaviour$Properties;)V") =>
        {
            if let Some(props) = args.last() {
                vm.set(o, "#props", *props)?;
            }
            if m.desc.starts_with("(Lnet/minecraft/world/level/block/state/BlockState;")
                && !args.is_empty()
            {
                vm.set(o, "#baseState", args[0])?;
            }
            if m.desc.starts_with("(Lnet/minecraft/world/level/material/FlowingFluid;")
                && !args.is_empty()
            {
                vm.set(o, "#fluid", args[0])?;
            }
            init_block(h, vm, o)?;
            Void
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}
