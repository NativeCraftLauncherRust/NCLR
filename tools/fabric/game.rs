//! Opt-in real Game + local Fabric server. The fixture drives only the server
//! console. All inventory actions go through the client's multiplayer methods.
use super::*;
use horizon_assets::item_model::DisplayContext;
use horizon_client::fabric_items::{ITEM, convert};
use horizon_client::menu::Input;
use horizon_protocol::packets::play::{self, Clientbound as C};
use std::{
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};

fn mark(stage: &str) {
    println!("\nFABRIC {stage}");
    std::io::stdout().flush().unwrap();
}

fn wait(game: &mut Game<'_>, label: &str, check: impl Fn(&Game<'_>) -> bool) {
    let start = Instant::now();
    loop {
        game.poll_before_client_tick().unwrap();
        assert!(game.remote.is_some(), "disconnected waiting for {label}");
        game.tick_client_load();
        if check(game) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(25),
            "timeout: {label}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn slot(g: &Game<'_>, item: &str, count: u32) -> Option<usize> {
    g.inventory.iter().position(|s| {
        s.as_ref()
            .is_some_and(|s| &*s.item == item && s.count as u32 == count)
    })
}

fn join(g: &mut Game<'_>, address: &str) {
    g.connect_remote_session(address, "horizonprobe", None, None, false, false, None)
        .unwrap();
    wait(g, "playable terrain", |g| {
        let Some(p) = g.player.as_ref() else {
            return false;
        };
        let (x, z) = (
            p.position.x.floor() as i32 >> 4,
            p.position.z.floor() as i32 >> 4,
        );
        g.remote
            .as_ref()
            .is_some_and(|r| r.logged_in && r.loaded_sent)
            && !g.remote_screen_up()
            && g.streaming.is_lit(x, z)
            && g.world.chunks.contains_key(&(x, z))
    });
    assert_eq!(g.remote.as_ref().unwrap().session.wire_protocol(), 777);
    // Complete the normal first input tick. SetHeldSlot can restore a
    // nonzero slot after login while the outgoing slot cache starts at 0.
    g.remote_handle_input();
}

#[test]
#[ignore = "requires private 26.3 assets and a local server, see tools/fabric"]
fn fabric_nugget_round_trip() {
    horizon_mod_package::mod_list::set_java_native_server(true);
    let root = PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
    let jar = std::fs::read(std::env::var_os("NCLR_NUGGET_JAR").unwrap()).unwrap();
    let home = tempfile::tempdir().unwrap();
    let dir = horizon_mod_package::mod_list::JavaProfile::V26_3.directory(home.path());
    std::fs::create_dir_all(&dir).unwrap();
    let (_, bytes) = convert(&jar).unwrap();
    let pkg = dir.join("netherite-nuggets-1.7.0.hmod");
    std::fs::write(&pkg, &bytes).unwrap();
    let manifest = horizon_mod_package::Package::read(&pkg).unwrap().manifest;
    assert!(manifest.wasm.is_none() && manifest.native.is_none());
    assert_eq!(manifest.id, "netherite_nugget");
    mod_platform::testing::with_mods(Default::default(), || {
        let mut mods = crate::game::mods::ModsState::default();
        mods.select(home.path(), &[manifest.id].into());
        let overlay =
            crate::game::mods::content_overlay(&root, &mods, &home.path().join("jars")).unwrap();
        let path = "assets/netherite_nugget/textures/item/netherite_nugget.png";
        let png = overlay.root.source().read(path).unwrap();
        let mut original = zip::ZipArchive::new(std::io::Cursor::new(jar)).unwrap();
        let mut expected = Vec::new();
        std::io::copy(&mut original.by_name(path).unwrap(), &mut expected).unwrap();
        assert_eq!(png, expected);
        let ids = horizon_protocol::registry::Builtin::load(
            &overlay.root.prepared().join("registries.json"),
        )
        .unwrap();
        assert_eq!(ids.get("minecraft:item").unwrap().id(ITEM), Some(1658));
        mark("IMPORTED");
        crate::game::native_entity_refs::tests::with_resource_root(
            overlay.root,
            crate::game::execution_role::ExecutionRole::Client,
            |g| {
                let _phase =
                    mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
                for display in [
                    DisplayContext::Gui,
                    DisplayContext::Ground,
                    DisplayContext::FirstPersonRightHand,
                ] {
                    let baked = g
                        .pack
                        .item_renderer
                        .resolve_static(ITEM, display)
                        .expect("nugget model");
                    let layer = &baked.state.layers[0];
                    assert!(
                        layer.particle.contains("netherite_nugget"),
                        "{}",
                        layer.particle
                    );
                    assert!(!layer.extents.is_empty());
                }
                mark("MODELS");
                if std::env::var_os("NCLR_TEST_PORT").is_none() {
                    return;
                }
                let port = std::env::var("NCLR_TEST_PORT")
                    .unwrap()
                    .parse::<u16>()
                    .unwrap();
                let address = format!("127.0.0.1:{port}");
                g.settings.render_distance = 4;
                g.focused = true;
                join(g, &address);
                mark("JOINED");
                wait(g, "give", |g| slot(g, ITEM, 2).is_some());
                let index = slot(g, ITEM, 2).unwrap();
                assert!(index < 9);
                assert!(g.remote_quick_move_unpredicted(index));
                wait(g, "inventory move", |g| {
                    slot(g, ITEM, 2).is_some_and(|i| i >= 9)
                });
                let index = slot(g, ITEM, 2).unwrap();
                assert!(g.remote_quick_move_unpredicted(index));
                wait(g, "hotbar", |g| slot(g, ITEM, 2).is_some_and(|i| i < 9));
                g.selected = slot(g, ITEM, 2).unwrap();
                g.remote_drop(false);
                wait(g, "dropped entity", |g| {
                    g.dropped
                        .iter()
                        .any(|d| &*d.stack.item == ITEM && d.stack.count == 1)
                });
                mark("DROPPED");
                wait(g, "pickup", |g| {
                    slot(g, ITEM, 2).is_some() && !g.dropped.iter().any(|d| &*d.stack.item == ITEM)
                });
                mark("PICKED_UP");
                let ingot = "minecraft:netherite_ingot";
                wait(g, "ingot", |g| slot(g, ingot, 1).is_some());
                let i = slot(g, ingot, 1).unwrap();
                assert!(g.remote_menu_ops(&[
                    (Some(i), 0, Input::Pickup),
                    (Some(100), 0, Input::Pickup)
                ]));
                wait(g, "server crafting result", |g| {
                    g.remote
                        .as_ref()
                        .unwrap()
                        .craft_result
                        .as_ref()
                        .is_some_and(|s| &*s.item == ITEM && s.count == 9)
                });
                assert!(g.remote_quick_move_unpredicted(200));
                let eleven = |g: &Game<'_>| {
                    g.inventory
                        .iter()
                        .flatten()
                        .filter(|s| &*s.item == ITEM)
                        .map(|s| s.count as u32)
                        .sum::<u32>()
                        == 11
                };
                wait(g, "crafted 9", eleven);
                mark("CRAFTED");
                // Wait for the console's independent zero-count clear query.
                // Otherwise the disconnect can be processed before the query.
                wait(g, "server counted 11", |g| {
                    slot(g, "minecraft:stick", 1).is_some()
                });
                g.leave_server(None).unwrap();
                std::thread::sleep(Duration::from_secs(1));
                join(g, &address);
                wait(g, "persistent 11", eleven);
                mark("REJOINED");
                g.leave_server(None).unwrap();
            },
        );
    });
}

