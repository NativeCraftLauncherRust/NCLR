use crate::events::{self, Event, Player};
use horizon_client::java_server_tick::{JavaLine, JavaPlayer, JavaSink, JavaTick, Protocol};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// What the bridge does with every server tick the game hands it.
#[derive(Default)]
pub struct ServerProtocol {
    world: PathBuf,
    online: BTreeSet<String>,
}

impl Protocol for ServerProtocol {
    fn tick(&mut self, tick: JavaTick, out: &mut dyn JavaSink) {
        let players: Vec<Player> = tick.players.iter().map(player).collect();
        let online: BTreeSet<String> = players.iter().map(|player| player.uuid.clone()).collect();
        let changed_world = self.world != tick.world || tick.number == 1;
        let mut events: Vec<_> = self.online.iter()
            .filter(|uuid| changed_world || !online.contains(*uuid))
            .map(|uuid| Event::Left { uuid: uuid.clone() })
            .collect();
        events.extend(online.iter()
            .filter(|uuid| changed_world || !self.online.contains(*uuid))
            .map(|uuid| Event::Joined { uuid: uuid.clone() }));
        events.extend(tick.chat.into_iter()
            .filter(|(uuid, _)| online.contains(uuid))
            .map(|(uuid, text)| Event::Chat { uuid, text }));
        if let Err(error) = events::server_tick(tick.number, tick.dedicated, &tick.world, &players, &events) {
            log::warn!("Java mods: the server tick failed: {error}");
            return;
        }
        self.world = tick.world;
        self.online = online;
        for action in events::take_actions() {
            match action {
                events::Action::Broadcast { text } => {
                    out.line(JavaLine::Broadcast(plain(&text)));
                }
                events::Action::Tell { uuid, text } => {
                    out.line(JavaLine::Tell {
                        uuid,
                        text: plain(&text),
                    });
                }
                events::Action::Overlay { uuid, text } => {
                    out.line(JavaLine::Overlay {
                        uuid,
                        text: plain(&text),
                    });
                }
                other => println!("[java] the game has no route for: {other:?}"),
            }
        }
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
    horizon_client::java_server_tick::install(&|| Box::new(ServerProtocol::default()))
}
