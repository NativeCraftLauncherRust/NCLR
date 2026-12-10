//! The Java mod bridge's server tick: the one place the game hands its state to
//! the embedded JVM. The bridge crate (horizon-jvm) installs it at startup; with no
//! Java mods the hook is empty, so a plain game pays nothing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// What one online player looks like to the mods, at the end of a server tick.
#[derive(Clone)]
pub struct JavaPlayer {
    /// UUID in hyphenated form.
    pub uuid: String,
    pub name: String,
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// minecraft:overworld, ...
    pub dimension: String,
    pub game_mode: i32,
    pub health: f32,
    pub food: i32,
    pub saturation: f32,
    pub permission: u8,
    pub sneaking: bool,
    pub input: u8,
    pub inventory: Vec<String>,
}

/// A server tick as Java mods hear it.
pub struct JavaTick {
    /// The server's tick number.
    pub number: i64,
    /// Whether a dedicated server runs rather than a window's.
    pub dedicated: bool,
    /// The world folder mods' commands read.
    pub world: std::path::PathBuf,
    pub players: Vec<JavaPlayer>,
    pub chat: Vec<(String, String)>,
    pub broken_blocks: Vec<JavaBlockBreak>,
}

pub struct JavaBlockBreak {
    pub uuid: String,
    pub dimension: String,
    pub position: [i32; 3],
    pub state: String,
}

pub struct JavaBreakRequest {
    pub block: JavaBlockBreak,
    pub selected: i32,
}

#[derive(Clone, Copy)]
pub enum JavaBreakResult {
    Continue,
    ContinueWithCallback,
    Cancel,
    Handled,
}

/// Read access borrowed from the authoritative game for this tick.
pub trait JavaWorld {
    fn block(&self, dimension: &str, position: [i32; 3]) -> Option<String>;
    fn light(&self, _dimension: &str, _position: [i32; 3]) -> Option<u8> {
        None
    }
    fn chunk_revision(&self, _dimension: &str, _cx: i32, _cz: i32) -> i64 {
        -1
    }
    fn section_ids(
        &self,
        _dimension: &str,
        _cx: i32,
        _sy: i32,
        _cz: i32,
        _out: &mut [i32],
    ) -> Option<bool> {
        None
    }
    fn state_name(&self, _id: i32) -> Option<String> {
        None
    }
}

/// A request a mod sent for the game to apply after the Java call returns.
pub enum JavaAction {
    /// A system line in every player's chat.
    Broadcast(String),
    /// A system line in one player's chat.
    Tell {
        uuid: String,
        text: String,
    },
    /// A line over one player's hotbar.
    Overlay {
        uuid: String,
        text: String,
    },
    SetBlock {
        dimension: String,
        position: [i32; 3],
        state: String,
    },
    DropItem {
        dimension: String,
        position: [f64; 3],
        velocity: [f64; 3],
        item: String,
        count: u32,
    },
    SetSlot {
        uuid: String,
        slot: usize,
        item: Option<String>,
    },
    SetFood {
        uuid: String,
        food: i32,
        saturation: f32,
    },
    SetAbilities {
        uuid: String,
        game_mode: i32,
        flags: i8,
        flying_speed: f32,
        walking_speed: f32,
    },
    GameRule {
        id: String,
        value: String,
    },
    WorldSpawn {
        dimension: String,
        position: [i32; 3],
        yaw: f32,
        pitch: f32,
    },
    LevelEvent {
        dimension: String,
        id: i32,
        position: [i32; 3],
        data: i32,
    },
    HudFrame {
        uuid: String,
        frame: String,
    },
    /// The player's Java screen opened or closed: its input is theirs now.
    ClientScreen {
        uuid: String,
        open: bool,
    },
}

/// What the bridge does with a tick.
pub trait Protocol: Send {
    /// One server tick, after the last level ticked.
    fn tick(&mut self, tick: JavaTick, world: &dyn JavaWorld) -> Vec<JavaAction>;
    fn before_break(
        &mut self,
        request: &JavaBreakRequest,
        world: &dyn JavaWorld,
    ) -> (JavaBreakResult, Vec<JavaAction>);
    fn after_break(&mut self, block: &JavaBlockBreak, world: &dyn JavaWorld) -> Vec<JavaAction>;
}