#[test]
#[ignore = "requires private 26.3 assets and a local sample JAR, see tools/fabric"]
fn fabric_singleplayer_round_trip() {
    horizon_mod_package::mod_list::set_java_native_server(true);
    let root = PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
    let jar = std::fs::read(std::env::var_os("NCLR_NUGGET_JAR").unwrap()).unwrap();
    let home = tempfile::tempdir().unwrap();
    let dir = horizon_mod_package::mod_list::JavaProfile::V26_3.directory(home.path());
    std::fs::create_dir_all(&dir).unwrap();
    let (id, bytes) = convert(&jar).unwrap();
    assert_eq!(id, "netherite_nugget");
    std::fs::write(dir.join("netherite-nuggets-1.7.0.hmod"), bytes).unwrap();
    mod_platform::testing::with_mods(Default::default(), || {
        let mut mods = crate::game::mods::ModsState::default();
        mods.select(home.path(), &[id].into());
        let resources = crate::game::mods::content_root(&root, &mods).unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(scratch.path()).unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::game::native_entity_refs::tests::with_resource_root(
                resources,
                crate::game::execution_role::ExecutionRole::Client,
                |g| {
                    let _phase =
                        mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
                    g.mods = mods;
                    g.options.player_name = Some("SingleTester".into());
                    g.settings.render_distance = 2;
                    g.settings.simulation_distance = 2;
                    let options = horizon_client::title::WorldOptions {
                        world_type: horizon_client::save::WorldPreset::Flat,
                        commands: Some(true),
                        ..Default::default()
                    };
                    g.open_integrated(
                        "fabric_single",
                        Some("Fabric Single"),
                        Some(42),
                        true,
                        Some(&options),
                    )
                    .unwrap();
                    let ready = |g: &Game<'_>| {
                        g.remote
                            .as_ref()
                            .is_some_and(|r| r.logged_in && r.joined)
                    };
                    let deadline = Instant::now() + Duration::from_secs(60);
                    while !ready(g) {
                        g.poll_remote().unwrap();
                        assert!(Instant::now() < deadline, "integrated world did not open");
                        std::thread::yield_now();
                    }
                    assert!(g.integrated.is_some());
                    assert!(g.items().get(ITEM).is_some(), "client item registry");
                    let server_has = g
                        .integrated
                        .as_ref()
                        .unwrap()
                        .call(|server| server.items().get(ITEM).is_some())
                        .unwrap();
                    assert!(server_has, "integrated server item registry");
                    g.enter_creative_screen();
                    let search = g.creative_screen.search_tab().expect("search tab");
                    g.creative_screen.select(search);
                    g.creative_screen.search.set_value(ITEM);
                    g.creative_screen.forget_items();
                    let window = g.creative_screen.display_window(&g.pack.names);
                    let cell = (0..45)
                        .find(|&i| {
                            window
                                .stack(horizon_client::creative::Creative::DISPLAY + i)
                                .is_some_and(|s| &*s.item == ITEM)
                        })
                        .expect("nugget search result");
                    assert!(g.click_open_inventory(
                        Some(horizon_client::creative::Creative::DISPLAY + cell),
                        0,
                        Input::Swap,
                    ));
                    let taken = |g: &Game<'_>| {
                        g.inventory
                            .iter()
                            .flatten()
                            .any(|s| &*s.item == ITEM && s.count > 0)
                    };
                    assert!(taken(g));
                    let server_has_inventory = |g: &Game<'_>| {
                        g.integrated
                            .as_ref()
                            .and_then(|server| {
                                server.call(|server| {
                                    server.lan.as_ref().is_some_and(|host| {
                                        host.hub.online_players().any(|player| {
                                            player.inventory.iter().flatten().any(|s| {
                                                &*s.item == ITEM && s.count > 0
                                            })
                                        })
                                    })
                                })
                            })
                            .unwrap_or(false)
                    };
                    let deadline = Instant::now() + Duration::from_secs(60);
                    while !server_has_inventory(g) {
                        g.poll_remote().unwrap();
                        assert!(
                            Instant::now() < deadline,
                            "integrated server did not confirm the creative item"
                        );
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    mark("TAKEN");
                    g.close_world().unwrap();
                    while g.pending_save.is_some() || g.integrated.is_some() || g.remote.is_some() {
                        g.poll_closing_save().unwrap();
                        assert!(Instant::now() < deadline, "world did not close");
                        std::thread::yield_now();
                    }
                    mark("SAVED");
                    g.open_integrated("fabric_single", None, None, false, None)
                        .unwrap();
                    let deadline = Instant::now() + Duration::from_secs(60);
                    while !ready(g) {
                        g.poll_remote().unwrap();
                        assert!(Instant::now() < deadline, "integrated world did not reopen");
                        std::thread::yield_now();
                    }
                    let reopened_deadline = Instant::now() + Duration::from_secs(30);
                    while !taken(g) || !server_has_inventory(g) {
                        g.poll_remote().unwrap();
                        g.tick_client_load();
                        assert!(
                            Instant::now() < reopened_deadline,
                            "item persisted after reopen: client={:?}",
                            g.inventory
                                .iter()
                                .flatten()
                                .map(|s| (&*s.item, s.count))
                                .collect::<Vec<_>>()
                        );
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    mark("REOPENED");
                    g.close_world().unwrap();
                    while g.pending_save.is_some() || g.integrated.is_some() || g.remote.is_some() {
                        g.poll_closing_save().unwrap();
                        assert!(Instant::now() < deadline, "world did not close");
                        std::thread::yield_now();
                    }
                },
            );
        }));
        std::env::set_current_dir(previous).unwrap();
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
    });
}

#[test]
#[ignore = "requires private 26.3 assets and a local sample JAR, see tools/fabric"]
fn fabric_singleplayer_passive_round_trip() {
    horizon_mod_package::mod_list::set_java_native_server(true);
    let root = PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
    let sample = std::fs::read(std::env::var_os("NCLR_NUGGET_JAR").unwrap()).unwrap();
    let mut sample = zip::ZipArchive::new(std::io::Cursor::new(&sample)).unwrap();
    let mut png = Vec::new();
    std::io::copy(
        &mut sample
            .by_name("assets/netherite_nugget/textures/item/netherite_nugget.png")
            .unwrap(),
        &mut png,
    )
    .unwrap();
    let mut jar = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in [
        (
            "fabric.mod.json",
            br#"{"id":"demo","name":"Demo","version":"1.0","environment":"*"}"#.as_slice(),
        ),
        (
            "assets/demo/items/ruby.json",
            br#"{"model":{"type":"minecraft:model","model":"demo:item/ruby"}}"#.as_slice(),
        ),
        (
            "assets/demo/models/item/ruby.json",
            br#"{"parent":"minecraft:item/generated","textures":{"layer0":"demo:item/ruby"}}"#
                .as_slice(),
        ),
        (
            "assets/demo/blockstates/ruby_block.json",
            br#"{"variants":{"":{"model":"demo:block/ruby_block"}}}"#.as_slice(),
        ),
        (
            "assets/demo/models/block/ruby_block.json",
            br#"{"parent":"minecraft:block/cube_all","textures":{"all":"demo:block/ruby"}}"#
                .as_slice(),
        ),
        (
            "assets/demo/items/ruby_block.json",
            br#"{"model":{"type":"minecraft:model","model":"demo:block/ruby_block"}}"#
                .as_slice(),
        ),
        ("assets/demo/textures/item/ruby.png", png.as_slice()),
        ("assets/demo/textures/block/ruby.png", png.as_slice()),
    ] {
        jar.start_file(name, options).unwrap();
        jar.write_all(data).unwrap();
    }
    let jar = jar.finish().unwrap().into_inner();
    let (id, bytes) = convert(&jar).unwrap();
    assert_eq!(id, "demo");
    let home = tempfile::tempdir().unwrap();
    let dir = horizon_mod_package::mod_list::JavaProfile::V26_3.directory(home.path());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("demo-1.0.hmod"), bytes).unwrap();
    mod_platform::testing::with_mods(Default::default(), || {
        let mut mods = crate::game::mods::ModsState::default();
        mods.select(home.path(), &[id].into());
        let resources = crate::game::mods::content_root(&root, &mods).unwrap();
        let local = horizon_protocol::registry::Builtin::load(
            &resources.prepared().join("registries.json"),
        )
        .unwrap();
        assert!(local.get("minecraft:item").unwrap().id("demo:ruby").is_none());
        assert!(local.get("minecraft:item").unwrap().id("demo:ruby_block").is_none());
        assert!(local.get("minecraft:block").unwrap().id("demo:ruby_block").is_none());
        let scratch = tempfile::tempdir().unwrap();
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(scratch.path()).unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::game::native_entity_refs::tests::with_resource_root(
                resources,
                crate::game::execution_role::ExecutionRole::Client,
                |g| {
                    let _phase =
                        mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
                    g.mods = mods;
                    g.options.player_name = Some("SingleTester".into());
                    g.settings.render_distance = 2;
                    g.settings.simulation_distance = 2;
                    let options = horizon_client::title::WorldOptions {
                        world_type: horizon_client::save::WorldPreset::Flat,
                        commands: Some(true),
                        ..Default::default()
                    };
                    g.open_integrated(
                        "fabric_passive",
                        Some("Fabric Passive"),
                        Some(42),
                        true,
                        Some(&options),
                    )
                    .unwrap();
                    let ready = |g: &Game<'_>| {
                        g.remote
                            .as_ref()
                            .is_some_and(|r| r.logged_in && r.joined)
                    };
                    let deadline = Instant::now() + Duration::from_secs(60);
                    while !ready(g) {
                        g.poll_remote().unwrap();
                        assert!(Instant::now() < deadline, "integrated world did not open");
                        std::thread::yield_now();
                    }
                    let item = "demo:ruby";
                    let block = "demo:ruby_block";
                    assert!(g.items().get(item).is_some(), "client item registry");
                    assert!(g.items().get(block).is_some(), "client block item registry");
                    let server_has = g
                        .integrated
                        .as_ref()
                        .unwrap()
                        .call(move |server| {
                            server.items().get(item).is_some()
                                && server.items().get(block).is_some()
                        })
                        .unwrap();
                    assert!(server_has, "integrated server item registry");
                    let state = g
                        .pack
                        .assets
                        .registry
                        .default_state(block)
                        .expect("client passive block state");
                    assert_eq!(
                        g.pack.assets.registry.state(state).map(|s| s.name.as_str()),
                        Some(block)
                    );
                    let server_state = g
                        .integrated
                        .as_ref()
                        .unwrap()
                        .call(move |server| {
                            let state = server
                                .pack
                                .assets
                                .registry
                                .default_state(block)
                                .expect("server passive block state");
                            assert_eq!(
                                server.pack.assets.registry.state(state).map(|s| s.name.as_str()),
                                Some(block)
                            );
                            server.world.set(8, 64, 8, state).unwrap();
                            state
                        })
                        .unwrap();
                    assert_eq!(state, server_state);
                    let block_at = move |g: &Game<'_>| {
                        let id = g.world.block(8, 64, 8);
                        g.pack
                            .assets
                            .registry
                            .state(id)
                            .is_some_and(|s| s.name == block)
                    };
                    let deadline = Instant::now() + Duration::from_secs(30);
                    while !block_at(g) {
                        g.poll_remote().unwrap();
                        assert!(Instant::now() < deadline, "passive block reached the client");
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let stack = Some(ItemStack::new(item, 1));
                    let wire = g.to_network(&stack);
                    assert_eq!(&*g.to_stack(&wire).unwrap().item, item);
                    g.enter_creative_screen();
                    let search = g.creative_screen.search_tab().expect("search tab");
                    g.creative_screen.select(search);
                    g.creative_screen.search.set_value(item);
                    g.creative_screen.forget_items();
                    let window = g.creative_screen.display_window(&g.pack.names);
                    let cell = (0..45)
                        .find(|&i| {
                            window
                                .stack(horizon_client::creative::Creative::DISPLAY + i)
                                .is_some_and(|s| &*s.item == item)
                        })
                        .expect("passive item search result");
                    assert!(g.click_open_inventory(
                        Some(horizon_client::creative::Creative::DISPLAY + cell),
                        0,
                        Input::Swap,
                    ));
                    let taken = |g: &Game<'_>| {
                        g.inventory
                            .iter()
                            .flatten()
                            .any(|s| &*s.item == item && s.count > 0)
                    };
                    assert!(taken(g));
                    let server_has_inventory = move |g: &Game<'_>| {
                        g.integrated
                            .as_ref()
                            .and_then(|server| {
                                server.call(move |server| {
                                    server.lan.as_ref().is_some_and(|host| {
                                        host.hub.online_players().any(|player| {
                                            player.inventory.iter().flatten().any(|s| {
                                                &*s.item == item && s.count > 0
                                            })
                                        })
                                    })
                                })
                            })
                            .unwrap_or(false)
                    };
                    let deadline = Instant::now() + Duration::from_secs(60);
                    while !server_has_inventory(g) {
                        g.poll_remote().unwrap();
                        assert!(
                            Instant::now() < deadline,
                            "integrated server did not confirm the passive item"
                        );
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    mark("PASSIVE TAKEN");
                    g.close_world().unwrap();
                    while g.pending_save.is_some() || g.integrated.is_some() || g.remote.is_some() {
                        g.poll_closing_save().unwrap();
                        assert!(Instant::now() < deadline, "world did not close");
                        std::thread::yield_now();
                    }
                    g.open_integrated("fabric_passive", None, None, false, None)
                        .unwrap();
                    let deadline = Instant::now() + Duration::from_secs(60);
                    while !ready(g) {
                        g.poll_remote().unwrap();
                        assert!(Instant::now() < deadline, "integrated world did not reopen");
                        std::thread::yield_now();
                    }
                    let reopened_deadline = Instant::now() + Duration::from_secs(30);
                    while !taken(g) || !server_has_inventory(g) || !block_at(g) {
                        g.poll_remote().unwrap();
                        g.tick_client_load();
                        assert!(
                            Instant::now() < reopened_deadline,
                            "passive item persisted after reopen"
                        );
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    mark("PASSIVE REOPENED");
                    g.close_world().unwrap();
                    while g.pending_save.is_some() || g.integrated.is_some() || g.remote.is_some() {
                        g.poll_closing_save().unwrap();
                        assert!(Instant::now() < deadline, "world did not close");
                        std::thread::yield_now();
                    }
                },
            );
        }));
        std::env::set_current_dir(previous).unwrap();
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
    });
}

