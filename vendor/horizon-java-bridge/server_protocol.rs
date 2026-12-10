use crate::events::{self, Event, Player};
use crate::world::{self, Blocks};
use horizon_client::java_server_tick::{
    JavaAction, JavaBlockBreak, JavaBreakRequest, JavaBreakResult, JavaPlayer, JavaTick, JavaWorld,
    Protocol,
};
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// What the bridge does with every server tick the game hands it.
#[derive(Default)]
pub struct ServerProtocol {
    world: PathBuf,
    online: BTreeSet<String>,
    inventories: BTreeMap<String, Vec<String>>,
}

struct BorrowedBlocks<'a>(&'a dyn JavaWorld);

impl Blocks for BorrowedBlocks<'_> {
    fn block(&self, dimension: &str, x: i32, y: i32, z: i32) -> Option<String> {
        self.0.block(dimension, [x, y, z])
    }

    fn light(&self, dimension: &str, x: i32, y: i32, z: i32) -> Option<u8> {
        self.0.light(dimension, [x, y, z])
    }

    fn chunk_revision(&self, dimension: &str, cx: i32, cz: i32) -> i64 {
        self.0.chunk_revision(dimension, cx, cz)
    }

    fn section_ids(
        &self,
        dimension: &str,
        cx: i32,
        sy: i32,
        cz: i32,
        out: &mut [i32],
    ) -> Option<bool> {
        self.0.section_ids(dimension, cx, sy, cz, out)
    }

    fn state_name(&self, id: i32) -> Option<String> {
        self.0.state_name(id)
    }
}

impl Protocol for ServerProtocol {
    fn tick(&mut self, tick: JavaTick, world: &dyn JavaWorld) -> Vec<JavaAction> {
        let changed_world = self.world != tick.world || tick.number == 1;
        let players: Vec<Player> = tick
            .players
            .iter()
            .map(|snapshot| {
                let mut player = player(snapshot);
                if changed_world
                    || self.inventories.get(&snapshot.uuid) != Some(&snapshot.inventory)
                {
                    player.inventory = Some(snapshot.inventory.clone());
                }
                player
            })
            .collect();
        let online: BTreeSet<String> = players.iter().map(|player| player.uuid.clone()).collect();
        let mut events: Vec<_> = self
            .online
            .iter()
            .filter(|uuid| changed_world || !online.contains(*uuid))
            .map(|uuid| Event::Left { uuid: uuid.clone() })
            .collect();
        events.extend(
            online
                .iter()
                .filter(|uuid| changed_world || !self.online.contains(*uuid))
                .map(|uuid| Event::Joined { uuid: uuid.clone() }),
        );
        events.extend(
            tick.chat
                .into_iter()
                .filter(|(uuid, _)| online.contains(uuid))
                .map(|(uuid, text)| Event::Chat { uuid, text }),
        );
        events.extend(
            tick.broken_blocks
                .into_iter()
                .filter(|event| {
                    players.iter().any(|player| {
                        player.uuid == event.uuid && player.dimension == event.dimension
                    })
                })
                .map(|event| Event::Block {
                    uuid: event.uuid,
                    position: event.position,
                    state: event.state,
                    placed: false,
                }),
        );
        let result = world::with_blocks(&BorrowedBlocks(world), || {
            events::server_tick(tick.number, tick.dedicated, &tick.world, &players, &events)
        });
        // A failed callback can leave half a batch in the bridge's queue.
        let actions = events::take_actions();
        if let Err(error) = result {
            log::warn!("Java mods: the server tick failed: {error}");
            return Vec::new();
        }
        self.world = tick.world;
        self.online = online;
        self.inventories = tick
            .players
            .into_iter()
            .map(|p| (p.uuid, p.inventory))
            .collect();
        for action in &actions {
            if let events::Action::SetSlot { uuid, .. } = action {
                self.inventories.remove(uuid);
            }
        }
        actions.into_iter().filter_map(game_action).collect()
    }

    fn before_break(
        &mut self,
        request: &JavaBreakRequest,
        world: &dyn JavaWorld,
    ) -> (JavaBreakResult, Vec<JavaAction>) {
        let b = &request.block;
        let result = world::with_blocks(&BorrowedBlocks(world), || {
            events::break_block(
                &b.uuid,
                &b.dimension,
                b.position,
                &b.state,
                request.selected,
            )
        });
        let actions = events::take_actions();
        let decision = match result {
            Ok(events::BreakResult::Cancelled) => JavaBreakResult::Cancel,
            Ok(events::BreakResult::Horizon { after: true }) => {
                JavaBreakResult::ContinueWithCallback
            }
            Ok(events::BreakResult::Horizon { after: false }) => JavaBreakResult::Continue,
            Ok(events::BreakResult::Java) => JavaBreakResult::Handled,
            Err(error) => {
                log::warn!("Java mods: block break callback failed: {error}");
                self.inventories.remove(&b.uuid);
                return (JavaBreakResult::Continue, Vec::new());
            }
        };
        self.inventories.remove(&b.uuid);
        (
            decision,
            actions.into_iter().filter_map(game_action).collect(),
        )
    }

