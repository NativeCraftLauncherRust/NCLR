//! Per-connection Java views. They are snapshots, never pointers to a world
//! or writable inventory. Only the server can change Horizon's actual slots.
use super::*;
use bindings::class;
use std::sync::Arc;

const STACK: &str = "net/minecraft/world/item/ItemStack";
const ITEM: &str = "net/minecraft/world/item/Item";
const PLAYER: &str = "net/minecraft/world/entity/player/Player";
const INVENTORY: &str = "net/minecraft/world/entity/player/Inventory";
const LEVEL: &str = "net/minecraft/world/level/Level";
const CLIENT_LEVEL: &str = "net/minecraft/client/multiplayer/ClientLevel";
const MC: &str = "net/minecraft/client/Minecraft";
const HAND: &str = "net/minecraft/world/InteractionHand";
const SLOT: &str = "net/minecraft/world/inventory/Slot";
const MENU: &str = "net/minecraft/world/inventory/AbstractContainerMenu";
const LIST: &str = "net/minecraft/core/NonNullList";
const POS: &str = "net/minecraft/core/BlockPos";
const CTX: &str = "net/fabricmc/fabric/api/client/networking/v1/ClientPlayNetworking$Context";
const NETWORK: &str = "net/fabricmc/fabric/api/client/networking/v1/ClientPlayNetworking";

const TYPE: &str = "net/minecraft/network/protocol/common/custom/CustomPacketPayload";
pub(crate) const TAG: &str = "net/minecraft/nbt/CompoundTag";

const COMPILABLE: &str = "net/minecraft/util/CompilableString";
const ATLAS_SPRITE: &str = "net/minecraft/network/chat/contents/objects/AtlasSprite";
const PLAYER_SPRITE: &str = "net/minecraft/network/chat/contents/objects/PlayerSprite";
const RESOLVABLE_PROFILE: &str = "net/minecraft/world/item/component/ResolvableProfile";
const ENTITY_SOURCE: &str = "net/minecraft/network/chat/contents/data/EntityDataSource";
const BLOCK_SOURCE: &str = "net/minecraft/network/chat/contents/data/BlockDataSource";
const STORAGE_SOURCE: &str = "net/minecraft/network/chat/contents/data/StorageDataSource";
const NBT_PATH: &str = "net/minecraft/commands/arguments/NbtPathArgument$NbtPath";