#[test]
#[ignore = "requires local Duck Mod 5.0.1 and 26.3 assets, see tools/fabric"]
fn fabric_duck_round_trip() {
    horizon_mod_package::mod_list::set_java_native_server(true);
    use horizon_client::fabric_items::{
        DUCK, DUCK_BABY, DUCK_COLD, DUCK_ITEMS, DUCK_MODEL, DUCK_TEXTURE,
    };
    use horizon_client::mobs::render;
    let root = PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
    let jar = std::fs::read(std::env::var_os("NCLR_DUCK_JAR").unwrap()).unwrap();
    let home = tempfile::tempdir().unwrap();
    let dir = horizon_mod_package::mod_list::JavaProfile::V26_3.directory(home.path());
    std::fs::create_dir_all(&dir).unwrap();
    let (id, bytes) = convert(&jar).unwrap();
    assert_eq!(id, "duckmod");
    let pkg = dir.join("duckmod-5.0.1.hmod");
    std::fs::write(&pkg, bytes).unwrap();
    let manifest = horizon_mod_package::Package::read(&pkg).unwrap().manifest;
    assert!(manifest.wasm.is_none() && manifest.native.is_none());
    assert_eq!(manifest.id, id);
    mod_platform::testing::with_mods(Default::default(), || {
        let mut mods = crate::game::mods::ModsState::default();
        mods.select(home.path(), &[id].into());
        let overlay =
            crate::game::mods::content_overlay(&root, &mods, &home.path().join("jars")).unwrap();
        crate::game::mods::register_entity_types(&overlay.mods);
        // Same order and x offsets as the loopback server's summon commands.
        let expected = [
            (DUCK_MODEL, DUCK_TEXTURE, 192),
            (DUCK_BABY, "duckmod:entity/duck/duck_temperate_baby", 192),
            (DUCK_MODEL, "duckmod:entity/duck/duck_warm", 192),
            (DUCK_BABY, "duckmod:entity/duck/duck_warm_baby", 192),
            (DUCK_COLD, "duckmod:entity/duck/duck_cold", 240),
            (DUCK_BABY, "duckmod:entity/duck/duck_cold_baby", 192),
        ];
        let mut original = zip::ZipArchive::new(std::io::Cursor::new(jar)).unwrap();
        for (_, texture, _) in expected {
            let path = format!(
                "assets/duckmod/textures/{}.png",
                texture.strip_prefix("duckmod:").unwrap()
            );
            let mut png = Vec::new();
            std::io::copy(&mut original.by_name(&path).unwrap(), &mut png).unwrap();
            assert_eq!(overlay.root.source().read(&path).unwrap(), png);
        }
        let types: serde_json::Value = serde_json::from_slice(
            &std::fs::read(overlay.root.prepared().join("entity-types.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(types[DUCK]["model"], DUCK_MODEL);
        let model_rows: serde_json::Value = serde_json::from_slice(
            &overlay
                .root
                .source()
                .read("data/duckmod/horizon_entity_model/duck.json")
                .expect("static duck model rows"),
        )
        .unwrap();
        assert!(model_rows.get(DUCK_MODEL).is_some());
        assert!(model_rows.get(DUCK_BABY).is_some());
        assert!(model_rows.get(DUCK_COLD).is_some());
        let ids = horizon_protocol::registry::Builtin::load(
            &overlay.root.prepared().join("registries.json"),
        )
        .unwrap();
        for (i, (name, _)) in DUCK_ITEMS.iter().enumerate() {
            assert_eq!(
                ids.get("minecraft:item")
                    .unwrap()
                    .id(&format!("duckmod:{name}")),
                Some(1658 + i as i32)
            );
        }
        let types = ids.get("minecraft:entity_type").unwrap();
        assert_eq!(types.id(DUCK), Some(161));
        assert_eq!(types.id("duckmod:white_egg"), Some(162));
        mark("IMPORTED");
        crate::game::native_entity_refs::tests::with_resource_root(
            overlay.root,
            crate::game::execution_role::ExecutionRole::Client,
            |g| {
                let _phase =
                    mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
                for (name, _) in DUCK_ITEMS {
                    let item = format!("duckmod:{name}");
                    let model = g
                        .pack
                        .item_renderer
                        .resolve_static(&item, DisplayContext::Gui)
                        .unwrap();
                    let layer = &model.state.layers[0];
                    assert!(
                        layer.particle.contains(name) && !layer.extents.is_empty(),
                        "{item}: {}",
                        layer.particle
                    );
                }
                let kind = g.res.mob_types().get(DUCK).expect("duck type");
                assert!((kind.width - 0.4).abs() < 1e-5 && (kind.height - 0.7).abs() < 1e-5);
                assert_eq!(kind.texture, DUCK_TEXTURE);
                assert!(horizon_client::mobs::is_content_model(DUCK));
                assert!(kind.layer(DUCK_BABY).is_some() && kind.layer(DUCK_COLD).is_some());
                let model_parts: Vec<&str> = kind
                    .model
                    .children
                    .iter()
                    .map(|part| part.name.as_str())
                    .collect();
                assert_eq!(model_parts.len(), 6, "custom Duck model was not loaded");
                for name in [
                    "body",
                    "head",
                    "left_leg",
                    "right_leg",
                    "left_wing",
                    "right_wing",
                ] {
                    assert!(
                        model_parts.contains(&name),
                        "missing Duck model part {name}"
                    );
                }
                for (_, texture, _) in expected {
                    assert!(
                        g.gui.atlas.sprites.contains_key(texture),
                        "missing sprite: {texture}"
                    );
                }
                mark("MODELS");
                let Ok(port) = std::env::var("NCLR_TEST_PORT") else {
                    return;
                };
                let address = format!("127.0.0.1:{}", port.parse::<u16>().unwrap());
                g.settings.render_distance = 4;
                g.focused = true;
                join(g, &address);
                mark("JOINED");
                wait(g, "six items and all six ducks", |g| {
                    g.mobs
                        .iter()
                        .filter(|m| m.kind.id == DUCK && m.health == 4.)
                        .count()
                        >= 6
                        && DUCK_ITEMS
                            .iter()
                            .all(|(path, _)| slot(g, &format!("duckmod:{path}"), 1).is_some())
                });
                let p = g.player.as_ref().unwrap().position;
                let mut ducks = Vec::new();
                for (offset, (key, texture, count)) in expected.into_iter().enumerate() {
                    let m = g
                        .mobs
                        .iter()
                        .find(|m| {
                            m.kind.id == DUCK
                                && (m.position.z - p.z - 2.).abs() < 0.1
                                && (m.position.x - p.x - offset as f64).abs() < 0.1
                        })
                        .expect("duck at requested offset");
                    let (model, sprite) = render::body(m);
                    let mut vertices = Vec::new();
                    let lookup = |name: &str| {
                        g.gui
                            .atlas
                            .sprites
                            .get(name)
                            .map(|r| [r.u0, r.v0, r.u1, r.v1])
                    };
                    render::render(
                        m,
                        1.,
                        glam::DVec3::new(p.x, p.y, p.z),
                        &lookup,
                        240 | 240 << 8,
                        g.res.mob_data(),
                        &mut vertices,
                    );
                    println!(
                        "duck id={} baby={} variant={} model={model} vertices={} texture={sprite}",
                        m.id,
                        m.is_baby(),
                        m.extra.variant,
                        vertices.len()
                    );
                    assert_eq!(m.is_baby(), offset % 2 == 1);
                    assert_eq!(model, key);
                    assert_eq!(sprite, texture);
                    assert_eq!(vertices.len(), count);
                    ducks.push(m.id);
                }
                let id = ducks[0];
                g.selected = 8;
                assert!(g.inventory[g.selected].is_none());
                g.yaw = 0.;
                g.pitch = 32.;
                g.tick_hit.set(None);
                assert_eq!(
                    g.crosshair_entity(true).expect("duck under crosshair").id,
                    id as i32
                );
                g.remote_handle_input();
                g.clicks.miss_time = 0;
                g.hand_strength.ticker = 20;
                g.apply_touch_attack(false, true);
                g.remote_handle_input();
                wait(g, "server health update", |g| {
                    g.mobs
                        .iter()
                        .any(|m| m.id == id && m.health > 0. && m.health < 4.)
                });
                // The server applies its own attack cooldown. Compare its
                // actual floating-point result instead of predicting damage.
                let health = g.mobs.iter().find(|m| m.id == id).unwrap().health;
                mark(&format!("HIT {health}"));
                wait(g, "console verified health", |g| {
                    slot(g, "minecraft:stick", 1).is_some()
                });
                g.leave_server(None).unwrap();
                std::thread::sleep(Duration::from_secs(1));
                join(g, &address);
                wait(g, "wounded duck after reconnect", |g| {
                    g.mobs
                        .iter()
                        .any(|m| m.kind.id == DUCK && m.health == health)
                        && slot(g, "duckmod:raw_duck", 1).is_some()
                });
                mark("REJOINED");
                let previous: Vec<_> = g
                    .mobs
                    .iter()
                    .filter(|m| m.kind.id == DUCK)
                    .map(|m| m.id)
                    .collect();
                assert_eq!(g.selected, 8, "server restored empty hand");
                let egg = "duckmod:duck_spawn_egg";
                g.selected = slot(g, egg, 1).unwrap();
                assert!(g.selected < 9);
                g.yaw = 180.;
                g.pitch = 39.;
                g.tick_hit.set(None);
                g.use_delay = 0;
                g.click_mapping("key.use").unwrap();
                g.remote_handle_input();
                assert!(g.use_delay > 0, "use press reached the game");
                wait(g, "spawn egg consumed and new duck added", |g| {
                    !g.inventory.iter().flatten().any(|s| &*s.item == egg)
                        && g.mobs
                            .iter()
                            .any(|m| m.kind.id == DUCK && !previous.contains(&m.id))
                });
                mark("SPAWNED");
                wait(g, "server confirms the new duck", |g| {
                    slot(g, "minecraft:apple", 1).is_some()
                });
                g.leave_server(None).unwrap();
            },
        );
    });
}

#[test]
#[ignore = "requires both local sample JARs and an isolated process"]
fn fabric_profile_isolation() {
    use horizon_mod_package::{find, mod_list, selection};
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join(mod_list::DIR);
    let java = mod_list::JavaProfile::V26_3.directory(home.path());
    std::fs::create_dir_all(&java).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let mut enabled = std::collections::BTreeSet::new();
    for (env, file) in [
        ("NCLR_DUCK_JAR", "renamed.hmod"),
        ("NCLR_NUGGET_JAR", "nuggets.hmod"),
    ] {
        let bytes = std::fs::read(std::env::var_os(env).unwrap()).unwrap();
        let (id, package) = convert(&bytes).unwrap();
        std::fs::write(java.join(file), package).unwrap();
        enabled.insert(id);
    }
    // A normal package with the converter's usual filename remains available.
    let plain = dir.join("duckmod-5.0.1.hmod");
    std::fs::create_dir(&plain).unwrap();
    std::fs::write(
        plain.join("horizon-mod.toml"),
        "id='normal'\nname='Normal'\nversion='1.0'\napi='0.2'\ncapabilities=['registries']\n",
    )
    .unwrap();
    enabled.insert("normal".to_string());
    assert!(!mod_list::java_native_server());
    for server in [false, true, false] {
        mod_list::set_java_native_server(server);
        let paths = find(&dir);
        assert_eq!(paths.len(), if server { 3 } else { 1 });
        assert!(paths.contains(&plain));
        let snapshot = selection::StartupPackages::read(&paths);
        let ids: std::collections::BTreeSet<_> =
            selection::content_packages_with_snapshot(home.path(), &enabled, &[], Some(&snapshot))
                .map(|p| p.package.manifest.id.clone())
                .collect();
        assert_eq!(
            ids,
            if server {
                enabled.clone()
            } else {
                ["normal".to_owned()].into()
            }
        );
    }
}

#[test]
#[ignore = "requires local More Tools 1.10.1 + Fabric 26.3, see tools/fabric"]
fn fabric_moretools_round_trip() {
    use horizon_client::item_render::stack_view;
    horizon_mod_package::mod_list::set_java_native_server(true);
    let root = PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
    let jar = std::fs::read(std::env::var_os("NCLR_MORETOOLS_JAR").unwrap()).unwrap();
    let home = tempfile::tempdir().unwrap();
    let dir = horizon_mod_package::mod_list::JavaProfile::V26_3.directory(home.path());
    std::fs::create_dir_all(&dir).unwrap();
    let (id, bytes) = convert(&jar).unwrap();
    assert_eq!(id, "moretools");
    std::fs::write(dir.join("moretools.hmod"), bytes).unwrap();
    let address = format!("127.0.0.1:{}", std::env::var("NCLR_TEST_PORT").unwrap());
    let model = |s: &ItemStack| {
        stack_view(s)
            .patch
            .get("minecraft:item_model")
            .and_then(|v| v.as_ref()?.as_str())
            .map(str::to_owned)
    };
    let hammer = "moretools:diamond_hammer";
    mod_platform::testing::with_mods(Default::default(), || {
        let mut mods = crate::game::mods::ModsState::default();
        mods.select(home.path(), &[id].into());
        let overlay =
            crate::game::mods::content_overlay(&root, &mods, &home.path().join("jars")).unwrap();
        assert!(
            overlay
                .root
                .source()
                .read("assets/moretools/items/diamond_hammer.json")
                .is_ok()
        );
        let ids = horizon_protocol::registry::Builtin::load(
            &overlay.root.prepared().join("registries.json"),
        )
        .unwrap();
        assert_eq!(ids.get("minecraft:item").unwrap().id(hammer), None);
        let tags: serde_json::Value = serde_json::from_slice(
            &std::fs::read(overlay.root.prepared().join("block-tags.json")).unwrap(),
        )
        .unwrap();
        assert!(tags.get("moretools:vein_hammer_applicable").is_none());
        mark("IMPORTED");
        crate::game::native_entity_refs::tests::with_resource_root(
            overlay.root,
            crate::game::execution_role::ExecutionRole::Client,
            |g| {
                let _phase =
                    mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
                g.settings.render_distance = 4;
                g.focused = true;
                let has_tab =
                    |g: &Game<'_>| g.creative_screen.polymer.icon("moretools:items").is_some();
                assert!(!has_tab(g));
                join(g, &address);
                assert!(g.remote.as_ref().unwrap().registries.polymer_tabs);
                mark("JOINED");
                wait(g, "Polymer creative tab", has_tab);
                assert!(g.creative);
                g.enter_creative_screen();
                let tab = g
                    .creative_screen
                    .tabs
                    .iter()
                    .find(|t| t.id == "moretools:items")
                    .unwrap();
                assert_eq!(g.creative_tab_title(tab), "More Tools");
                assert_eq!(tab.items.len(), 35);
                let page = tab.page;
                assert!(page > 0);
                g.creative_screen.set_page(page);
                assert_eq!(g.creative_screen.tab().id, "moretools:items");
                let icon = g.creative_screen.polymer.icon("moretools:items").unwrap();
                assert_eq!(model(icon).as_deref(), Some(hammer));
                let grid = g.creative_screen.items(&g.pack.names);
                let mut models = std::collections::HashSet::new();
                for stack in grid.iter() {
                    let id = model(stack).expect("Polymer item_model");
                    assert!(models.insert(id.clone()));
                    let path = id.strip_prefix("moretools:").unwrap();
                    assert!(stack.item.starts_with("minecraft:"));
                    assert!(stack.wire_patch().is_some());
                    for display in [DisplayContext::Gui, DisplayContext::FirstPersonRightHand] {
                        let state = g.resolve_item(stack, display, None, 0);
                        let layer = &state.layers[0];
                        assert!(
                            layer.particle.contains(&format!("mt_{path}")),
                            "{id}: {}",
                            layer.particle
                        );
                        assert!(!layer.extents.is_empty());
                    }
                }
                let search: std::collections::HashSet<_> = g
                    .creative_screen
                    .search_items()
                    .iter()
                    .filter_map(model)
                    .filter(|id| id.starts_with("moretools:"))
                    .collect();
                assert_eq!(search, models);
                assert_eq!(
                    g.creative_screen
                        .search_results("moretools:", &g.pack.names)
                        .len(),
                    35
                );
                assert_eq!(
                    g.creative_screen
                        .search_results(hammer, &g.pack.names)
                        .len(),
                    1
                );
                mark("MODELS");
                let index = grid
                    .iter()
                    .position(|s| model(s).as_deref() == Some(hammer))
                    .unwrap();
                assert_eq!(index, 5);
                let display = horizon_client::creative::Creative::DISPLAY + index;
                assert!(g.click_open_inventory(Some(display), 0, Input::Swap));
                let held = |g: &Game<'_>| {
                    g.inventory[0].as_ref().and_then(model).as_deref() == Some(hammer)
                };
                assert!(held(g));
                mark("TAKEN");
                wait(g, "server confirmed More Tools hammer", |g| {
                    slot(g, "minecraft:stick", 1).is_some()
                });
                g.leave_server(None).unwrap();
                assert!(!has_tab(g));
                assert!(
                    !g.creative_screen
                        .tabs
                        .iter()
                        .any(|t| t.id == "moretools:items")
                );
                assert!(
                    !g.creative_screen
                        .search_items()
                        .iter()
                        .any(|s| model(s).as_deref() == Some(hammer))
                );
                std::thread::sleep(Duration::from_secs(1));
                join(g, &address);
                wait(g, "persistent hammer and fresh tab", |g| {
                    held(g) && has_tab(g)
                });
                g.enter_creative_screen();
                assert_eq!(
                    g.creative_screen
                        .tabs
                        .iter()
                        .filter(|t| t.id == "moretools:items")
                        .count(),
                    1
                );
                mark("REJOINED");
                g.leave_server(None).unwrap();
            },
        );
    });
}

fn expected_categories(g: &mut Game<'_>) {
    use horizon_client::creative::Creative;
    let expected = std::env::var("NCLR_TABS").unwrap_or_default();
    if expected.is_empty() {
        return;
    }
    wait(g, "server categories", |g| {
        expected.split(',').all(|id| {
            id.starts_with("nclr:fabric/") || g.creative_screen.polymer.icon(id).is_some()
        })
    });
    g.enter_creative_screen();
    let screen = &mut g.creative_screen;
    assert_eq!(screen.pages(), 2);
    screen.set_page(1);
    for (column, id) in expected.split(',').enumerate() {
        let i = screen.tabs.iter().position(|t| t.id == id).unwrap();
        let tab = &screen.tabs[i];
        assert_eq!((tab.page, tab.top, tab.column), (1, true, column as u32));
        let (x, y) = Creative::tab_position(tab);
        assert_eq!(
            Creative::hovered_tab(&screen.tabs, 1, (0., 0.), (x + 8., y + 8.)),
            Some(i)
        );
        screen.select(i);
        assert_eq!(screen.tab().id, id);
        assert!(!screen.items(&g.pack.names).is_empty());
    }
    println!("TABS page 2/2 {expected}");
}

fn worn_set(g: &Game<'_>, kit: &[&str]) -> bool {
    g.armor.iter().zip(kit).all(|(stack, &id)| {
        stack
            .as_ref()
            .is_some_and(|s| s.item.as_ref() == id && s.count == 1)
    })
}

fn check_armor_models(g: &Game<'_>, kit: &[&str]) {
    assert_eq!(kit.len(), 4);
    let stacks: [Option<ItemStack>; 4] = std::array::from_fn(|i| Some(ItemStack::new(kit[i], 1)));
    let mut expected = Vec::new();
    for (i, (slot, tag)) in [
        ("head", "minecraft:head_armor"),
        ("chest", "minecraft:chest_armor"),
        ("legs", "minecraft:leg_armor"),
        ("feet", "minecraft:foot_armor"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = kit[i];
        assert!(
            g.items().item_tags[tag].contains(id),
            "{id} missing from {tag}"
        );
        let stack = stacks[i].as_ref().unwrap();
        let eq = horizon_client::item_sync::equippable(stack, g.items())
            .unwrap_or_else(|| panic!("no slot for {id}"));
        assert_eq!(eq.slot, slot, "{id}");
        assert!(eq.swappable && g.items().get(id).unwrap().max_stack == 1);
        assert!(
            g.to_network(&stacks[i]).unwrap().wire.0.is_none(),
            "{id} leaked a local patch"
        );
        let asset = eq
            .asset_id
            .unwrap_or_else(|| panic!("no equipment asset for {id}"));
        assert_eq!(id.rsplit_once('_').unwrap().0, asset, "{id}");
        let kind = if i == 2 {
            "humanoid_leggings"
        } else {
            "humanoid"
        };
        let layers = &g.armor_stand_assets.equipment[&asset][kind];
        assert!(!layers.is_empty());
        for (texture, _) in layers {
            let (ns, family) = asset.split_once(':').unwrap();
            assert_eq!(texture, &format!("{ns}:entity/equipment/{kind}/{family}"));
            let uv = g
                .gui
                .atlas
                .sprites
                .get(texture)
                .unwrap_or_else(|| panic!("no atlas entry for {texture}"));
            assert!(uv.u0 < uv.u1 && uv.v0 < uv.v1);
            expected.push([uv.u0, uv.v0, uv.u1, uv.v1]);
        }
    }
    let actual: Vec<_> = g
        .stack_armor_layers(&stacks)
        .iter()
        .map(|layer| layer.1)
        .collect();
    assert_eq!(actual, expected, "worn texture UVs for {kit:?}");
    println!("ARMOR {} 4 slots + {} worn layers", kit[0], actual.len());
}

fn creative_wear(g: &mut Game<'_>, kit: &[&str]) {
    use horizon_client::creative::Creative;
    assert!(g.armor.iter().all(Option::is_none));
    for (i, &id) in kit.iter().enumerate() {
        let (tab, index) = g
            .creative_screen
            .tabs
            .iter()
            .enumerate()
            .find_map(|(tab, t)| {
                t.items
                    .iter()
                    .position(|s| s.item.as_ref() == id)
                    .map(|index| (tab, index))
            })
            .unwrap();
        g.creative_screen.select(tab);
        assert!(index < 45);
        assert!(g.click_open_inventory(
            Some(Creative::DISPLAY + index),
            (4 + i) as i32,
            Input::Swap
        ));
        assert_eq!(slot(g, id, 1), Some(4 + i));
    }
    let inventory = g
        .creative_screen
        .tabs
        .iter()
        .position(|tab| tab.inventory)
        .unwrap();
    g.creative_screen.select(inventory);
    assert!(g.creative_inventory_open());
    for (i, &id) in kit.iter().enumerate() {
        if i % 2 == 0 {
            assert!(g.click_open_inventory(Some(4 + i), 0, Input::Pickup));
            assert!(g.click_open_inventory(Some(561 + i), 0, Input::Pickup));
            assert!(
                g.armor[i + 1].is_none() && g.carried.is_some(),
                "wrong slot accepted {id}"
            );
            assert!(g.click_open_inventory(Some(560 + i), 0, Input::Pickup));
        } else {
            assert!(g.click_open_inventory(Some(4 + i), 0, Input::QuickMove));
        }
        assert!(g.carried.is_none());
        assert_eq!(
            g.armor[i].as_ref().map(|s| s.item.as_ref()),
            Some(id),
            "slot {i}"
        );
    }
    assert!(worn_set(g, kit));
    assert_eq!(g.player_armor_layers().len(), 4);
    mark("WORN");
    wait(g, "server inspected armor slots", |g| {
        slot(g, "minecraft:flint", 1).is_some()
    });
}

fn survival_requip(g: &mut Game<'_>, kit: &[&str]) {
    wait(g, "server restored armor", |g| worn_set(g, kit));
    assert_eq!(g.player_armor_layers().len(), 4);
    mark("RESTORED");
    wait(g, "survival mode", |g| !g.creative);
    g.set_screen(Screen::Inventory);
    for i in 0..4 {
        assert!(g.remote_menu_ops(&[(Some(560 + i), 0, Input::QuickMove)]));
    }
    assert!(g.armor.iter().all(Option::is_none));
    assert!(g.player_armor_layers().is_empty());
    mark("REMOVED");
    wait(g, "server has empty armor slots", |g| {
        slot(g, "minecraft:clay_ball", 1).is_some()
    });
    for (i, &id) in kit.iter().enumerate() {
        let index = slot(g, id, 1).unwrap_or_else(|| panic!("lost {id}"));
        if index != 8 {
            assert!(g.remote_menu_ops(&[(Some(index), 8, Input::Swap)]));
        }
        assert_eq!(slot(g, id, 1), Some(8));
        g.set_screen(Screen::Playing);
        g.selected = 8;
        g.pitch = -82.;
        g.tick_hit.set(None);
        g.use_delay = 0;
        g.click_mapping("key.use").unwrap();
        g.remote_handle_input();
        assert!(g.use_delay > 0);
        wait(g, id, |g| {
            g.armor[i].as_ref().is_some_and(|s| s.item.as_ref() == id) && slot(g, id, 1).is_none()
        });
        g.set_screen(Screen::Inventory);
    }
    assert!(worn_set(g, kit));
    assert_eq!(g.player_armor_layers().len(), 4);
    mark("USED");
    wait(g, "server confirmed hand equip", |g| {
        slot(g, "minecraft:apple", 1).is_some()
    });
}

#[test]
#[ignore = "isolated Fabric 26.3 server, see tools/fabric/loopback.py --block-lookup"]
fn fabric_block_lookup_round_trip() {
    struct Trace;
    impl log::Log for Trace {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &log::Record<'_>) {
            if record.target().contains("fabric")
                || record.level() <= log::Level::Warn
            {
                eprintln!("{} {} {}", record.level(), record.target(), record.args());
            }
        }
        fn flush(&self) {}
    }
    if log::set_logger(&Trace).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    horizon_mod_package::mod_list::set_java_native_server(true);
    let root = PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
    let jar = std::fs::read(std::env::var_os("NCLR_BLOCK_LOOKUP_JAR").unwrap()).unwrap();
    let home = tempfile::tempdir().unwrap();
    let dir = horizon_mod_package::mod_list::JavaProfile::V26_3.directory(home.path());
    std::fs::create_dir_all(&dir).unwrap();
    let (id, bytes) = convert(&jar).unwrap();
    let pkg = dir.join(format!("{id}.hmod"));
    std::fs::write(&pkg, &bytes).unwrap();
    mod_platform::testing::with_mods(Default::default(), || {
        let mut mods = crate::game::mods::ModsState::default();
        let enabled: std::collections::BTreeSet<_> = [id.clone()].into_iter().collect();
        mods.select(home.path(), &enabled);
        let resources = crate::game::mods::content_root(&root, &mods).unwrap();
        mark("IMPORTED");
        crate::game::native_entity_refs::tests::with_resource_root(
            resources,
            crate::game::execution_role::ExecutionRole::Client,
            |g| {
                let _phase =
                    mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
                g.mods = mods;
                g.settings.render_distance = 4;
                g.focused = true;
                let address = format!("127.0.0.1:{}", std::env::var("NCLR_TEST_PORT").unwrap());
                join(g, &address);
                let x = g.player.as_ref().unwrap().position.x.floor() as i32 + 2;
                mark("JOINED");
                wait(g, "BlockApiLookup reply", |g| {
                    g.ui
                        .chat
                        .recent_lines(32)
                        .iter()
                        .any(|line| line.starts_with("BLOCKLOOKUP "))
                });
                let line = g
                    .ui
                    .chat
                    .recent_lines(32)
                    .into_iter()
                    .find(|line| line.starts_with("BLOCKLOOKUP "))
                    .unwrap();
                println!("{line}");
                assert_eq!(
                    line,
                    format!("BLOCKLOOKUP be:{x}:live|block:true:live|self:{x}|fallback:live")
                );
                mark("LOOKED_UP");
                g.leave_server(None).unwrap();
            },
        );
    });
}

#[test]
#[ignore = "isolated Fabric 26.3 server, see tools/fabric/loopback.py --registry"]
fn fabric_dynamic_round_trip() {
    struct Trace;
    impl log::Log for Trace {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &log::Record<'_>) {
            if record.target().contains("fabric")
                || record.target().ends_with("inventory_input")
                || record.level() <= log::Level::Warn
            {
                eprintln!("{} {} {}", record.level(), record.target(), record.args());
            }
        }
        fn flush(&self) {}
    }
    if log::set_logger(&Trace).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    horizon_mod_package::mod_list::set_java_native_server(true);
    let root = PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
    let home = tempfile::tempdir().unwrap();
    let dir = horizon_mod_package::mod_list::JavaProfile::V26_3.directory(home.path());
    std::fs::create_dir_all(&dir).unwrap();
    let mut enabled = std::collections::BTreeSet::new();
    let keep_old = std::env::var("NCLR_OLD_IMPORT").as_deref() == Ok("1");
    let refresh = std::env::var("NCLR_REFRESH_IMPORT").unwrap_or_default();
    let mut replacements = 0;
    for path in std::env::split_paths(&std::env::var_os("NCLR_TEST_JARS").unwrap()) {
        let (id, bytes) = convert(&std::fs::read(path).unwrap()).unwrap();
        let installed = dir.join(format!("{id}.hmod"));
        if keep_old || !refresh.is_empty() {
            // Reconstruct both older generations from the same compressed
            // members. The protocol-only launcher lacked just the classes.
            let passive = keep_old || refresh == "passive";
            let mut source = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
            let mut legacy = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for i in 0..source.len() {
                let file = source.by_index(i).unwrap();
                let path = file.name().unwrap();
                let metadata = path.ends_with("/nclr/fabric_component_codecs.json")
                    || path.ends_with("/nclr/fabric_screens.json")
                    || path.ends_with("/nclr/fabric_mod_protocol.json");
                if !(passive && metadata) && !path.contains("/nclr/fabric_runtime/") {
                    legacy.raw_copy_file(file).unwrap();
                }
            }
            drop(source);
            let legacy = legacy.finish().unwrap().into_inner();
            std::fs::write(&installed, &legacy).unwrap();
            if bytes != legacy {
                let fresh = home.path().join("converted.hmod");
                std::fs::write(&fresh, &bytes).unwrap();
                assert!(
                    horizon_client::fabric_items::is_codec_upgrade(&installed, &fresh),
                    "{id}"
                );
                if !keep_old {
                    let backup = installed.with_extension("hmod.bak");
                    std::fs::rename(&installed, &backup).unwrap();
                    std::fs::rename(&fresh, &installed).unwrap();
                    assert!(std::fs::read(backup).unwrap() == legacy);
                    assert!(std::fs::read(&installed).unwrap() == bytes);
                    replacements += 1;
                    println!("REFRESH {id} from {refresh}, original preserved");
                }
            }
        } else {
            std::fs::write(&installed, bytes).unwrap();
        }
        assert!(enabled.insert(id));
    }
    assert!(
        refresh.is_empty() || replacements > 0,
        "no package was upgraded"
    );
    let address = format!("127.0.0.1:{}", std::env::var("NCLR_TEST_PORT").unwrap());
    let take = std::env::var("NCLR_TAKE").unwrap();
    let give = std::env::var("NCLR_GIVE").unwrap();
    let block = std::env::var("NCLR_BLOCK").unwrap();
    mod_platform::testing::with_mods(Default::default(), || {
        let mut mods = crate::game::mods::ModsState::default();
        mods.select(home.path(), &enabled);
        // content_overlay alone skips the registrations used on a real connection.
        let resources = crate::game::mods::content_root(&root, &mods).unwrap();
        let original = resources.prepared().join("registries.json");
        let report = std::fs::read(&original).unwrap();
        let local = horizon_protocol::registry::Builtin::load(&original).unwrap();
        assert!(local.get("minecraft:item").unwrap().id(&take).is_none());
        mark("IMPORTED");
        crate::game::native_entity_refs::tests::with_resource_root(
            resources,
            crate::game::execution_role::ExecutionRole::Client,
            |g| {
                let _phase =
                    mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
                g.mods = mods;
                g.settings.render_distance = 4;
                g.focused = true;
                join(g, &address);
                if let Ok(file) = std::env::var("NCLR_EXPECT_CONFIG")
                    && !file.is_empty()
                {
                    assert!(
                        g.remote
                            .as_ref()
                            .unwrap()
                            .registries
                            .fabric_configs
                            .iter()
                            .any(|(name, bytes)| name == &file && !bytes.is_empty()),
                        "missing server config {file}"
                    );
                }
                let tables = &g.remote.as_ref().unwrap().registries.fabric_registries;
                let mut added = Vec::new();
                for (key, entries) in tables {
                    let table = g.remote.as_ref().unwrap().builtin.get(key).unwrap();
                    let mut count = 0;
                    for (i, name) in entries.iter().enumerate() {
                        assert_eq!(table.id(name), Some(i as i32));
                        assert_eq!(table.name(i as i32), Some(name.as_str()));
                        if name.starts_with("minecraft:") {
                            continue;
                        }
                        count += 1;
                        if key == "minecraft:item" {
                            assert_eq!(g.item_id(name), i as i32);
                            assert_eq!(&*g.item_name(i as i32), name.as_str());
                            let stack = Some(ItemStack::new(name, 1));
                            let wire = g.to_network(&stack);
                            assert_eq!(wire.as_ref().unwrap().item, i as i32);
                            assert_eq!(&*g.to_stack(&wire).unwrap().item, name.as_str());
                            added.push(name.clone());
                        }
                    }
                    println!("TABLE {key} total={} additional={count}", entries.len());
                }
                assert!(added.contains(&take) && added.contains(&give));
                let p = g.player.as_ref().unwrap().position;
                let (x, y, z) = (
                    p.x.floor() as i32 + 2,
                    p.y.floor() as i32,
                    p.z.floor() as i32,
                );
                let requested = std::env::var("NCLR_STATES").unwrap_or_default();
                let states: Vec<_> = requested
                    .split(';')
                    .filter(|s| !s.is_empty())
                    .enumerate()
                    .map(|(i, text)| {
                        let (name, properties) = text.split_once('[').unwrap_or((text, ""));
                        let properties: Vec<_> = properties
                            .trim_end_matches(']')
                            .split(',')
                            .filter_map(|s| s.split_once('='))
                            .collect();
                        (x + i as i32 % 6, z + 1 + i as i32 / 6, name, properties)
                    })
                    .collect();
                let matches_block = |g: &Game<'_>| {
                    let registry = g.pack.assets.registry;
                    registry
                        .state(g.world.block(x, y, z))
                        .is_some_and(|s| s.name == block)
                        && states.iter().all(|(x, z, name, props)| {
                            registry.state(g.world.block(*x, y, *z)).is_some_and(|s| {
                                s.name == *name
                                    && s.properties.len() == props.len()
                                    && props.iter().all(|&(k, v)| {
                                        s.properties.get(k).is_some_and(|actual| actual == v)
                                    })
                            })
                        })
                };
                let check_models = |g: &Game<'_>| {
                    for (x, z, name, props) in &states {
                        let id = g.world.block(*x, y, *z);
                        let models = g.pack.render.model_catalog.collect_seeded(id, 0).unwrap();
                        assert!(!models.is_empty(), "no model for {name} {props:?}");
                        for (variant, model) in models {
                            assert!(
                                !model.faces.is_empty() && model.particle.is_some(),
                                "missing geometry or sprite for {name} {props:?}"
                            );
                            assert!(
                                variant.model.starts_with(name.split_once(':').unwrap().0),
                                "unexpected model for {name}: {}",
                                variant.model
                            );
                            println!(
                                "STATE {} {name} {props:?} model={} rotation={:?}",
                                id.0, variant.model, variant.rotations
                            );
                        }
                    }
                };
                mark("JOINED");
                let placing = std::env::var("NCLR_PLACE").as_deref() == Ok("1");
                let survival = std::env::var("NCLR_SURVIVAL").as_deref() == Ok("1");
                wait(g, "server stack and initial block update", |g| {
                    slot(g, &give, 1).is_some() && (placing || matches_block(g))
                });
                let received = |g: &Game<'_>| {
                    let stack = &g.inventory[slot(g, &give, 1).unwrap()];
                    let patch = stack.as_ref().unwrap().wire_patch();
                    let requested = std::env::var("NCLR_COMPONENTS").unwrap_or_default();
                    for key in requested.split(',').filter(|key| !key.is_empty()) {
                        let table = g
                            .remote
                            .as_ref()
                            .unwrap()
                            .builtin
                            .get("minecraft:data_component_type")
                            .unwrap();
                        let id = table.id(key).unwrap();
                        assert!(
                            horizon_protocol::item::WirePatch::adds(patch.as_deref().unwrap(), id),
                            "{key}"
                        );
                        println!("COMPONENT {key} ID {id}");
                    }
                    let encoded = g.to_network(stack).unwrap();
                    // The client returns the exact bytes it received. The server can
                    // enumerate the same components in a new order after saving.
                    assert_eq!(encoded.wire.0, patch);
                    let mut values = std::collections::BTreeMap::new();
                    if let Some(patch) = patch {
                        let table = g
                            .remote
                            .as_ref()
                            .unwrap()
                            .builtin
                            .get("minecraft:data_component_type")
                            .unwrap();
                        let (added, removed) =
                            horizon_protocol::item::WirePatch::decode(&patch).unwrap();
                        for (id, value) in added {
                            let name = table.name(id).unwrap().to_owned();
                            assert!(values.insert(name, Some(value)).is_none());
                        }
                        for id in removed {
                            let name = table.name(id).unwrap().to_owned();
                            assert!(values.insert(name, None).is_none());
                        }
                    }
                    values
                };
                let patch = received(g);
                assert!(g.creative);
                expected_categories(g);
                g.enter_creative_screen();
                let armor = std::env::var("NCLR_ARMOR").unwrap_or_default();
                let kits: Vec<Vec<_>> = armor
                    .split(';')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.split(',').collect())
                    .collect();
                for kit in &kits {
                    check_armor_models(g, kit);
                }
                if !kits.is_empty() {
                    assert!(g.items().get(&take).unwrap().equip_slot.is_none());
                    assert!(g.items().get(&give).unwrap().equip_slot.is_none());
                }
                let mut models = 0;
                let expected_model = std::env::var("NCLR_MODEL").unwrap_or_default();
                let mut model_hits = 0;
                for id in &added {
                    assert!(
                        g.creative_screen
                            .search_items()
                            .iter()
                            .any(|s| &*s.item == id.as_str()),
                        "{id}"
                    );
                    for display in [DisplayContext::Gui, DisplayContext::FirstPersonRightHand] {
                        let state = g.resolve_item(&ItemStack::new(id, 1), display, None, 0);
                        let first = state
                            .layers
                            .first()
                            .unwrap_or_else(|| panic!("no layer for {id}"));
                        assert!(
                            !first.extents.is_empty()
                                && first.particle.starts_with(id.split_once(':').unwrap().0),
                            "bad texture for {id}: {}",
                            first.particle
                        );
                        if let [item, sprite, quads] =
                            expected_model.split(',').collect::<Vec<_>>().as_slice()
                            && *item == id
                        {
                            let horizon_client::item_render::LayerGeometry::Quads(geometry) =
                                &first.geometry
                            else {
                                panic!("expected baked geometry for {id}")
                            };
                            assert_eq!(geometry.quads.len(), quads.parse::<usize>().unwrap());
                            for quad in &geometry.quads {
                                assert_eq!(quad.material.sprite, *sprite, "{id}");
                            }
                            assert_eq!(first.particle, *sprite);
                            println!("MODEL {id} {} quads {sprite}", geometry.quads.len());
                            model_hits += 1;
                        }
                        models += 1;
                    }
                }
                if !expected_model.is_empty() {
                    assert_eq!(model_hits, 2);
                }
                println!("RESOLVED {models} model views");
                let tab = g
                    .creative_screen
                    .tabs
                    .iter()
                    .find(|t| {
                        t.id.starts_with("nclr:fabric/")
                            && t.items.iter().any(|s| &*s.item == take.as_str())
                    })
                    .unwrap();
                let (page, idx) = (
                    tab.page,
                    tab.items
                        .iter()
                        .position(|s| &*s.item == take.as_str())
                        .unwrap(),
                );
                let tab_idx = g
                    .creative_screen
                    .tabs
                    .iter()
                    .position(|t| t.id == tab.id)
                    .unwrap();
                g.creative_screen.set_page(page);
                g.creative_screen.select(tab_idx);
                assert!(idx < 45);
                assert!(g.click_open_inventory(
                    Some(horizon_client::creative::Creative::DISPLAY + idx),
                    1,
                    Input::Swap
                ));
                assert!(
                    slot(g, &take, 1).is_some(),
                    "creative slot 2: {:?}",
                    g.inventory[1]
                        .as_ref()
                        .map(|s| (s.item.to_string(), s.count))
                );
                mark("TAKEN");
                wait(g, "server counted creative stack", |g| {
                    slot(g, "minecraft:stick", 1).is_some()
                });
                if survival {
                    wait(g, "survival before interactions", |g| {
                        !g.creative && !g.spectator()
                    });
                }
                if placing {
                    assert!(!matches_block(g));
                    g.set_screen(Screen::Playing);
                    g.selected = slot(g, &give, 1).unwrap();
                    assert!(g.selected < 9);
                    let [ex, ey, ez] = g.eye_position().unwrap();
                    let dx = f64::from(x) + 0.5 - ex;
                    let dz = f64::from(z) + 0.5 - ez;
                    g.yaw = (-dx).atan2(dz).to_degrees() as f32;
                    g.pitch = (ey - f64::from(y)).atan2(dx.hypot(dz)).to_degrees() as f32;
                    g.tick_hit.set(None);
                    assert_eq!(g.pick().unwrap().pos, [x, y - 1, z]);
                    g.use_delay = 0;
                    g.remote_send_state(crate::game::remote::SHIFT_INPUT);
                    g.click_mapping("key.use").unwrap();
                    g.remote_handle_input();
                    assert!(g.use_delay > 0);
                    g.remote_send_state(0);
                    g.selected = g.inventory[..9].iter().position(Option::is_none).unwrap();
                    g.remote_handle_input();
                    wait(g, "placed block and consumed survival stack", |g| {
                        matches_block(g) && (!survival || slot(g, &give, 1).is_none())
                    });
                    if survival {
                        // The server issues a new stack only after checking both
                        // the consumed item and the placed block.
                        mark("PLACED");
                        wait(g, "server confirmed survival placement", |g| {
                            slot(g, &give, 1).is_some()
                        });
                    }
                }
                check_models(g);
                if let Some(kit) = kits.first() {
                    creative_wear(g, kit);
                }
                g.leave_server(None).unwrap();
                assert!(
                    !g.creative_screen
                        .tabs
                        .iter()
                        .any(|t| t.id.starts_with("nclr:fabric/"))
                );
                assert!(
                    !g.creative_screen
                        .search_items()
                        .iter()
                        .any(|s| &*s.item == take.as_str())
                );
                std::thread::sleep(Duration::from_secs(1));
                join(g, &address);
                wait(g, "persisted stacks and chunk palette", |g| {
                    slot(g, &give, 1).is_some() && slot(g, &take, 1).is_some() && matches_block(g)
                });
                check_models(g);
                assert_eq!(received(g), patch, "component patch changed on rejoin");
                if survival {
                    wait(g, "survival after rejoin", |g| {
                        !g.creative && !g.spectator()
                    });
                }
                if let Ok(spec) = std::env::var("NCLR_MENU")
                    && !spec.is_empty()
                {
                    screen_round_trip(g, [x, y, z], &spec);
                }
                if let Ok(spec) = std::env::var("NCLR_WEAR")
                    && !spec.is_empty()
                {
                    wear_round_trip(g, &address, &give, &spec);
                }
                expected_categories(g);
                if let Some(kit) = kits.first() {
                    survival_requip(g, kit);
                }
                assert_eq!(std::fs::read(&original).unwrap(), report);
                mark("REJOINED");
                g.leave_server(None).unwrap();
            },
        );
    });
}

