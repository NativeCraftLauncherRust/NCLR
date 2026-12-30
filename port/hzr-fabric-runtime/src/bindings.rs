use super::*;
const ID: &str = "net/minecraft/resources/Identifier";
const MENU: &str = "net/fabricmc/fabric/api/menu/v1/ExtendedMenuType";
const TYPE: &str = "net/minecraft/network/protocol/common/custom/CustomPacketPayload$Type";
const PAYLOADS: &str = "net/fabricmc/fabric/api/networking/v1/PayloadTypeRegistry";
const CLIENT: &str = "net/fabricmc/fabric/api/client/networking/v1/ClientPlayNetworking";
const BUILTINS: &str = "net/minecraft/core/registries/BuiltInRegistries";
const LOADER: &str = "net/fabricmc/loader/api/FabricLoader";
const EVENT: &str = "net/fabricmc/fabric/api/event/Event";
const CALLBACK_INFO: &str = "org/spongepowered/asm/mixin/injection/callback/CallbackInfo";
const CALLBACK_RETURNABLE: &str =
    "org/spongepowered/asm/mixin/injection/callback/CallbackInfoReturnable";

pub(super) fn java_string_hash(text: &str) -> i32 {
    let mut hash = 0i32;
    for unit in text.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    hash
}

pub(super) fn java_string_compare(left: &str, right: &str) -> i32 {
    let mut a = left.encode_utf16();
    let mut b = right.encode_utf16();
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) if x != y => return i32::from(x) - i32::from(y),
            (Some(_), Some(_)) => {}
            (Some(_), None) => return 1,
            (None, Some(_)) => return -1,
            (None, None) => return 0,
        }
    }
}

pub(super) fn identifier_hash(vm: &Vm, o: Value) -> i32 {
    let text = vm.text(o).unwrap_or("");
    let (namespace, path) = text.split_once(':').unwrap_or(("minecraft", text));
    31i32
        .wrapping_mul(java_string_hash(namespace))
        .wrapping_add(java_string_hash(path))
}