fn identifier_path(id: &str) -> &str {
    id.split_once(':').map(|(_, path)| path).unwrap_or(id)
}
fn compilable_source(vm: &Vm, value: Value) -> Result<String> {
    if vm.kind(value).ok() == Some(COMPILABLE) {
        if let Some(source) = vm.obj(value)?.get("#source") {
            return Ok(vm.text(source)?.to_owned());
        }
    }
    Ok(vm.text(value)?.to_owned())
}
fn optional_some(vm: &Vm, value: Value) -> Result<Option<Value>> {
    if vm.kind(value).ok() == Some("java/util/Optional") {
        Ok(vm.obj(value)?.get("#some"))
    } else {
        Ok(None)
    }
}
fn compilable_new(vm: &mut Vm, source: &str, compiled: Value) -> Result<Value> {
    let object = vm.named(COMPILABLE, source)?;
    let value = vm.string(source)?;
    vm.set(object, "#source", value)?;
    vm.set(object, "#compiled", compiled)?;
    Ok(object)
}
fn profile_name(vm: &Vm, profile: Value) -> Result<Option<String>> {
    if let Some(name) = vm.obj(profile)?.get("#name") {
        return Ok(Some(vm.text(name)?.to_owned()));
    }
    if let Some(uuid) = vm.obj(profile)?.get("#uuid") {
        return Ok(Some(vm.text(uuid)?.to_owned()));
    }
    Ok(None)
}
fn object_atlas_text(vm: &Vm, atlas: Value, sprite: Value, fallback: Option<Value>) -> Result<String> {
    if let Some(fallback) = fallback {
        return Ok(vm.text(fallback)?.to_owned());
    }
    let atlas = vm.text(atlas)?.to_owned();
    let sprite = vm.text(sprite)?.to_owned();
    if atlas == "minecraft:blocks" {
        Ok(format!("[{}]", identifier_path(&sprite)))
    } else {
        Ok(format!(
            "[{}@{}]",
            identifier_path(&sprite),
            identifier_path(&atlas)
        ))
    }
}
fn object_player_text(vm: &Vm, profile: Value, fallback: Option<Value>) -> Result<String> {
    if let Some(fallback) = fallback {
        return Ok(vm.text(fallback)?.to_owned());
    }
    let name = vm.obj(profile)?.get("#name");
    match name {
        Some(name) => Ok(format!("[{} head]", vm.text(name)?)),
        None => Ok("[unknown player head]".into()),
    }
}
fn data_source_field(vm: &Vm, value: Value) -> Result<Option<(&'static str, String)>> {
    Ok(match vm.kind(value)? {
        ENTITY_SOURCE => {
            let selector = vm
                .obj(value)?
                .get("#selector")
                .ok_or("entity data source selector")?;
            Some(("entity", compilable_source(vm, selector)?))
        }
        BLOCK_SOURCE => {
            let coordinates = vm
                .obj(value)?
                .get("#coordinates")
                .ok_or("block data source coordinates")?;
            Some(("block", compilable_source(vm, coordinates)?))
        }
        STORAGE_SOURCE => {
            let id = vm.obj(value)?.get("#id").ok_or("storage data source id")?;
            Some(("storage", vm.text(id)?.to_owned()))
        }
        _ => None,
    })
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stack {
    pub id: String,
    pub count: i32,
    pub components: BTreeMap<String, Vec<u8>>,
    pub removed: Vec<String>,
}
impl Stack {
    /// Account for retained wire data outside the guest's object heap.
    pub fn snapshot_bytes(&self) -> usize {
        self.id.len()
            + self.removed.iter().map(|k| k.len() + 32).sum::<usize>()
            + self
                .components
                .iter()
                .map(|(k, v)| k.len() + v.len() + 96)
                .sum::<usize>()
    }
}
pub const INVENTORY_BYTES: usize = 1024 * 1024;
#[derive(Clone, Debug, Default)]
pub struct Player {
    pub entity: i32,
    pub uuid: u128,
    pub selected: usize,
    pub inventory: Arc<[Stack]>,
    pub sneaking: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub inventory: Option<usize>,
    pub index: i32,
    pub x: i32,
    pub y: i32,
}
#[derive(Clone, Debug, Default)]
pub struct Game {
    pub registry: Arc<BTreeMap<String, BTreeSet<String>>>,
    pub items: BTreeMap<String, Value>,
    pub components: BTreeMap<String, Value>,
    pub blocks: BTreeMap<String, Value>,
    pub registered: BTreeMap<String, Value>,
    pub keys: BTreeMap<String, Value>,
    pub(crate) pressed: Value,
    pub(crate) edge: bool,
    pub client: Value,
    previous_inventory: Arc<[Stack]>,
    pub menu: Value,
    pub screen: Value,
    pub(crate) draws: Vec<Draw>,
    pub(crate) sent: Vec<(String, Value)>,
}
impl Game {
    pub(super) fn roots(&self) -> Vec<Value> {
        let mut roots = vec![self.client, self.menu, self.screen];
        for map in [
            &self.items,
            &self.components,
            &self.blocks,
            &self.registered,
            &self.keys,
        ] {
            roots.extend(map.values().copied());
        }
        roots.extend(self.sent.iter().map(|(_, v)| *v));
        roots
    }
}
pub(super) fn position(vm: &mut Vm, x: i32, y: i32, z: i32) -> Result<Value> {
    let pos = vm.alloc(POS)?;
    for (key, n) in [("x", x), ("y", y), ("z", z)] {
        vm.set(pos, key, I(n))?;
    }
    Ok(pos)
}
pub(super) fn field(vm: &mut Vm, m: &Method) -> Result<Option<Value>> {
    let v = match (m.owner.as_str(), m.name.as_str()) {
        (HAND, "MAIN_HAND" | "OFF_HAND") => vm.intern(HAND, &m.name)?,
        (STACK, "EMPTY") => empty(vm)?,
        (POS, "ZERO") => position(vm, 0, 0, 0)?,
        ("net/minecraft/core/registries/Registries", _) => vm.intern(class(&m.desc)?, &m.name)?,
        ("net/minecraft/world/item/Items", _) => {
            vm.intern(ITEM, &format!("minecraft:{}", m.name.to_ascii_lowercase()))?
        }
        ("net/minecraft/core/component/DataComponents", _) => vm.intern(
            class(&m.desc)?,
            &format!("minecraft:{}", m.name.to_ascii_lowercase()),
        )?,
        (ATLAS_SPRITE, "DEFAULT_ATLAS") => {
            vm.intern("net/minecraft/resources/Identifier", "minecraft:blocks")?
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}
pub(super) fn empty(vm: &mut Vm) -> Result<Value> {
    vm.intern(STACK, "minecraft:air")
}
fn stack_item(vm: &mut Vm, v: Value) -> Result<Value> {
    if let Some(item) = vm.obj(v)?.get("#item") {
        return Ok(item);
    }
    vm.intern(ITEM, "minecraft:air")
}
pub(super) fn stack_from_item(vm: &mut Vm, item: Value, count: i32) -> Result<Value> {
    let stack = vm.alloc(STACK)?;
    set_item(vm, stack, item, count)?;
    Ok(stack)
}
fn set_item(vm: &mut Vm, v: Value, item: Value, count: i32) -> Result<()> {
    vm.set(v, "#item", item)?;
    vm.set(v, "#count", I(count))?;
    if let Some(props) = vm.obj(item)?.get("#props") {
        for (k, x) in vm.obj(props)?.fields.clone() {
            if k.starts_with("#component/") {
                vm.set(v, &k, x)?;
            }
        }
    }
    Ok(())
}
pub(super) fn component(k: Value) -> Result<String> {
    Ok(format!("#component/{}", k.id()?))
}
pub fn stack(vm: &mut Vm, h: &mut Host, s: &Stack, wire: &dyn NativeWire) -> Result<Value> {
    if s.count <= 0 || s.id.is_empty() || s.id == "minecraft:air" {
        return empty(vm);
    }
    let item = if let Some(v) = h.game.items.get(&s.id) {
        *v
    } else {
        vm.intern(ITEM, &s.id)?
    };
    let value = stack_from_item(vm, item, s.count)?;
    for k in &s.removed {
        if let Some(ty) = h.game.components.get(k) {
            vm.set(value, &component(*ty)?, Null)?;
        }
    }
    for (key, data) in &s.components {
        if let Some(&ty) = h.game.components.get(key)
            && let Some(codec) = vm.obj(ty)?.get("#codec")
        {
            let x = wire::decode(vm, h, codec, data, wire)?;
            vm.set(value, &component(ty)?, x)?;
        }
    }
    Ok(value)
}
pub(super) fn at(vm: &Vm, v: Value, key: &str) -> Result<Value> {
    vm.obj(v)?
        .get(key)
        .ok_or_else(|| Error::new(format!("missing field {key}")))
}
fn inventory_item(vm: &Vm, inv: Value, i: usize) -> Result<Value> {
    vm.obj(at(vm, inv, "#items")?)?
        .elements
        .get(i)
        .copied()
        .ok_or_else(|| "inventory index".into())
}
fn add_slot(vm: &mut Vm, menu: Value, slot: Value) -> Result<Value> {
    let list = at(vm, menu, "slots")?;
    let next = vm.obj(list)?.elements.len();
    if next >= 292 {
        return Err("too many slots".into());
    }
    vm.set(slot, "index", I(next as i32))?;
    for (key, val) in [
        ("slots", slot),
        ("lastSlots", empty(vm)?),
        ("remoteSlots", Null),
    ] {
        let list = at(vm, menu, key)?;
        vm.reserve(32)?;
        vm.obj_mut(list)?.elements.push(val);
    }
    Ok(slot)
}
fn init_slot(vm: &mut Vm, v: Value, container: Value, i: Value, x: Value, y: Value) -> Result<()> {
    for (key, val) in [("container", container), ("slot", i), ("x", x), ("y", y)] {
        vm.set(v, key, val)?;
    }
    Ok(())
}
impl Runtime {
    /// Explicit Item.Properties overrides. Do not infer limits from asset or
    /// registry names, and never replace a stack's own component patch.
    pub fn stack_limits(&self) -> impl Iterator<Item = (&str, u32)> {
        self.host.game.items.iter().filter_map(|(id, &item)| {
            let properties = self.vm.obj(item).ok()?.get("#props")?;
            let n = self.vm.obj(properties).ok()?.get("#max")?.int().ok()?;
            (1..=99).contains(&n).then_some((id.as_str(), n as u32))
        })
    }
    pub fn update_player(&mut self, data: &Player, wire: &dyn NativeWire) -> Result<Value> {
        if data.selected >= 9
            || data.inventory.len() > 41
            || data
                .inventory
                .iter()
                .map(Stack::snapshot_bytes)
                .sum::<usize>()
                > INVENTORY_BYTES
        {
            return Err("invalid player inventory".into());
        }
        let (vm, h) = (&mut self.vm, &mut self.host);
        if h.game.client == Null {
            let mc = vm.alloc(MC)?;
            let player = vm.alloc(PLAYER)?;
            let level = vm.alloc(CLIENT_LEVEL)?;
            let inv = vm.alloc(INVENTORY)?;
            vm.set(mc, "player", player)?;
            vm.set(mc, "level", level)?;
            vm.set(player, "inventory", inv)?;
            vm.set(player, "containerMenu", Null)?;
            vm.set(mc, "screen", Null)?;
            vm.set(player, "level", level)?;
            vm.set(inv, "player", player)?;
            vm.set(level, "isClientSide", I(1))?;
            h.game.client = mc;
        }
        let player = at(vm, h.game.client, "player")?;
        let inv = at(vm, player, "inventory")?;
        vm.set(player, "#id", I(data.entity))?;
        let uuid = vm.intern("java/util/UUID", &format!("{:032x}", data.uuid))?;
        vm.set(player, "#uuid", uuid)?;
        vm.set(player, "#sneak", I(data.sneaking as i32))?;
        vm.set(inv, "selected", I(data.selected as i32))?;
        if h.game.previous_inventory == data.inventory && vm.obj(inv)?.get("#items").is_some() {
            return Ok(inv);
        }
        let mut items = vec![empty(vm)?; 41];
        // Keep receiver-applied components on matching slots between the
        // synchronization payload and the subsequent menu factory call.
        for (i, s) in data.inventory.iter().enumerate() {
            items[i] = if h.game.previous_inventory.get(i) == Some(s) {
                inventory_item(vm, inv, i)?
            } else {
                stack(vm, h, s, wire)?
            };
        }
        let list = vm.sequence(LIST, &items)?;
        let main = vm.sequence(LIST, &items[..36])?;
        vm.set(inv, "#items", list)?;
        vm.set(inv, "items", main)?;
        h.game.previous_inventory = Arc::clone(&data.inventory);
        Ok(inv)
    }
    pub fn open_menu(
        &mut self,
        id: &str,
        window: i32,
        data: &[u8],
        player: &Player,
        wire: &dyn NativeWire,
    ) -> Result<Vec<Slot>> {
        self.close_menu()?;
        self.vm.begin_callback()?;
        let inv = self.update_player(player, wire)?;
        let ty = *self.host.menus.get(id).ok_or("unregistered menu")?;
        let factory = self.menu_factory(id)?;
        let (vm, h) = (&mut self.vm, &mut self.host);
        let codec = at(vm, ty, "#codec")?;
        let extra = wire::decode(vm, h, codec, data, wire)?;
        let menu = vm.apply(h, factory, &[I(window), inv, extra])?;
        if at(vm, menu, "#type")? != ty || at(vm, menu, "containerId")? != I(window) {
            return Err("menu identity mismatch".into());
        }
        h.game.menu = menu;
        vm.set(at(vm, inv, "player")?, "containerMenu", menu)?;
        self.collect(&[])?;
        self.menu_slots()
    }
    pub fn menu_slots(&self) -> Result<Vec<Slot>> {
        let (vm, h) = (&self.vm, &self.host);
        let inv = at(vm, at(vm, h.game.client, "player")?, "inventory")?;
        let slots = at(vm, h.game.menu, "slots")?;
        let mut out = Vec::new();
        for &slot in &vm.obj(slots)?.elements {
            let index = at(vm, slot, "slot")?.int()?;
            let inventory = if at(vm, slot, "container")? == inv {
                if !(0..=40).contains(&index) {
                    return Err("player slot index".into());
                }
                Some(index as usize)
            } else {
                None
            };
            out.push(Slot {
                inventory,
                index,
                x: at(vm, slot, "x")?.int()?,
                y: at(vm, slot, "y")?.int()?,
            });
        }
        if out.is_empty() || out.len() > 292 {
            return Err("invalid menu size".into());
        }
        Ok(out)
    }
    pub fn close_menu(&mut self) -> Result<()> {
        let g = &mut self.host.game;
        if g.client != Null {
            self.vm
                .set(at(&self.vm, g.client, "player")?, "containerMenu", Null)?;
            self.vm.set(g.client, "screen", Null)?;
        }
        g.menu = Null;
        g.screen = Null;
        g.sent.clear();
        g.draws.clear();
        self.collect(&[])?;
        Ok(())
    }
    pub fn receive(
        &mut self,
        id: &str,
        data: &[u8],
        player: &Player,
        wire: &dyn NativeWire,
    ) -> Result<()> {
        let handler = *self.host.receivers.get(id).ok_or("unregistered receiver")?;
        let codec = *self.host.incoming.get(id).ok_or("unregistered payload")?;
        self.vm.begin_callback()?;
        self.update_player(player, wire)?;
        let (vm, h) = (&mut self.vm, &mut self.host);
        let payload = wire::decode(vm, h, codec, data, wire)?;
        let ctx = vm.alloc(CTX)?;
        vm.apply(h, handler, &[payload, ctx])?;
        self.collect(&[])?;
        Ok(())
    }
    pub fn discard_outgoing(&mut self) {
        self.host.game.sent.clear();
    }

    // Payloads created by a failed action or by an encoder must not be
    // forwarded on the next input. Never publish a partially encoded batch.
    pub fn take_outgoing(&mut self, wire: &dyn NativeWire) -> Result<Vec<(String, Vec<u8>)>> {
        let queued = std::mem::take(&mut self.host.game.sent);
        let result = queued
            .into_iter()
            .map(|(id, value)| {
                let codec = *self.host.outgoing.get(&id).ok_or("unregistered sender")?;
                let bytes = wire::encode(&mut self.vm, &mut self.host, codec, value, wire)?;
                Ok((id, bytes))
            })
            .collect();
        self.discard_outgoing();
        result
    }
    pub fn abort_event(&mut self) {
        self.discard_outgoing();
        self.host.game.draws.clear();
        let _ = self.collect(&[]);
    }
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
    let value = match (c, n, a) {
        (MC, "getInstance", []) if h.game.client != Null => h.game.client,
        (MC | "net/minecraft/util/thread/BlockableEventLoop", "execute" | "tell", [run]) => {
            vm.apply(h, *run, &[])?;
            Void
        }
        (CTX, "client", []) => h.game.client,
        (CTX, "player", []) => at(vm, h.game.client, "player")?,
        (NETWORK, "send", [payload]) => {
            if h.game.sent.len() >= 8 {
                return Err("send budget".into());
            }
            let ty = vm.call(
                h,
                *payload,
                &Method::new(
                    TYPE,
                    "type",
                    "()Lnet/minecraft/network/protocol/common/custom/CustomPacketPayload$Type;",
                ),
                &[],
            )?;
            let id = vm.text(at(vm, ty, "#id")?)?;
            if !h.outgoing.contains_key(id) {
                return Err("unregistered channel".into());
            }
            h.game.sent.push((id.to_owned(), *payload));
            Void
        }
        (LEVEL | CLIENT_LEVEL, "getPlayerByUUID", [uuid]) => {
            let player = at(vm, h.game.client, "player")?;
            if at(vm, player, "#uuid")? == *uuid {
                player
            } else {
                Null
            }
        }
        (LEVEL | CLIENT_LEVEL, "getEntity", [I(i)]) => {
            let player = at(vm, h.game.client, "player")?;
            if at(vm, player, "#id")? == I(*i) {
                player
            } else {
                Null
            }
        }
        (LEVEL | CLIENT_LEVEL, "isClientSide", []) => I(1),
        (POS | "net/minecraft/core/Vec3i", "getX" | "getY" | "getZ", []) => at(
            vm,
            o,
            match n {
                "getX" => "x",
                "getY" => "y",
                _ => "z",
            },
        )?,
        (PLAYER | "net/minecraft/world/entity/Entity", "blockPosition", []) => {
            position(vm, 0, 0, 0)?
        }
        (PLAYER, "getInventory", []) => at(vm, o, "inventory")?,
        (PLAYER | "net/minecraft/world/entity/Entity", "getUUID", []) => at(vm, o, "#uuid")?,
        (
            PLAYER
            | "net/minecraft/client/player/LocalPlayer"
            | "net/minecraft/world/entity/Entity",
            "level",
            [],
        ) => at(vm, o, "level")?,
        (PLAYER | "net/minecraft/world/entity/Entity", "getId", []) => at(vm, o, "#id")?,
        (PLAYER, "isShiftKeyDown", []) => at(vm, o, "#sneak")?,
        (PLAYER, "getItemInHand" | "getMainHandItem" | "getOffhandItem", _) => {
            let inv = at(vm, o, "inventory")?;
            let off = n == "getOffhandItem"
                || a.first()
                    .is_some_and(|v| vm.text(*v).ok() == Some("OFF_HAND"));
            inventory_item(
                vm,
                inv,
                if off {
                    40
                } else {
                    at(vm, inv, "selected")?.int()? as usize
                },
            )?
        }
        (INVENTORY, "getItem", [I(i)]) => inventory_item(vm, o, *i as usize)?,
        (INVENTORY, "getNonEquipmentItems", []) => at(vm, o, "items")?,
        (INVENTORY, "getSelectedSlot", []) => at(vm, o, "selected")?,
        (INVENTORY, "getSelectedItem", []) => {
            inventory_item(vm, o, at(vm, o, "selected")?.int()? as usize)?
        }
        (INVENTORY, "getContainerSize", []) => I(41),
        (LIST, "create" | "createWithCapacity", _) => vm.alloc(LIST)?,
        (LIST, "withSize", [I(n), item]) if (0..=4096).contains(n) => {
            vm.sequence(LIST, &vec![*item; *n as usize])?
        }
        ("net/minecraft/world/SimpleContainer", "<init>", [arr])
            if m.desc == "([Lnet/minecraft/world/item/ItemStack;)V" =>
        {
            let items = vm.sequence(LIST, &vm.obj(*arr)?.elements.clone())?;
            vm.set(o, "items", items)?;
            Void
        }
        ("net/minecraft/world/SimpleContainer", "<init>", [I(len)]) if (0..=4096).contains(len) => {
            let blank = empty(vm)?;
            let items = vm.sequence(LIST, &vec![blank; *len as usize])?;
            vm.set(o, "items", items)?;
            Void
        }
        (
            "net/minecraft/world/SimpleContainer" | "net/minecraft/world/Container",
            "getContainerSize",
            [],
        ) => I(vm.obj(at(vm, o, "items")?)?.elements.len() as i32),
        (MENU, "<init>", [ty, window]) => {
            vm.set(o, "#type", *ty)?;
            vm.set(o, "containerId", *window)?;
            for key in ["slots", "lastSlots", "remoteSlots", "dataSlots"] {
                let list = vm.alloc(LIST)?;
                vm.set(o, key, list)?;
            }
            Void
        }
        (MENU, "getSlot", [I(i)]) => *vm
            .obj(at(vm, o, "slots")?)?
            .elements
            .get(*i as usize)
            .ok_or("menu slot")?,
        (MENU, "addSlot", [slot]) => add_slot(vm, o, *slot)?,
        (
            MENU,
            "addStandardInventorySlots" | "addInventorySlots" | "addInventoryHotbarSlots",
            [inv, I(x), I(y)],
        ) => {
            for row in 0..4 {
                if row < 3 && n == "addInventoryHotbarSlots" || row == 3 && n == "addInventorySlots"
                {
                    continue;
                }
                for col in 0..9 {
                    let i = if row == 3 { col } else { 9 + row * 9 + col };
                    let sy = if n == "addInventoryHotbarSlots" {
                        0
                    } else if row == 3 {
                        58
                    } else {
                        18 * row
                    };
                    let slot = vm.alloc(SLOT)?;
                    init_slot(
                        vm,
                        slot,
                        *inv,
                        I(i),
                        I(x.wrapping_add(col * 18)),
                        I(y.wrapping_add(sy)),
                    )?;
                    add_slot(vm, o, slot)?;
                }
            }
            Void
        }
        (SLOT, "<init>", [container, i, x, y]) => {
            init_slot(vm, o, *container, *i, *x, *y)?;
            Void
        }
        (SLOT, "getContainerSlot", []) => at(vm, o, "slot")?,
        (SLOT, "isActive" | "mayPlace" | "mayPickup", _) => I(1),
        (ITEM | "net/minecraft/world/item/BlockItem", "getDefaultInstance", []) => {
            stack_from_item(vm, o, 1)?
        }
        (STACK, "<init>", [item]) => {
            set_item(vm, o, *item, 1)?;
            Void
        }
        (STACK, "<init>", [item, I(count)]) => {
            set_item(vm, o, *item, *count)?;
            Void
        }
        (STACK, "isEmpty", []) => I((vm.obj(o)?.get("#count").unwrap_or(I(0)).int()? <= 0) as i32),
        (STACK, "getItem", []) => stack_item(vm, o)?,
        (STACK, "is", [holder]) if m.desc.starts_with("(Lnet/minecraft/core/Holder;") => {
            I((stack_item(vm, o)? == at(vm, *holder, "#value")?) as i32)
        }
        (STACK, "is", [item]) if !vm.kind(*item)?.ends_with("TagKey") => {
            I((stack_item(vm, o)? == *item) as i32)
        }
        (STACK, "getCount", []) => vm.obj(o)?.get("#count").unwrap_or(I(0)),
        (STACK, "get" | "getOrDefault" | "has" | "set" | "remove", [ty, ..]) => {
            let key = component(*ty)?;
            let cur = vm.obj(o)?.get(&key).filter(|v| *v != Null);
            match n {
                "has" => I(cur.is_some() as i32),
                "getOrDefault" => cur.unwrap_or(*a.get(1).ok_or("default value")?),
                "set" | "remove" => {
                    if o == empty(vm)? {
                        return Err("empty stack is immutable".into());
                    }
                    vm.set(o, &key, a.get(1).copied().unwrap_or(Null))?;
                    cur.unwrap_or(Null)
                }
                _ => cur.unwrap_or(Null),
            }
        }
        (
            "net/minecraft/network/chat/Component",
            "translatable" | "literal" | "translatableWithFallback",
            [k, ..],
        ) => {
            let text = vm.named(
                "net/minecraft/network/chat/MutableComponent",
                &vm.text(*k)?.to_owned(),
            )?;
            if n != "literal" {
                vm.set(text, "#key", *k)?;
            }
            if n == "translatableWithFallback"
                && let Some(fallback) = a.get(1)
            {
                vm.set(text, "#fallback", *fallback)?;
            }
            if let Some(args) = a
                .last()
                .filter(|arg| vm.kind(**arg).is_ok_and(|c| c.starts_with('[')))
            {
                vm.set(text, "#args", *args)?;
            }
            text
        }
        ("net/minecraft/network/chat/Component", "keybind", [name]) => {
            let text = vm.named(
                "net/minecraft/network/chat/MutableComponent",
                &vm.text(*name)?.to_owned(),
            )?;
            vm.set(text, "#keybind", *name)?;
            text
        }
        ("net/minecraft/network/chat/Component", "score", [name, objective]) => {
            let text = vm.named(
                "net/minecraft/network/chat/MutableComponent",
                &vm.text(*name)?.to_owned(),
            )?;
            vm.set(text, "#score_name", *name)?;
            vm.set(text, "#score_objective", *objective)?;
            text
        }
        ("net/minecraft/network/chat/Component", "empty", []) => {
            vm.named("net/minecraft/network/chat/MutableComponent", "")?
        }
        ("net/minecraft/network/chat/MutableComponent", "withStyle" | "setStyle", _) => o,
        (
            "net/minecraft/network/chat/Component",
            "object",
            [info],
        )
        | (
            "net/minecraft/network/chat/Component",
            "object",
            [info, _],
        ) => {
            let fallback = a.get(1).copied();
            let kind = vm.kind(*info)?.to_owned();
            let component = match kind.as_str() {
                ATLAS_SPRITE => {
                    let atlas = vm.obj(*info)?.get("#atlas").ok_or("atlas sprite")?;
                    let sprite = vm.obj(*info)?.get("#sprite").ok_or("atlas sprite")?;
                    let text = object_atlas_text(vm, atlas, sprite, fallback)?;
                    let component = vm.named("net/minecraft/network/chat/MutableComponent", &text)?;
                    let object_kind = vm.string("atlas")?;
                    vm.set(component, "#object_kind", object_kind)?;
                    vm.set(component, "#atlas", atlas)?;
                    vm.set(component, "#sprite", sprite)?;
                    if let Some(fallback) = fallback {
                        vm.set(component, "#fallback", fallback)?;
                    }
                    component
                }
                PLAYER_SPRITE => {
                    let player = vm.obj(*info)?.get("#player").ok_or("player sprite")?;
                    let hat = vm.obj(*info)?.get("#hat").unwrap_or(I(1));
                    let text = object_player_text(vm, player, fallback)?;
                    let component = vm.named("net/minecraft/network/chat/MutableComponent", &text)?;
                    let object_kind = vm.string("player")?;
                    vm.set(component, "#object_kind", object_kind)?;
                    vm.set(component, "#player", player)?;
                    vm.set(component, "#hat", hat)?;
                    if let Some(fallback) = fallback {
                        vm.set(component, "#fallback", fallback)?;
                    }
                    component
                }
                _ => return Err("unsupported object component".into()),
            };
            component
        }
        ("net/minecraft/network/chat/Component", "selector", [selector, separator]) => {
            let source = compilable_source(vm, *selector)?;
            let component = vm.named("net/minecraft/network/chat/MutableComponent", &source)?;
            let value = if vm.kind(*selector).ok() == Some(COMPILABLE) {
                *selector
            } else {
                compilable_new(vm, &source, Null)?
            };
            vm.set(component, "#selector", value)?;
            if let Some(separator) = optional_some(vm, *separator)? {
                vm.set(component, "#separator", separator)?;
            }
            component
        }
        (
            "net/minecraft/network/chat/Component",
            "nbt",
            [path, interpret, plain, separator, data_source],
        ) => {
            let source = compilable_source(vm, *path)?;
            let component = vm.named("net/minecraft/network/chat/MutableComponent", &source)?;
            let value = if vm.kind(*path).ok() == Some(COMPILABLE) {
                *path
            } else {
                compilable_new(vm, &source, Null)?
            };
            vm.set(component, "#nbt_path", value)?;
            let interpret_value = I(interpret.boolean()? as i32);
            vm.set(component, "#nbt_interpret", interpret_value)?;
            let plain_value = I(plain.boolean()? as i32);
            vm.set(component, "#nbt_plain", plain_value)?;
            if let Some(separator) = optional_some(vm, *separator)? {
                vm.set(component, "#separator", separator)?;
            }
            vm.set(component, "#data_source", *data_source)?;
            if let Some((field, value)) = data_source_field(vm, *data_source)? {
                let key = match field {
                    "entity" => "#nbt_entity",
                    "block" => "#nbt_block",
                    "storage" => "#nbt_storage",
                    _ => "#nbt_entity",
                };
                let text = vm.string(&value)?;
                vm.set(component, key, text)?;
            }
            component
        }
        (COMPILABLE, "source", []) => {
            if let Some(source) = vm.obj(o)?.get("#source") {
                source
            } else {
                let text = compilable_source(vm, o)?;
                vm.string(&text)?
            }
        }
        (COMPILABLE, "compiled", []) => vm.obj(o)?.get("#compiled").unwrap_or(Null),
        (COMPILABLE, "toString", []) => {
            let text = compilable_source(vm, o)?;
            vm.string(&text)?
        }
        (COMPILABLE, "equals", [other]) => {
            let equal = vm.kind(*other).ok() == Some(COMPILABLE)
                && compilable_source(vm, o)? == compilable_source(vm, *other)?;
            I(equal as i32)
        }
        (COMPILABLE, "hashCode", []) => {
            let text = compilable_source(vm, o)?;
            let hash = text.encode_utf16().fold(0i32, |hash, unit| {
                hash.wrapping_mul(31).wrapping_add(i32::from(unit))
            });
            I(hash)
        }
        (ATLAS_SPRITE, "<init>", [atlas, sprite]) => {
            let text = vm.text(*sprite)?.to_owned();
            vm.set(o, "#atlas", *atlas)?;
            vm.set(o, "#sprite", *sprite)?;
            vm.obj_mut(o)?.text = text;
            Void
        }
        (ATLAS_SPRITE, "atlas", []) => vm.obj(o)?.get("#atlas").ok_or("atlas sprite")?,
        (ATLAS_SPRITE, "sprite", []) => vm.obj(o)?.get("#sprite").ok_or("atlas sprite")?,
        (PLAYER_SPRITE, "<init>", [player, hat]) => {
            let text = profile_name(vm, *player)?.unwrap_or_default();
            vm.set(o, "#player", *player)?;
            let hat_value = I(hat.boolean()? as i32);
            vm.set(o, "#hat", hat_value)?;
            vm.obj_mut(o)?.text = text;
            Void
        }
        (PLAYER_SPRITE, "player", []) => vm.obj(o)?.get("#player").ok_or("player sprite")?,
        (PLAYER_SPRITE, "hat", []) => vm.obj(o)?.get("#hat").unwrap_or(I(1)),
        (RESOLVABLE_PROFILE, "createUnresolved", [arg]) => {
            let text = vm.text(*arg)?.to_owned();
            let profile = vm.alloc(RESOLVABLE_PROFILE)?;
            if vm.kind(*arg).ok() == Some("java/util/UUID") {
                vm.set(profile, "#uuid", *arg)?;
            } else {
                vm.set(profile, "#name", *arg)?;
            }
            vm.obj_mut(profile)?.text = text;
            profile
        }
        (RESOLVABLE_PROFILE, "name", []) => {
            let optional = vm.alloc("java/util/Optional")?;
            if let Some(name) = vm.obj(o)?.get("#name") {
                vm.set(optional, "#some", name)?;
            }
            optional
        }
        (ENTITY_SOURCE, "<init>", [selector]) => {
            let text = compilable_source(vm, *selector)?;
            vm.set(o, "#selector", *selector)?;
            vm.obj_mut(o)?.text = text;
            Void
        }
        (ENTITY_SOURCE, "selector", []) => vm.obj(o)?.get("#selector").ok_or("entity data source")?,
        (BLOCK_SOURCE, "<init>", [coordinates]) => {
            let text = compilable_source(vm, *coordinates)?;
            vm.set(o, "#coordinates", *coordinates)?;
            vm.obj_mut(o)?.text = text;
            Void
        }
        (BLOCK_SOURCE, "coordinates", []) => vm
            .obj(o)?
            .get("#coordinates")
            .ok_or("block data source")?,
        (STORAGE_SOURCE, "<init>", [id]) => {
            let text = vm.text(*id)?.to_owned();
            vm.set(o, "#id", *id)?;
            vm.obj_mut(o)?.text = text;
            Void
        }
        (STORAGE_SOURCE, "id", []) => vm.obj(o)?.get("#id").ok_or("storage data source")?,
        (NBT_PATH, "of", [source]) => {
            let text = vm.text(*source)?.to_owned();
            vm.named(NBT_PATH, &text)?
        }
        (NBT_PATH, "asString" | "toString", []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(&text)?
        }
        (
            "net/minecraft/network/chat/Component" | "net/minecraft/network/chat/MutableComponent",
            "getString",
            [],
        ) => vm.string(&vm.text(o)?.to_owned())?,

        _ => return Ok(None),
    };
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_snapshot_retains_only_unchanged_stack_views() {
        let mut rt = Runtime {
            vm: Vm::new(Default::default(), Default::default()),
            host: Host::default(),
        };
        let item = |id: &str| Stack {
            id: id.to_owned(),
            count: 1,
            ..Default::default()
        };
        let mut data = Player {
            inventory: vec![item("example:first"), item("example:second")].into(),
            ..Default::default()
        };
        let inv = rt.update_player(&data, &()).unwrap();
        let item0 = inventory_item(&rt.vm, inv, 0).unwrap();
        let item1 = inventory_item(&rt.vm, inv, 1).unwrap();
        rt.vm.set(item1, "#payload", I(4)).unwrap();
        data.selected = 1;
        rt.update_player(&data, &()).unwrap();
        assert_eq!(at(&rt.vm, inv, "selected").unwrap(), I(1));
        assert!(Arc::ptr_eq(
            &data.inventory,
            &rt.host.game.previous_inventory
        ));
        Arc::make_mut(&mut data.inventory)[0].count = 2;
        rt.update_player(&data, &()).unwrap();
        rt.collect(&[]).unwrap();
        assert_ne!(inventory_item(&rt.vm, inv, 0).unwrap(), item0);
        assert!(rt.vm.obj(item0).is_err());
        assert_eq!(inventory_item(&rt.vm, inv, 1).unwrap(), item1);
        assert_eq!(at(&rt.vm, item1, "#payload").unwrap(), I(4));
        Arc::make_mut(&mut data.inventory)[1]
            .components
            .insert("demo:large".into(), vec![0; INVENTORY_BYTES]);
        assert!(rt.update_player(&data, &()).is_err());
        assert_eq!(inventory_item(&rt.vm, inv, 1).unwrap(), item1);
    }
}