/// Exercise the same cursor, hit testing and press/release path as the game.
/// The fixture supplies a viewport but does not create a GPU window.
fn press_panel(g: &mut Game<'_>, at: [f32; 2], expected: Option<usize>) {
    let batch = g.batch_for_size().expect("menu needs a viewport");
    let (x, y) = g.inventory_origin(&batch);
    g.cursor = (x + at[0], y + at[1]).into();
    let (hit, outside) = g.inventory_target();
    assert_eq!(hit, expected, "wrong input target at {at:?}");
    if expected.is_some() {
        assert!(!outside, "slot outside the active panel at {at:?}");
    }
    g.inventory_press(false);
    g.inventory_mouse_release(false);
}

fn press_panel_slot(g: &mut Game<'_>, slot: usize) {
    let (x, y) = g.slot_position(slot);
    press_panel(g, [x + 8., y + 8.], Some(slot));
}

/// Server-backed screen test. The server decides whether each click is valid.
/// Exercise the actual GUI hitboxes, resource draw and normal slot click path.
fn screen_round_trip(g: &mut Game<'_>, pos: [i32; 3], spec: &str) {
    g.settings.gui_scale = 1;
    g.recipe_ui.test_viewport = Some([640, 480]);
    let mut parts = spec.split(',');
    let id = parts.next().unwrap();
    let index = parts.next().unwrap().parse::<usize>().unwrap();
    let item = parts.next().unwrap();
    let dynamic = g
        .remote
        .as_ref()
        .unwrap()
        .fabric_runtime
        .menu_ids()
        .any(|m| m == id);
    assert!(
        dynamic || g.fabric_screen(id).is_some(),
        "no negotiated screen for {id}"
    );
    mark("MENU");
    wait(g, "menu input", |g| slot(g, item, 1).is_some());
    let original = slot(g, item, 1).unwrap();
    let open = |g: &mut Game<'_>| {
        if std::env::var("NCLR_PLACE").as_deref() == Ok("1") {
            g.set_screen(Screen::Playing);
            g.selected = g.inventory[..9].iter().position(Option::is_none).unwrap();
            let [ex, ey, ez] = g.eye_position().unwrap();
            let dx = f64::from(pos[0]) + 0.5 - ex;
            let dz = f64::from(pos[2]) + 0.5 - ez;
            g.yaw = (-dx).atan2(dz).to_degrees() as f32;
            g.pitch = (ey - f64::from(pos[1]) - 0.5)
                .atan2(dx.hypot(dz))
                .to_degrees() as f32;
            g.tick_hit.set(None);
            assert_eq!(g.pick().unwrap().pos, pos);
            g.use_delay = 0;
            g.click_mapping("key.use").unwrap();
            g.remote_handle_input();
        } else {
            g.remote_click_block(pos);
        }
        wait_for_menu(g, id);
        check_menu(g, id)
    };
    let window = open(g);
    assert!(index < g.fabric_screen(id).unwrap().slots.len());
    assert_eq!(slot(g, item, 1), Some(original));
    let target = 300 + index;
    assert!(g.slot_view(target).is_none());
    // No input may leave the client before slot-count validation.
    g.remote.as_mut().unwrap().fabric_window = None;
    assert_eq!(g.wire_menu_slot(id, target), None);
    assert!(!g.remote_menu_ops(&[(Some(original), 0, Input::Pickup)]));
    assert!(!g.remote_menu_ops(&[(None, 0, Input::Pickup)]));
    g.remote.as_mut().unwrap().fabric_window = Some(window);
    let holding = |g: &Game<'_>| {
        g.carried
            .as_ref()
            .is_some_and(|s| &*s.item == item && s.count == 1)
    };
    press_panel_slot(g, original);
    wait(g, "pickup from player", |g| {
        holding(g) && g.slot_view(original).is_none()
    });
    press_panel_slot(g, target);
    wait(g, "server accepted input", |g| {
        g.carried.is_none()
            && g.slot_view(target)
                .is_some_and(|s| &*s.item == item && s.count == 1)
    });
    press_panel_slot(g, target);
    wait(g, "pickup from machine", |g| {
        holding(g) && g.slot_view(target).is_none()
    });
    press_panel_slot(g, original);
    wait(g, "returned to player", |g| {
        g.carried.is_none() && slot(g, item, 1) == Some(original)
    });
    g.close_container();
    g.set_screen(Screen::Playing);
    assert!(!g.native_screen_shown() && g.remote_menu_type().is_none());
    if !dynamic {
        // Exercise the plain slot frames even if a pack invalidates the PNG.
        g.remote
            .as_mut()
            .unwrap()
            .fabric_screens
            .get_mut(id)
            .unwrap()
            .texture = Some("test:textures/gui/unavailable_screen.png".to_owned());
    }
    let reopened = open(g);
    assert_ne!(window, reopened);
    let count = g.fabric_screen(id).unwrap().slots.len();
    assert!(index < count && g.slot_view(target).is_none());
    assert_eq!(slot(g, item, 1), Some(original));
    let receipt = std::env::var("NCLR_MENU_RECEIPT").unwrap();
    assert!(slot(g, &receipt, 1).is_none());
    mark("MENU_RETURNED");
    wait(g, "server counted the single returned item", |g| {
        slot(g, &receipt, 1).is_some()
    });
    // A stale layout must not remap the first player slot into the machine.
    // Inject one short full-content update after the real reopen round trip.
    g.apply_packet(C::ContainerSetContent(play::ContainerSetContent {
        container: reopened,
        state: 42,
        items: vec![None; count + 35],
        carried: None,
    }))
    .unwrap();
    assert!(g.remote_menu_type().is_none() && !g.native_screen_shown());
    assert_eq!(slot(g, item, 1), Some(original));
    mark("MENU_OK");
}