pub(super) fn class(desc: &str) -> Result<&str> {
    desc.strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "expected class descriptor".into())
}
pub(super) fn put(map: &mut BTreeMap<String, Value>, key: &str, v: Value) -> Result<()> {
    if map.len() >= 256 {
        return Err("registration count".into());
    }
    if let Some(old) = map.get(key)
        && *old != v
    {
        return Err(Error::new(format!("duplicate registration {key}")));
    }
    map.insert(key.to_owned(), v);
    Ok(())
}
impl Bindings for Host {
    fn resource(&self, name: &str) -> Option<Vec<u8>> {
        self.resources.get(name).cloned()
    }
    fn is_a(&self, name: &str, parent: &str) -> bool {
        if parent == "net/minecraft/world/item/Item"
            && name.starts_with("net/minecraft/world/item/")
            && name.ends_with("Item")
        {
            return true;
        }
        if parent == "net/minecraft/world/level/block/Block"
            && name.starts_with("net/minecraft/world/level/block/")
            && name.ends_with("Block")
        {
            return true;
        }
        if parent.contains("/mixin/") && (parent.ends_with("Accessor") || parent.ends_with("Invoker")) {
            return true;
        }
        if name == CALLBACK_RETURNABLE && parent == CALLBACK_INFO {
            return true;
        }
        if matches!(
            (name, parent),
            (
                "com/google/gson/JsonObject"
                    | "com/google/gson/JsonArray"
                    | "com/google/gson/JsonPrimitive"
                    | "com/google/gson/JsonNull",
                "com/google/gson/JsonElement"
            ) | (
                "com/google/gson/stream/JsonReader",
                "java/io/Closeable" | "java/lang/AutoCloseable"
            ) | (
                "com/google/gson/stream/JsonWriter",
                "java/io/Closeable" | "java/lang/AutoCloseable" | "java/io/Flushable"
            ) | (
                "com/google/gson/internal/GsonTypes$ParameterizedTypeImpl",
                "java/lang/reflect/ParameterizedType" | "java/lang/reflect/Type"
            ) | (
                "com/google/gson/internal/GsonTypes$GenericArrayTypeImpl",
                "java/lang/reflect/GenericArrayType" | "java/lang/reflect/Type"
            ) | (
                "com/google/gson/internal/GsonTypes$WildcardTypeImpl",
                "java/lang/reflect/WildcardType" | "java/lang/reflect/Type"
            ) | (
                "java/lang/reflect/ParameterizedType"
                    | "java/lang/reflect/GenericArrayType"
                    | "java/lang/reflect/WildcardType"
                    | "java/lang/reflect/TypeVariable",
                "java/lang/reflect/Type"
            ) | (
                "java/lang/Class",
                "java/lang/reflect/Type"
                    | "java/lang/reflect/AnnotatedElement"
                    | "java/lang/reflect/GenericDeclaration"
            ) | (
                "com/google/gson/internal/LazilyParsedNumber"
                    | "java/math/BigDecimal"
                    | "java/math/BigInteger"
                    | "java/util/concurrent/atomic/AtomicInteger"
                    | "java/util/concurrent/atomic/AtomicLong",
                "java/lang/Number"
            ) | (
                "java/util/Date" | "java/util/Calendar",
                "java/io/Serializable" | "java/lang/Cloneable" | "java/lang/Comparable"
            ) | (
                "java/util/UUID",
                "java/io/Serializable" | "java/lang/Comparable"
            ) | (
                "java/util/BitSet",
                "java/io/Serializable" | "java/lang/Cloneable"
            ) | (
                "java/util/concurrent/atomic/AtomicIntegerArray"
                    | "java/util/concurrent/atomic/AtomicLongArray",
                "java/io/Serializable"
            ) | (
                "java/util/Locale",
                "java/io/Serializable" | "java/lang/Cloneable"
            ) | (
                "java/lang/StringBuilder" | "java/lang/StringBuffer",
                "java/lang/CharSequence" | "java/lang/Appendable" | "java/io/Serializable"
            ) | (
                "java/io/StringWriter",
                "java/io/Writer"
                    | "java/lang/Appendable"
                    | "java/io/Closeable"
                    | "java/io/Flushable"
                    | "java/lang/AutoCloseable"
            ) | (
                "java/io/StringReader",
                "java/io/Reader" | "java/io/Closeable" | "java/lang/AutoCloseable"
            ) | (
                "java/net/URL",
                "java/io/Serializable"
            ) | (
                "java/net/URI",
                "java/io/Serializable" | "java/lang/Comparable"
            ) | (
                "java/lang/reflect/Field",
                "java/lang/reflect/Member" | "java/lang/reflect/AnnotatedElement"
            ) | (
                "java/lang/reflect/Method" | "java/lang/reflect/Constructor",
                "java/lang/reflect/Member"
                    | "java/lang/reflect/AnnotatedElement"
                    | "java/lang/reflect/GenericDeclaration"
            ) | (
                "com/google/gson/JsonParseException",
                "java/lang/RuntimeException" | "java/lang/Exception" | "java/lang/Throwable"
            ) | (
                "com/google/gson/JsonSyntaxException" | "com/google/gson/JsonIOException",
                "com/google/gson/JsonParseException"
                    | "java/lang/RuntimeException"
                    | "java/lang/Exception"
                    | "java/lang/Throwable"
            ) | (
                "com/google/gson/stream/MalformedJsonException",
                "java/io/IOException" | "java/lang/Exception" | "java/lang/Throwable"
            ) | (
                "com/google/gson/FieldNamingPolicy"
                    | "com/google/gson/LongSerializationPolicy"
                    | "com/google/gson/ToNumberPolicy"
                    | "com/google/gson/Strictness"
                    | "com/google/gson/stream/JsonToken"
                    | "com/google/gson/ReflectionAccessFilter$FilterResult",
                "java/lang/Enum" | "java/lang/Comparable" | "java/io/Serializable"
            )
        ) {
            return true;
        }
        if matches!(
            (name, parent),
            (
                "com/google/gson/internal/LinkedTreeMap",
                "java/util/Map"
            ) | (
                "com/google/gson/internal/LinkedTreeMap$EntrySet"
                    | "com/google/gson/internal/LinkedTreeMap$KeySet",
                "java/util/Set" | "java/util/Collection" | "java/lang/Iterable"
            ) | (
                "com/google/gson/internal/LinkedTreeMap$Values",
                "java/util/Collection" | "java/lang/Iterable"
            ) | (
                "com/google/gson/internal/LinkedTreeMap$Entry",
                "java/util/Map$Entry"
            ) | (
                "com/google/gson/internal/LinkedTreeMap$EntryIterator",
                "java/util/Iterator"
            )
        ) {
            return true;
        }
        if serialization::is_a(name, parent) {
            return true;
        }
        matches!(
            (name, parent),
            (
                "net/minecraft/network/chat/MutableComponent",
                "net/minecraft/network/chat/Component"
            ) | (
                "net/minecraft/world/level/block/BedBlock",
                "net/minecraft/world/level/block/Block"
            ) | (
                "net/minecraft/client/multiplayer/ClientLevel",
                "net/minecraft/world/level/Level"
            ) | (
                "net/minecraft/world/item/BlockItem",
                "net/minecraft/world/item/Item"
            ) | (
                "net/minecraft/world/SimpleContainer"
                    | "net/minecraft/world/entity/player/Inventory",
                "net/minecraft/world/Container"
            ) | (
                "net/minecraft/world/entity/player/Player",
                "net/minecraft/world/entity/Entity" | "net/minecraft/world/entity/LivingEntity"
            ) | (MENU, "net/minecraft/world/inventory/MenuType")
                | (
                    "net/neoforged/neoforge/common/ModConfigSpec",
                    "net/neoforged/fml/config/IConfigSpec"
                )
                | (
                    "net/minecraft/world/level/block/state/BlockState"
                        | "net/minecraft/world/level/material/FluidState",
                    "net/minecraft/world/level/block/state/StateHolder"
                )
                | (
                    "net/minecraft/world/level/material/FlowingFluid"
                        | "net/minecraft/world/level/material/WaterFluid"
                        | "net/minecraft/world/level/material/LavaFluid"
                        | "net/minecraft/world/level/material/EmptyFluid",
                    "net/minecraft/world/level/material/Fluid"
                )
                | (
                    "net/minecraft/world/level/material/WaterFluid"
                        | "net/minecraft/world/level/material/LavaFluid",
                    "net/minecraft/world/level/material/FlowingFluid"
                )
                | (
                    "net/minecraft/world/level/block/LiquidBlock"
                        | "net/minecraft/world/level/block/DropExperienceBlock"
                        | "net/minecraft/world/level/block/StairBlock"
                        | "net/minecraft/world/level/block/WallSignBlock"
                        | "net/minecraft/world/level/block/StandingSignBlock"
                        | "net/minecraft/world/level/block/CeilingHangingSignBlock"
                        | "net/minecraft/world/level/block/WallHangingSignBlock"
                        | "net/minecraft/world/level/block/TrapDoorBlock"
                        | "net/minecraft/world/level/block/PressurePlateBlock"
                        | "net/minecraft/world/level/block/FenceGateBlock"
                        | "net/minecraft/world/level/block/DoorBlock"
                        | "net/minecraft/world/level/block/ButtonBlock"
                        | "net/minecraft/world/level/block/SnowLayerBlock"
                        | "net/minecraft/world/level/block/RotatedPillarBlock"
                        | "net/minecraft/world/level/block/LayeredCauldronBlock"
                        | "net/minecraft/world/level/block/CropBlock"
                        | "net/minecraft/world/level/block/BushBlock"
                        | "net/minecraft/world/level/block/FlowerBlock"
                        | "net/minecraft/world/level/block/SaplingBlock"
                        | "net/minecraft/world/level/block/VineBlock"
                        | "net/minecraft/world/level/block/ShelfBlock"
                        | "net/minecraft/world/level/block/WallBlock"
                        | "net/minecraft/world/level/block/SlabBlock"
                        | "net/minecraft/world/level/block/FenceBlock"
                        | "net/minecraft/world/level/block/WallTorchBlock"
                        | "net/minecraft/world/level/block/TorchBlock"
                        | "net/minecraft/world/level/block/HorizontalDirectionalBlock"
                        | "net/minecraft/world/level/block/DirectionalBlock"
                        | "net/minecraft/world/level/block/BaseEntityBlock",
                    "net/minecraft/world/level/block/Block"
                )
                | (
                    "net/minecraft/world/level/block/Block"
                        | "net/minecraft/world/level/block/LiquidBlock"
                        | "net/minecraft/world/level/block/DropExperienceBlock"
                        | "net/minecraft/world/level/block/StairBlock"
                        | "net/minecraft/world/level/block/WallSignBlock"
                        | "net/minecraft/world/level/block/StandingSignBlock"
                        | "net/minecraft/world/level/block/CeilingHangingSignBlock"
                        | "net/minecraft/world/level/block/WallHangingSignBlock"
                        | "net/minecraft/world/level/block/TrapDoorBlock"
                        | "net/minecraft/world/level/block/PressurePlateBlock"
                        | "net/minecraft/world/level/block/FenceGateBlock"
                        | "net/minecraft/world/level/block/DoorBlock"
                        | "net/minecraft/world/level/block/ButtonBlock"
                        | "net/minecraft/world/level/block/SnowLayerBlock"
                        | "net/minecraft/world/level/block/RotatedPillarBlock"
                        | "net/minecraft/world/level/block/LayeredCauldronBlock"
                        | "net/minecraft/world/level/block/CropBlock"
                        | "net/minecraft/world/level/block/BushBlock"
                        | "net/minecraft/world/level/block/FlowerBlock"
                        | "net/minecraft/world/level/block/SaplingBlock"
                        | "net/minecraft/world/level/block/VineBlock"
                        | "net/minecraft/world/level/block/ShelfBlock"
                        | "net/minecraft/world/level/block/WallBlock"
                        | "net/minecraft/world/level/block/SlabBlock"
                        | "net/minecraft/world/level/block/FenceBlock"
                        | "net/minecraft/world/level/block/WallTorchBlock"
                        | "net/minecraft/world/level/block/TorchBlock"
                        | "net/minecraft/world/level/block/HorizontalDirectionalBlock"
                        | "net/minecraft/world/level/block/DirectionalBlock"
                        | "net/minecraft/world/level/block/BaseEntityBlock",
                    "net/minecraft/world/level/block/state/BlockBehaviour"
                )
                | (
                    "net/minecraft/world/item/Item"
                        | "net/minecraft/world/item/BlockItem"
                        | "net/minecraft/world/item/StandingAndWallBlockItem"
                        | "net/minecraft/world/item/HangingSignItem"
                        | "net/minecraft/world/item/BucketItem"
                        | "net/minecraft/world/item/SpawnEggItem"
                        | "net/minecraft/world/item/MapItem"
                        | "net/minecraft/world/item/BoatItem",
                    "net/minecraft/world/level/ItemLike"
                )
                | (
                    "net/minecraft/core/Holder$Reference",
                    "net/minecraft/core/Holder"
                )
                | (
                    "net/minecraft/world/level/block/entity/BlockEntityType",
                    "net/fabricmc/fabric/api/object/builder/v1/block/entity/FabricBlockEntityType"
                )
                | (
                    "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant",
                    "net/fabricmc/fabric/api/transfer/v1/storage/TransferVariant"
                )
                | (
                    "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
                    "net/fabricmc/fabric/api/transfer/v1/storage/base/SingleVariantStorage"
                )
                | (
                    "net/minecraft/world/item/crafting/RecipeSerializer"
                        | "net/minecraft/advancements/Advancement"
                        | "net/minecraft/advancements/AdvancementHolder"
                        | "net/minecraft/advancements/DisplayInfo"
                        | "net/minecraft/advancements/AdvancementRewards"
                        | "net/minecraft/advancements/AdvancementRequirements"
                        | "net/minecraft/world/item/ItemStackTemplate"
                        | "net/minecraft/world/level/saveddata/maps/MapDecorationType"
                        | "net/minecraft/client/model/geom/ModelLayerLocation"
                        | "net/minecraft/sounds/SoundEvent"
                        | "net/minecraft/world/item/equipment/ArmorMaterial"
                        | "net/minecraft/world/item/ToolMaterial"
                        | "net/minecraft/world/item/alchemy/PotionContents"
                        | "net/minecraft/world/item/component/BlockItemStateProperties"
                        | "net/minecraft/world/item/component/ItemAttributeModifiers"
                        | "net/minecraft/world/item/component/ItemLore"
                        | "net/minecraft/world/item/component/TooltipDisplay"
                        | "net/minecraft/world/item/component/Consumable"
                        | "net/minecraft/world/food/FoodProperties"
                        | "net/minecraft/tags/TagKey",
                    "java/lang/Record"
                )
        )
    }
    fn call_override(
        &mut self,
        vm: &mut Vm,
        m: &Method,
        r: Option<Value>,
        a: &[Value],
    ) -> Result<Option<Value>> {
        if let Some(o) = r {
            if o != Null
                && matches!(o, Value::Ref(_))
                && vm
                    .kind(o)
                    .is_ok_and(|class| class.starts_with("com/google/gson/internal/LinkedTreeMap"))
            {
                return gson::binding(self, vm, m, o, a);
            }
        }
        Ok(None)
    }
    fn call_guest(
        &mut self,
        vm: &mut Vm,
        m: &Method,
        _r: Option<Value>,
        a: &[Value],
    ) -> Result<Option<Value>> {
        if m.name.ends_with("$create")
            && m.desc.ends_with("Lnet/minecraft/world/level/material/MapColor;")
            && let [I(id), I(col)] = a
        {
            let v = vm.alloc("net/minecraft/world/level/material/MapColor")?;
            vm.set(v, "id", I(*id))?;
            vm.set(v, "col", I(*col))?;
            return Ok(Some(v));
        }
        Ok(None)
    }
    fn get_static(&mut self, vm: &mut Vm, f: &Method) -> Result<Option<Value>> {
        if let Some(v) = components::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = input::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = screen::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = state::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = fluid::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = recipe::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = advancement::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = gson::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = serialization::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = misc::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = render::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = registry::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = game::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = codec::field(vm, f)? {
            return Ok(Some(v));
        }
        if let Some(v) = config::field(self, vm, f)? {
            return Ok(Some(v));
        }
        let v = match (f.owner.as_str(), f.name.as_str()) {
            (BUILTINS, _) => vm.intern(class(&f.desc)?, &f.name)?,
            ("java/lang/Math", "PI") => D(std::f64::consts::PI),
            ("java/lang/Math", "E") => D(std::f64::consts::E),
            ("java/lang/Integer", "MAX_VALUE") => I(i32::MAX),
            ("java/lang/Integer", "MIN_VALUE") => I(i32::MIN),
            ("java/lang/Long", "MAX_VALUE") => J(i64::MAX),
            ("java/lang/Long", "MIN_VALUE") => J(i64::MIN),
            ("java/lang/Double", "MAX_VALUE") => D(f64::MAX),
            ("java/lang/Double", "MIN_VALUE") => D(f64::MIN_POSITIVE),
            ("java/lang/Double", "POSITIVE_INFINITY") => D(f64::INFINITY),
            ("java/lang/Double", "NEGATIVE_INFINITY") => D(f64::NEG_INFINITY),
            ("java/lang/Double", "NaN") => D(f64::NAN),
            ("java/lang/Float", "MAX_VALUE") => F(f32::MAX),
            ("java/lang/Float", "MIN_VALUE") => F(f32::MIN_POSITIVE),
            ("java/lang/Float", "POSITIVE_INFINITY") => F(f32::INFINITY),
            ("java/lang/Float", "NEGATIVE_INFINITY") => F(f32::NEG_INFINITY),
            ("java/lang/Float", "NaN") => F(f32::NAN),
            ("java/lang/Boolean", "TRUE") => vm.intern("java/lang/Boolean", "true")?,
            ("java/lang/Boolean", "FALSE") => vm.intern("java/lang/Boolean", "false")?,
            (_, _) if f.desc == "Lorg/slf4j/Logger;" || f.desc == "Lorg/apache/logging/log4j/Logger;" => {
                vm.intern(class(&f.desc)?, "logger")?
            }
            ("java/nio/charset/StandardCharsets", _) => {
                vm.intern("java/nio/charset/Charset", &f.name)?
            }
            ("java/nio/file/StandardCopyOption" | "java/nio/file/LinkOption" | "java/nio/file/StandardOpenOption", _) => {
                vm.intern(class(&f.desc)?, &f.name)?
            }
            ("java/util/concurrent/TimeUnit", _) => {
                vm.intern("java/util/concurrent/TimeUnit", &f.name)?
            }
            ("java/util/Locale", _) => {
                let name = match f.name.as_str() {
                    "US" => "en_US",
                    "UK" => "en_GB",
                    "CANADA" => "en_CA",
                    "FRANCE" => "fr_FR",
                    "GERMANY" => "de_DE",
                    "JAPAN" => "ja_JP",
                    "CHINA" => "zh_CN",
                    "TAIWAN" => "zh_TW",
                    "KOREA" => "ko_KR",
                    "ITALY" => "it_IT",
                    "ROOT" => "",
                    other => other,
                };
                vm.intern("java/util/Locale", name)?
            }
            ("net/fabricmc/api/EnvType", _) => {
                vm.intern("net/fabricmc/api/EnvType", &f.name)?
            }
            ("java/util/regex/Pattern", _) => {
                vm.intern("java/util/regex/Pattern", &f.name)?
            }
            ("net/minecraft/resources/Identifier", "DEFAULT_NAMESPACE") => vm.string("minecraft")?,
            ("net/minecraft/resources/Identifier", "NAMESPACE_SEPARATOR") => I(':' as i32),
            (owner, _)
                if (owner.starts_with("net/fabricmc/fabric/api/")
                    || owner.starts_with("com/geckolib/"))
                    && f.desc == "Lnet/fabricmc/fabric/api/event/Event;" =>
            {
                vm.intern(EVENT, &format!("{owner}.{}", f.name))?
            }
            _ => return Ok(None),
        };
        Ok(Some(v))
    }
    fn call(
        &mut self,
        vm: &mut Vm,
        m: &Method,
        r: Option<Value>,
        a: &[Value],
    ) -> Result<Option<Value>> {
        let c = m.owner.as_str();
        let n = m.name.as_str();
        let o = r.unwrap_or(Null);
        if let Some(v) = block::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = components::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = input::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = screen::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = tag::binding(vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = state::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = fluid::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = recipe::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = advancement::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = gson::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = serialization::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = misc::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = render::binding(vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = registry::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = game::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = codec::binding(vm, m, o, a)? {
            return Ok(Some(v));
        }
        if let Some(v) = config::binding(self, vm, m, o, a)? {
            return Ok(Some(v));
        }
        let result = match (c, n, a) {
            (CALLBACK_INFO | CALLBACK_RETURNABLE, "<init>", [_, _]) => {
                vm.set(o, "cancelled", I(0))?;
                vm.set(o, "returnValue", Null)?;
                Void
            }
            (CALLBACK_RETURNABLE, "<init>", [_, _, value]) => {
                vm.set(o, "cancelled", I(0))?;
                vm.set(o, "returnValue", *value)?;
                Void
            }
            (CALLBACK_INFO | CALLBACK_RETURNABLE, "cancel", []) => {
                vm.set(o, "cancelled", I(1))?;
                Void
            }
            (CALLBACK_INFO | CALLBACK_RETURNABLE, "isCancelled", []) => {
                let cancelled = vm.obj(o)?.get("cancelled").map_or(0, |v| v.int().unwrap_or(0));
                I(cancelled)
            }
            (CALLBACK_RETURNABLE, "setReturnValue", [value]) => {
                vm.set(o, "cancelled", I(1))?;
                vm.set(o, "returnValue", *value)?;
                Void
            }
            (CALLBACK_RETURNABLE, "getReturnValue", []) => {
                vm.obj(o)?.get("returnValue").unwrap_or(Null)
            }
            (CALLBACK_RETURNABLE, "getReturnValueI", []) => {
                let value = vm.obj(o)?.get("returnValue").unwrap_or(Null);
                I(if value == Null { 0 } else { value.int().unwrap_or(0) })
            }
            (CALLBACK_RETURNABLE, "getReturnValueZ", []) => {
                let value = vm.obj(o)?.get("returnValue").unwrap_or(Null);
                I(i32::from(value != Null && value.boolean().unwrap_or(false)))
            }
            (CALLBACK_RETURNABLE, "getReturnValueB" | "getReturnValueC" | "getReturnValueS", []) => {
                let value = vm.obj(o)?.get("returnValue").unwrap_or(Null);
                I(if value == Null { 0 } else { value.int().unwrap_or(0) })
            }
            (CALLBACK_RETURNABLE, "getReturnValueJ", []) => {
                let value = vm.obj(o)?.get("returnValue").unwrap_or(Null);
                J(if value == Null { 0 } else { value.long().unwrap_or(0) })
            }
            (CALLBACK_RETURNABLE, "getReturnValueF", []) => {
                let value = vm.obj(o)?.get("returnValue").unwrap_or(Null);
                F(if value == Null { 0.0 } else { value.float().unwrap_or(0.0) })
            }
            (CALLBACK_RETURNABLE, "getReturnValueD", []) => {
                let value = vm.obj(o)?.get("returnValue").unwrap_or(Null);
                D(if value == Null { 0.0 } else { value.double().unwrap_or(0.0) })
            }
            ("net/minecraft/class_2960", "method_60655", [ns, path]) => {
                vm.intern(c, &format!("{}:{}", vm.text(*ns)?, vm.text(*path)?))?
            }
            (ID, "fromNamespaceAndPath", [ns, path]) => {
                vm.intern(ID, &format!("{}:{}", vm.text(*ns)?, vm.text(*path)?))?
            }
            (ID, "parse" | "tryParse" | "withDefaultNamespace", [path]) => {
                let s = vm.text(*path)?;
                let id = if s.contains(':') {
                    s.into()
                } else {
                    format!("minecraft:{s}")
                };
                vm.intern(ID, &id)?
            }
            (ID, "getNamespace" | "getPath", []) => {
                let (ns, path) = vm.text(o)?.split_once(':').ok_or("identifier")?;
                vm.string(&if n == "getPath" { path } else { ns }.to_owned())?
            }
            (ID, "toString", []) => {
                let text = vm.text(o)?.to_owned();
                vm.string(&text)?
            }
            (ID, "equals", [other]) => I((vm.text(o)? == vm.text(*other)?) as i32),
            (ID, "hashCode", []) => I(identifier_hash(vm, o)),
            (ID, "compareTo", [other]) => I(java_string_compare(vm.text(o)?, vm.text(*other)?)),
            (LOADER, "getInstance", []) => vm.intern(LOADER, "client")?,
            (LOADER, "isModLoaded", [k]) => I(self.enabled.contains(vm.text(*k)?) as i32),
            (LOADER, "isDevelopmentEnvironment", []) => I(0),
            (LOADER, "getEnvironmentType", []) => vm.intern("net/fabricmc/api/EnvType", "CLIENT")?,
            (LOADER, "getConfigDir", []) => vm.intern("java/nio/file/Path", "config")?,
            (LOADER, "getGameDir", []) => vm.intern("java/nio/file/Path", "game")?,
            ("org/apache/logging/log4j/LogManager" | "org/slf4j/LoggerFactory" | "com/mojang/logging/LogUtils", "getLogger", _) => {
                vm.intern(class(m.signature()?.ret)?, "logger")?
            }
            (_, "info" | "debug" | "warn" | "error" | "trace", _)
                if c == "org/slf4j/Logger" || c == "org/apache/logging/log4j/Logger" =>
            {
                Void
            }
            (_, "isDebugEnabled" | "isInfoEnabled" | "isTraceEnabled" | "isWarnEnabled" | "isErrorEnabled", [])
                if c == "org/slf4j/Logger" || c == "org/apache/logging/log4j/Logger" =>
            {
                I(0)
            }
            (MENU, "<init>", [factory, codec]) => {
                if vm.obj(*factory)?.lambda.is_none() {
                    return Err("menu factory".into());
                }
                vm.set(o, "#factory", *factory)?;
                vm.set(o, "#codec", *codec)?;
                Void
            }
            (
                "net/minecraft/core/Registry" | "net/minecraft/core/DefaultedRegistry",
                "get" | "getValue" | "containsKey",
                [id],
            ) => {
                let registry = vm.text(o)?.to_owned();
                let key = vm.text(*id)?.to_owned();
                let local = match registry.as_str() {
                    "ITEM" => self.game.items.get(&key),
                    "BLOCK" => self.game.blocks.get(&key),
                    "DATA_COMPONENT_TYPE" => self.game.components.get(&key),
                    _ => self.game.registered.get(&format!("{registry}/{key}")),
                }
                .copied();
                let known = local.is_some()
                    || self
                        .game
                        .registry
                        .get(&registry)
                        .is_some_and(|s| s.contains(&key));
                if n == "containsKey" {
                    I(known as i32)
                } else {
                    let value = if let Some(x) = local {
                        x
                    } else if known {
                        let class = match registry.as_str() {
                            "ITEM" => "net/minecraft/world/item/Item",
                            "BLOCK" => "net/minecraft/world/level/block/Block",
                            "FLUID" => "net/minecraft/world/level/material/Fluid",
                            "ENTITY_TYPE" => "net/minecraft/world/entity/EntityType",
                            _ => "java/lang/Object",
                        };
                        vm.intern(class, &key)?
                    } else {
                        Null
                    };
                    if n == "getValue" {
                        value
                    } else {
                        let opt = vm.alloc("java/util/Optional")?;
                        if known {
                            let holder = vm.alloc("net/minecraft/core/Holder$Reference")?;
                            vm.set(holder, "#value", value)?;
                            vm.set(opt, "#some", holder)?;
                        }
                        opt
                    }
                }
            }
            ("net/minecraft/core/Registry", "register", [registry, key, value]) => {
                let id = vm.text(*key)?.to_owned();
                if !self.owns_id(&id) {
                    return Err("foreign registration".into());
                }
                let registry = vm.text(*registry)?.to_owned();
                match registry.as_str() {
                    "ITEM" | "DATA_COMPONENT_TYPE" | "BLOCK" => {
                        let map = match registry.as_str() {
                            "ITEM" => &mut self.game.items,
                            "BLOCK" => &mut self.game.blocks,
                            _ => &mut self.game.components,
                        };
                        if map.len() >= 4096 {
                            return Err("registry limit".into());
                        }
                        vm.set(*value, "#id", *key)?;
                        map.insert(id, *value);
                    }
                    "ENTITY_TYPE" | "CREATIVE_MODE_TAB" | "SOUND_EVENT" | "BLOCK_ENTITY_TYPE" => {
                        vm.set(*value, "#id", *key)?;
                        put(
                            &mut self.game.registered,
                            &format!("{registry}/{id}"),
                            *value,
                        )?;
                    }
                    "MENU" if vm.kind(*value)? == MENU => {
                        vm.set(*value, "#id", *key)?;
                        put(&mut self.menus, &id, *value)?;
                    }
                    _ => return Ok(None),
                }
                *value
            }
            ("net/minecraft/client/gui/screens/MenuScreens", "register", [menu, factory]) => {
                let id = vm.text(vm.obj(*menu)?.get("#id").ok_or("menu is unregistered")?)?;
                if !self.owns_id(id) {
                    return Err("foreign menu".into());
                }
                put(&mut self.screens, id, *factory)?;
                Void
            }
            (TYPE, "<init>", [id]) => {
                vm.set(o, "#id", *id)?;
                Void
            }
            (TYPE, "id", []) => vm.obj(o)?.get("#id").ok_or("missing type id")?,
            (PAYLOADS, "clientboundPlay" | "serverboundPlay", []) => vm.intern(PAYLOADS, n)?,
            (PAYLOADS, "register", [ty, codec]) => {
                let id = vm.text(vm.obj(*ty)?.get("#id").ok_or("payload type")?)?;
                if !self.owns_id(id) {
                    return Err("foreign payload".into());
                }
                let map = match vm.text(o)? {
                    "clientboundPlay" => &mut self.incoming,
                    "serverboundPlay" => &mut self.outgoing,
                    _ => return Err("payload phase".into()),
                };
                put(map, id, *codec)?;
                vm.sequence(class(m.signature()?.ret)?, a)?
            }
            (CLIENT, "registerGlobalReceiver", [ty, handler]) => {
                let id = vm.text(vm.obj(*ty)?.get("#id").ok_or("payload type")?)?;
                if !self.owns_id(id) {
                    return Err("foreign receiver".into());
                }
                put(&mut self.receivers, id, *handler)?;
                I(1)
            }
            (
                "net/fabricmc/fabric/api/networking/v1/ServerPlayNetworking",
                "registerGlobalReceiver",
                [_, _],
            ) => I(0),
            (EVENT, "addPhaseOrdering", [_, _]) => Void,
            ("net/fabricmc/fabric/api/event/EventFactory", "createArrayBacked", _) => {
                vm.intern(EVENT, "array_backed")?
            }
            (EVENT, "register", [handler] | [_, handler]) => {
                let key = vm.text(o)?;
                if self.events.len() >= 128 {
                    return Err("event limit".into());
                }
                let list = self.events.entry(key.to_owned()).or_default();
                if list.len() >= 128 {
                    return Err("event limit".into());
                }
                list.push(*handler);
                Void
            }
            ("net/fabricmc/fabric/api/client/model/loading/v1/ExtraModelKey", "create", [id]) => {
                vm.sequence(c, &[*id])?
            }
            (
                "net/minecraft/client/resources/model/sprite/Material"
                | "net/minecraft/client/renderer/block/FluidModel$Unbaked",
                "<init>",
                _,
            ) => {
                vm.reserve(16 * a.len())?;
                vm.obj_mut(o)?.elements = a.to_vec();
                Void
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host_vm() -> (Host, Vm) {
        let mut host = Host::default();
        host.namespace = "test".into();
        host.namespaces.insert("test".into());
        host.enabled.insert("test".into());
        (host, Vm::new(Classes::default(), Limits::default()))
    }

    #[test]
    fn registry_register_and_lookup() {
        let (mut host, mut vm) = host_vm();
        let registry = host
            .get_static(
                &mut vm,
                &Method::new(
                    "net/minecraft/core/registries/BuiltInRegistries",
                    "ITEM",
                    "Lnet/minecraft/core/Registry;",
                ),
            )
            .unwrap()
            .unwrap();
        let id = vm
            .intern("net/minecraft/resources/Identifier", "test:ruby")
            .unwrap();
        let item = vm
            .intern("net/minecraft/world/item/Item", "test:ruby")
            .unwrap();
        let registered = host
            .call(
                &mut vm,
                &Method::new(
                    "net/minecraft/core/Registry",
                    "register",
                    "(Lnet/minecraft/core/Registry;Lnet/minecraft/resources/Identifier;Ljava/lang/Object;)Ljava/lang/Object;",
                ),
                None,
                &[registry, id, item],
            )
            .unwrap()
            .unwrap();
        assert_eq!(registered, item);
        assert_eq!(host.game.items.get("test:ruby"), Some(&item));
        let found = host
            .call(
                &mut vm,
                &Method::new(
                    "net/minecraft/core/Registry",
                    "getValue",
                    "(Lnet/minecraft/resources/Identifier;)Ljava/lang/Object;",
                ),
                Some(registry),
                &[id],
            )
            .unwrap()
            .unwrap();
        assert_eq!(found, item);
    }

    #[test]
    fn fluid_variant_and_single_storage() {
        let (mut host, mut vm) = host_vm();
        let fluid = vm
            .intern("net/minecraft/world/level/material/Fluid", "minecraft:water")
            .unwrap();
        let variant = host
            .call(
                &mut vm,
                &Method::new(
                    "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant",
                    "of",
                    "(Lnet/minecraft/world/level/material/Fluid;)Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;",
                ),
                None,
                &[fluid],
            )
            .unwrap()
            .unwrap();
        assert_eq!(vm.text(variant).unwrap(), "minecraft:water");
        let blank = host
            .call(
                &mut vm,
                &Method::new(
                    "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant",
                    "blank",
                    "()Lnet/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant;",
                ),
                None,
                &[],
            )
            .unwrap()
            .unwrap();
        assert_eq!(vm.text(blank).unwrap(), "minecraft:empty");
        let is_blank = host
            .call(
                &mut vm,
                &Method::new(
                    "net/fabricmc/fabric/api/transfer/v1/fluid/FluidVariant",
                    "isBlank",
                    "()Z",
                ),
                Some(blank),
                &[],
            )
            .unwrap()
            .unwrap();
        assert_eq!(is_blank, I(1));
        let storage = host
            .call(
                &mut vm,
                &Method::new(
                    "net/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage",
                    "withFixedCapacity",
                    "(JLjava/lang/Runnable;)Lnet/fabricmc/fabric/api/transfer/v1/fluid/base/SingleFluidStorage;",
                ),
                None,
                &[J(1000), Null],
            )
            .unwrap()
            .unwrap();
        let capacity = host
            .call(
                &mut vm,
                &Method::new(
                    "net/fabricmc/fabric/api/transfer/v1/storage/base/SingleVariantStorage",
                    "getCapacity",
                    "()J",
                ),
                Some(storage),
                &[],
            )
            .unwrap()
            .unwrap();
        assert_eq!(capacity, J(1000));
    }

    #[test]
    fn recipe_serializer_and_categories() {
        let (mut host, mut vm) = host_vm();
        let codec = vm
            .intern("com/mojang/serialization/MapCodec", "test:codec")
            .unwrap();
        let stream = vm
            .intern("net/minecraft/network/codec/StreamCodec", "test:stream")
            .unwrap();
        let serializer = vm
            .alloc("net/minecraft/world/item/crafting/RecipeSerializer")
            .unwrap();
        host.call(
            &mut vm,
            &Method::new(
                "net/minecraft/world/item/crafting/RecipeSerializer",
                "<init>",
                "(Lcom/mojang/serialization/MapCodec;Lnet/minecraft/network/codec/StreamCodec;)V",
            ),
            Some(serializer),
            &[codec, stream],
        )
        .unwrap();
        let got = host
            .call(
                &mut vm,
                &Method::new(
                    "net/minecraft/world/item/crafting/RecipeSerializer",
                    "codec",
                    "()Lcom/mojang/serialization/MapCodec;",
                ),
                Some(serializer),
                &[],
            )
            .unwrap()
            .unwrap();
        assert_eq!(got, codec);
        let category = host
            .get_static(
                &mut vm,
                &Method::new(
                    "net/minecraft/world/item/crafting/CraftingBookCategory",
                    "BUILDING",
                    "Lnet/minecraft/world/item/crafting/CraftingBookCategory;",
                ),
            )
            .unwrap()
            .unwrap();
        assert_eq!(vm.text(category).unwrap(), "BUILDING");
        let name = vm.string("test:crafting").unwrap();
        let recipe_type = host
            .call(
                &mut vm,
                &Method::new(
                    "net/minecraft/world/item/crafting/RecipeType",
                    "register",
                    "(Ljava/lang/String;)Lnet/minecraft/world/item/crafting/RecipeType;",
                ),
                None,
                &[name],
            )
            .unwrap()
            .unwrap();
        assert_eq!(vm.text(recipe_type).unwrap(), "test:crafting");
    }

    #[test]
    fn advancement_criteria_and_builder() {
        let (mut host, mut vm) = host_vm();
        let trigger = host
            .get_static(
                &mut vm,
                &Method::new(
                    "net/minecraft/advancements/triggers/CriteriaTriggers",
                    "INVENTORY_CHANGED",
                    "Lnet/minecraft/advancements/triggers/CriterionTrigger;",
                ),
            )
            .unwrap()
            .unwrap();
        assert_eq!(vm.text(trigger).unwrap(), "minecraft:inventory_changed");
        let instance = vm
            .alloc("net/minecraft/advancements/CriterionTriggerInstance")
            .unwrap();
        let criterion = host
            .call(
                &mut vm,
                &Method::new(
                    "net/minecraft/advancements/triggers/CriterionTrigger",
                    "createCriterion",
                    "(Lnet/minecraft/advancements/CriterionTriggerInstance;)Lnet/minecraft/advancements/triggers/Criterion;",
                ),
                Some(trigger),
                &[instance],
            )
            .unwrap()
            .unwrap();
        let builder = host
            .call(
                &mut vm,
                &Method::new(
                    "net/minecraft/advancements/Advancement$Builder",
                    "advancement",
                    "()Lnet/minecraft/advancements/Advancement$Builder;",
                ),
                None,
                &[],
            )
            .unwrap()
            .unwrap();
        let name = vm.string("has_item").unwrap();
        let added = host
            .call(
                &mut vm,
                &Method::new(
                    "net/minecraft/advancements/Advancement$Builder",
                    "addCriterion",
                    "(Ljava/lang/String;Lnet/minecraft/advancements/triggers/Criterion;)Lnet/minecraft/advancements/Advancement$Builder;",
                ),
                Some(builder),
                &[name, criterion],
            )
            .unwrap()
            .unwrap();
        assert_eq!(added, builder);
        let id = vm
            .intern("net/minecraft/resources/Identifier", "test:root")
            .unwrap();
        let holder = host
            .call(
                &mut vm,
                &Method::new(
                    "net/minecraft/advancements/Advancement$Builder",
                    "build",
                    "(Lnet/minecraft/resources/Identifier;)Lnet/minecraft/advancements/AdvancementHolder;",
                ),
                Some(builder),
                &[id],
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            vm.kind(holder).unwrap(),
            "net/minecraft/advancements/AdvancementHolder"
        );
    }
}