    fn after_break(&mut self, block: &JavaBlockBreak, world: &dyn JavaWorld) -> Vec<JavaAction> {
        let result = world::with_blocks(&BorrowedBlocks(world), || {
            events::after_break(&block.uuid, &block.dimension, block.position, &block.state)
        });
        let actions = events::take_actions();
        self.inventories.remove(&block.uuid);
        if let Err(error) = result {
            log::warn!("Java mods: block break completion callback failed: {error}");
            return Vec::new();
        }
        actions.into_iter().filter_map(game_action).collect()
    }
}

fn game_action(action: events::Action) -> Option<JavaAction> {
    match action {
        events::Action::Broadcast { text } => Some(JavaAction::Broadcast(plain(&text))),
        events::Action::Tell { uuid, text } => Some(JavaAction::Tell {
            uuid,
            text: plain(&text),
        }),
        events::Action::Overlay { uuid, text } => Some(JavaAction::Overlay {
            uuid,
            text: plain(&text),
        }),
        events::Action::SetBlock {
            dimension,
            position,
            state,
        } => Some(JavaAction::SetBlock {
            dimension,
            position,
            state,
        }),
        events::Action::DropItem {
            dimension,
            position,
            velocity,
            item,
            count,
        } if count > 0 => Some(JavaAction::DropItem {
            dimension,
            position,
            velocity,
            item,
            count: count as u32,
        }),
        events::Action::SetSlot { uuid, slot, item } => {
            Some(JavaAction::SetSlot { uuid, slot, item })
        }
        events::Action::Food {
            uuid,
            food,
            saturation,
        } => Some(JavaAction::SetFood {
            uuid,
            food,
            saturation,
        }),
        events::Action::Abilities {
            uuid,
            game_mode,
            flags,
            flying_speed,
            walking_speed,
        } => Some(JavaAction::SetAbilities {
            uuid,
            game_mode,
            flags,
            flying_speed,
            walking_speed,
        }),
        events::Action::GameRule { id, value } => Some(JavaAction::GameRule { id, value }),
        events::Action::WorldSpawn {
            dimension,
            position,
            yaw,
            pitch,
        } => Some(JavaAction::WorldSpawn {
            dimension,
            position,
            yaw,
            pitch,
        }),
        events::Action::LevelEvent {
            dimension,
            id,
            position,
            data,
            ..
        } => Some(JavaAction::LevelEvent {
            dimension,
            id,
            position,
            data,
        }),
        events::Action::HudFrame { uuid, frame } => Some(JavaAction::HudFrame { uuid, frame }),
        events::Action::ClientScreen { uuid, open } => {
            Some(JavaAction::ClientScreen { uuid, open })
        }
        _ => None,
    }
}

fn player(g: &JavaPlayer) -> Player {
    Player {
        uuid: g.uuid.clone(),
        name: g.name.clone(),
        position: g.position,
        yaw: g.yaw,
        pitch: g.pitch,
        dimension: g.dimension.clone(),
        game_mode: g.game_mode,
        health: g.health,
        food: g.food,
        saturation: g.saturation,
        permission: g.permission,
        sneaking: g.sneaking,
        input: g.input,
        inventory: None,
    }
}

/// The text of a JSON text component the mods sent: its text, else its parts'.
fn plain(json: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return json.to_owned();
    };
    let mut out = String::new();
    collect(&value, &mut out);
    out
}

fn collect(value: &serde_json::Value, out: &mut String) {
    match value {
        serde_json::Value::String(text) => out.push_str(text),
        serde_json::Value::Array(items) => items.iter().for_each(|item| collect(item, out)),
        serde_json::Value::Object(map) => {
            if let Some(text) = map.get("text").and_then(|t| t.as_str()) {
                out.push_str(text);
            } else if let Some(key) = map.get("translate").and_then(|t| t.as_str()) {
                out.push_str(key);
            }
            for key in ["extra", "with"] {
                if let Some(item) = map.get(key) {
                    collect(item, out);
                }
            }
        }
        _ => {}
    }
}

/// Installs this protocol in the game. The first install wins.
pub fn install() -> bool {
    horizon_client::java_server_tick::set_screen_input(forward_screen_input);
    horizon_client::java_server_tick::set_key_bindings(forward_bound_keys, forward_main_player);
    horizon_client::java_server_tick::install(&|| Box::new(ServerProtocol::default()))
}

/// The game's input for a Java screen, run by the screen's own code.
fn forward_screen_input(uuid: &str, input: &str) {
    let _ = crate::events::screen_input(uuid, input);
}

/// The SDL scancodes the mods' key bindings use.
fn forward_bound_keys() -> Vec<i32> {
    crate::events::bound_keys().unwrap_or_default()
}

/// `HorizonClient.mainPlayer()`: the player whose client runs, a bind input's player.
fn forward_main_player() -> Option<String> {
    let bridge = crate::get()?;
    let mut env = bridge.vm().attach_current_thread_permanently().ok()?;
    let class = bridge
        .find_class(&mut env, "dev/horizonlab/platform/HorizonClient")
        .ok()?;
    let value = env
        .call_static_method(class, "mainPlayer", "()Ljava/lang/String;", &[])
        .ok()?
        .l()
        .ok()?;
    if value.is_null() {
        return None;
    }
    let text: String = env
        .get_string(&jni::objects::JString::from(value))
        .ok()?
        .into();
    (!text.is_empty()).then_some(text)
}