fn wait_for_menu(g: &mut Game<'_>, id: &str) {
    wait(g, "complete server menu", |g| {
        g.remote_menu_type() == Some(id)
            && g.native_screen_shown()
            && g.remote.as_ref().unwrap().fabric_window == Some(g.remote_menu().0)
    });
}

fn check_menu(g: &Game<'_>, id: &str) -> i32 {
    let window = g.remote_menu().0;
    assert!(window > 0);
    let layout = g.fabric_screen(id).unwrap();
    let mut batch = horizon_client::hud::HudBatch::scratch([640, 480]);
    let (ox, oy) = g.inventory_origin(&batch);
    assert!(g.draw_native_screen(&mut batch, ox, oy));
    let runtime = g.fabric_panel();
    println!(
        "MENU {id} window={window} slots={} size={:?} draws={} pictures={}",
        layout.slots.len() + 36,
        layout.size,
        runtime.map_or(0, |r| r.draws.len()),
        batch.pictures.len()
    );
    if let Some(rt) = runtime {
        assert_eq!(rt.window, window);
        if rt
            .draws
            .iter()
            .any(|d| matches!(d, horizon_client::fabric_items::runtime::Draw::Blit { .. }))
        {
            assert!(!batch.pictures.is_empty(), "no textures rendered");
        }
    } else if let Some(texture) = &layout.texture
        && !texture.starts_with("test:")
    {
        assert!(!batch.pictures.is_empty());
        let uv = [0, 1].map(|axis| f32::from(layout.size[axis]) / f32::from(layout.sheet[axis]));
        assert!(batch.vertices.iter().any(|v| v.uv == uv));
    } else {
        assert!(batch.pictures.is_empty());
        assert!(batch.vertices.len() >= 4 * 3 * (layout.slots.len() + 36));
    }
    let mut visited = std::collections::BTreeSet::new();
    for internal in (0..36).chain(300..300 + layout.slots.len()) {
        let (x, y) = g.slot_position(internal);
        if internal >= 300 {
            assert_eq!([x, y], layout.slots[internal - 300].map(f32::from));
        }
        assert_eq!(g.slot_at(&batch, ox + x + 8., oy + y + 8.), Some(internal));
        let wire = g.wire_menu_slot(id, internal).unwrap();
        if let Some(rt) = runtime {
            assert_eq!(rt.internal(wire), Some(internal));
        } else {
            assert_eq!(
                horizon_client::fabric_items::screens::screen_slot(layout.slots.len(), wire),
                Some(internal)
            );
        }
        assert!(visited.insert(wire) && wire < layout.slots.len() + 36);
    }
    window
}

