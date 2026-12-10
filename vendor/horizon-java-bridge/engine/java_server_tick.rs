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
}

/// A line a mod sent for the game to deliver.
pub enum JavaLine {
    /// A system line in every player's chat.
    Broadcast(String),
    /// A system line in one player's chat.
    Tell { uuid: String, text: String },
    /// A line over one player's hotbar.
    Overlay { uuid: String, text: String },
}

/// Where the protocol leaves what the mods asked for. The game applies the lines
/// after the protocol returns, so the protocol never touches the game.
pub trait JavaSink {
    fn line(&mut self, line: JavaLine);
}

/// What the bridge does with a tick.
pub trait Protocol: Send {
    /// One server tick, after the last level ticked.
    fn tick(&mut self, tick: JavaTick, out: &mut dyn JavaSink);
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
pub fn tick(tick: JavaTick) -> Vec<JavaLine> {
    let Some(bridge) = BRIDGE.get() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut protocol = bridge
        .protocol
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    protocol.tick(tick, &mut out);
    out
}

impl JavaSink for Vec<JavaLine> {
    fn line(&mut self, line: JavaLine) {
        self.push(line);
    }
}