/// A bridge's protocol, built once and shared by the server thread.
pub struct Bridge {
    protocol: Mutex<Box<dyn Protocol>>,
}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Enable game events only while the launcher is running the selected Java mods.
pub fn set_active(active: bool) {
    ACTIVE.store(active, Ordering::Release);
}

/// Where one line of a Java screen's input JSON goes (the bridge).
type ScreenInput = fn(&str, &str);

static SCREEN_INPUT: OnceLock<ScreenInput> = OnceLock::new();

/// Installs the bridge's screen input; the first install wins.
pub fn set_screen_input(input: ScreenInput) -> bool {
    SCREEN_INPUT.set(input).is_ok()
}

/// Whether a bridge takes input for a Java screen.
pub fn screen_input_installed() -> bool {
    SCREEN_INPUT.get().is_some()
}

/// One line of a Java screen's input ("size", "move", "press", ...): false without a bridge.
pub fn screen_input(uuid: &str, input: &str) -> bool {
    let Some(sink) = SCREEN_INPUT.get() else {
        return false;
    };
    sink(uuid, input);
    true
}

/// The scancodes the mods' key bindings use (the bridge), and the player whose client runs.
type BoundKeys = fn() -> Vec<i32>;
type MainPlayer = fn() -> Option<String>;

static BOUND_KEYS: OnceLock<BoundKeys> = OnceLock::new();
static MAIN_PLAYER: OnceLock<MainPlayer> = OnceLock::new();

/// Installs the bridge's key binding lookup and local player; the first install wins.
pub fn set_key_bindings(bound: BoundKeys, main: MainPlayer) -> bool {
    let bound_set = BOUND_KEYS.set(bound).is_ok();
    let main_set = MAIN_PLAYER.set(main).is_ok();
    bound_set && main_set
}

/// The scancodes the mods' key bindings use; empty without a bridge.
pub fn bound_keys() -> Vec<i32> {
    BOUND_KEYS.get().map_or_else(Vec::new, |bound| bound())
}

/// The UUID of the player whose client runs now: the one a bind input goes to.
pub fn main_player() -> Option<String> {
    MAIN_PLAYER.get().and_then(|main| main())
}

/// Installs the bridge; the first install wins, and the builder runs now.
pub fn install(build: &(dyn Fn() -> Box<dyn Protocol> + Send + Sync)) -> bool {
    BRIDGE
        .set(Bridge {
            protocol: Mutex::new(build()),
        })
        .is_ok()
}

/// Whether a Java bridge is installed.
pub fn installed() -> bool {
    ACTIVE.load(Ordering::Acquire) && BRIDGE.get().is_some()
}

/// Hands one tick to the installed bridge, if any, and collects what it asked
/// the game to deliver. A poisoned lock still yields its protocol.
pub fn tick(tick: JavaTick, world: &dyn JavaWorld) -> Vec<JavaAction> {
    with_protocol(|protocol| protocol.tick(tick, world)).unwrap_or_default()
}

pub fn before_break(
    request: &JavaBreakRequest,
    world: &dyn JavaWorld,
) -> (JavaBreakResult, Vec<JavaAction>) {
    with_protocol(|protocol| protocol.before_break(request, world))
        .unwrap_or((JavaBreakResult::Continue, Vec::new()))
}

pub fn after_break(block: &JavaBlockBreak, world: &dyn JavaWorld) -> Vec<JavaAction> {
    with_protocol(|protocol| protocol.after_break(block, world)).unwrap_or_default()
}

fn with_protocol<T>(call: impl FnOnce(&mut dyn Protocol) -> T) -> Option<T> {
    let bridge = BRIDGE.get().filter(|_| ACTIVE.load(Ordering::Acquire))?;
    let mut protocol = bridge
        .protocol
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Some(call(protocol.as_mut()))
}