/// Parameters are supplied by the test, never by the runtime. Drive an
/// actual on-screen action, touch key and server-side persistent inventory.
fn wear_round_trip(g: &mut Game<'_>, address: &str, item: &str, spec: &str) {
    let mut args = spec.split(',');
    let id = args.next().unwrap();
    let key = args.next().unwrap();
    let at: [f32; 2] = std::array::from_fn(|_| args.next().unwrap().parse().unwrap());
    let slots: usize = args.next().unwrap().parse().unwrap();
    let target = 300 + args.next().unwrap().parse::<usize>().unwrap();
    g.settings.gui_scale = 1;
    g.recipe_ui.test_viewport = Some([640, 480]);
    let check = |g: &Game<'_>| {
        check_menu(g, id);
        let active = g.fabric_panel().unwrap();
        assert_eq!(active.panel.slots.len() + 36, slots);
        assert!(!active.draws.is_empty());
    };
    let press = |g: &mut Game<'_>, at: [f32; 2]| press_panel(g, at, None);
    let open = |g: &mut Game<'_>, keypad: bool| {
        let code = horizon_client::keybinds::key_code(key).unwrap();
        assert!(
            g.remote
                .as_ref()
                .unwrap()
                .fabric_runtime
                .key_for(key)
                .is_some()
        );
        if keypad {
            let label = key
                .strip_prefix("key.keyboard.")
                .unwrap()
                .to_ascii_uppercase();
            g.touch.tap_label(&label);
            g.apply_touch_key_events();
        } else {
            use horizon_client_input::held::Source;
            g.mapped_key_from_source(code, true, false, Source::Touchpad)
                .unwrap();
            g.touch_key_input(code, true);
            g.mapped_key_from_source(code, false, false, Source::Touchpad)
                .unwrap();
            g.touch_key_input(code, false);
        }
        assert_eq!(
            g.screen,
            Screen::Playing,
            "a conflicting default binding opened another screen"
        );
        wait_for_menu(g, id);
        check(g);
    };
    let r = g.remote.as_ref().unwrap();
    println!(
        "REGISTERED menus={:?} keys={:?} configs={:?}",
        r.fabric_runtime.menu_ids().collect::<Vec<_>>(),
        r.fabric_runtime.keys().collect::<Vec<_>>(),
        r.registries
            .fabric_configs
            .iter()
            .map(|(k, _)| k)
            .collect::<Vec<_>>()
    );
    assert!(r.fabric_runtime.menu_ids().any(|name| name == id));
    g.set_screen(Screen::Playing);
    g.selected = slot(g, item, 1).unwrap();
    assert!(g.selected < 9);
    g.pitch = -82.;
    g.tick_hit.set(None);
    g.use_delay = 0;
    g.click_mapping("key.use").unwrap();
    g.remote_handle_input();
    wait_for_menu(g, id);
    check(g);
    let from = slot(g, "minecraft:stick", 1).unwrap();
    let holding = |g: &Game<'_>| {
        g.carried
            .as_ref()
            .is_some_and(|s| s.item.as_ref() == "minecraft:stick" && s.count == 1)
    };
    let stored = |g: &Game<'_>| {
        g.slot_view(target)
            .is_some_and(|s| s.item.as_ref() == "minecraft:stick" && s.count == 1)
    };
    assert!(g.slot_view(target).is_none());
    press_panel_slot(g, from);
    wait(g, "held test item", |g| {
        holding(g) && g.slot_view(from).is_none()
    });
    press_panel_slot(g, target);
    wait(g, "deposited test item", |g| {
        g.carried.is_none() && stored(g)
    });
    press(g, at);
    wait(g, "equipped item", |g| {
        g.remote_menu_type().is_none() && slot(g, item, 1).is_none()
    });
    mark("EQUIPPED");
    wait(g, "server confirmed equip", |g| {
        slot(g, "minecraft:paper", 1).is_some()
    });
    open(g, true);
    assert!(stored(g));
    g.close_container();
    g.set_screen(Screen::Playing);
    assert!(g.fabric_panel().is_none());
    g.leave_server(None).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    join(g, address);
    wait(g, "synced equipped inventory", |g| {
        slot(g, "minecraft:paper", 1).is_some()
    });
    if std::env::var("NCLR_SURVIVAL").as_deref() == Ok("1") {
        assert!(!g.creative && !g.spectator());
    }
    assert!(slot(g, item, 1).is_none());
    open(g, false);
    assert!(stored(g));
    press_panel_slot(g, target);
    wait(g, "withdrew stored item", |g| {
        holding(g) && g.slot_view(target).is_none()
    });
    let to = g
        .inventory
        .iter()
        .take(36)
        .position(Option::is_none)
        .unwrap();
    press_panel_slot(g, to);
    wait(g, "returned stored item", |g| {
        g.carried.is_none() && slot(g, "minecraft:stick", 1) == Some(to)
    });
    let unwear = std::env::var("NCLR_UNWEAR").unwrap_or_default();
    let points = unwear
        .split(',')
        .filter(|x| !x.is_empty())
        .map(|x| x.parse::<f32>().unwrap())
        .collect::<Vec<_>>();
    if points.is_empty() {
        press(g, at);
    } else {
        for (i, point) in points.chunks_exact(2).enumerate() {
            let before = g.fabric_panel().unwrap().draws.clone();
            press(g, [point[0], point[1]]);
            if (i + 1) * 2 < points.len() {
                wait(g, "next visible screen action", |g| {
                    g.fabric_panel().is_some_and(|p| p.draws != before)
                });
                check(g);
            }
        }
    }
    wait(g, "unequipped item", |g| {
        g.remote_menu_type().is_none() && slot(g, item, 1).is_some()
    });
    mark("UNEQUIPPED");
    wait(g, "server confirmed unequip", |g| {
        slot(g, "minecraft:apple", 1).is_some()
    });
}
