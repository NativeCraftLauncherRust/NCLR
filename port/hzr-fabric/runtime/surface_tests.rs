//! Exercise the same classification, packet preflight and server snapshots as the game.
use super::{Session, Surface, SurfaceUse, SurfaceUse::*};
use crate::items::{ItemInfo, ItemStack, Items};
use horizon_core::nbt::Tag;
use horizon_protocol::packets::play::{self, Serverbound as S};
use std::sync::Arc;

const POS: [i32; 3] = [-4, 65, 9];
const NAME: &str = "workshop:tray";
const TOOL: &str = "craft:press";
const FOOD: &str = "orchard:fruit";

fn fixture() -> (Session, Items) {
    let mut s = Session::default();
    for (name, main_hand_only) in [(NAME, true), ("workshop:stand", false)] {
        s.surfaces.insert(
            name.into(),
            Surface {
                height: 0.125,
                main_hand_only,
            },
        );
    }
    s.tools.insert(TOOL.into());
    let mut items = Items::empty();
    Arc::make_mut(&mut items.items).insert(
        FOOD.into(),
        ItemInfo {
            id: FOOD.into(),
            food: Some((2, 1.0)),
            ..Default::default()
        },
    );
    (s, items)
}

fn sync(s: &mut Session, pos: [i32; 3], count: i32) {
    let entries = if count == 0 {
        vec![]
    } else {
        vec![Tag::compound([
            ("Slot", Tag::Byte(0)),
            ("id", Tag::String(FOOD.into())),
            ("count", Tag::Int(count)),
        ])]
    };
    s.update_block_entity(
        pos,
        NAME,
        NAME,
        &Tag::compound([("Inventory", Tag::compound([("Items", Tag::List(entries))]))]),
    );
}

fn route(s: &Session, items: &Items) -> SurfaceUse {
    s.surface_use(
        POS,
        NAME,
        Some(&ItemStack::new(TOOL, 1)),
        Some(&ItemStack::new(FOOD, 4)),
        items,
        true,
    )
}

fn hit(seq: i32) -> play::UseItemOn {
    play::UseItemOn {
        hand: 0,
        pos: POS,
        face: 1,
        cursor: [0.25, 0.125, 0.75],
        inside: false,
        world_border: false,
        sequence: seq,
    }
}

#[test]
fn normal_and_unproven_handlers_keep_both_hands() {
    let (mut s, items) = fixture();
    sync(&mut s, POS, 0);
    let main = ItemStack::new(TOOL, 1);
    let off = ItemStack::new(FOOD, 2);
    for name in ["minecraft:stone", "other:tray", "workshop:stand"] {
        assert_eq!(
            s.surface_use(POS, name, Some(&main), Some(&off), &items, true),
            Normal
        );
    }
    assert!(Normal.checked_packets(None, hit(1), |_| panic!()).is_none());
    for (a, b, allowed) in [
        (Some(&main), None, true),
        (None, Some(&off), true),
        (Some(&off), Some(&main), true),
        (Some(&main), Some(&main), true),
        (Some(&main), Some(&off), false),
    ] {
        assert_eq!(
            s.surface_use(POS, NAME, a, b, &items, allowed),
            MainHandOnly
        );
    }
}

#[test]
fn one_use_per_press_with_empty_or_loaded_offhand() {
    let (mut s, items) = fixture();
    let tool = ItemStack::new(TOOL, 1);
    let food = ItemStack::new(FOOD, 3);
    for count in [1, 6] {
        sync(&mut s, POS, count);
        for off in [None, Some(&food)] {
            for seq in [7, 8] {
                let action = s.surface_use(POS, NAME, Some(&tool), off, &items, true);
                assert_eq!(action, MainHandOnly);
                let packets = action.checked_packets(None, hit(seq), |_| false).unwrap();
                assert!(
                    matches!(&packets[..], [S::UseItemOn(p)] if p.hand == 0 && p.pos == POS && p.sequence == seq)
                );
            }
        }
        // No local prediction of a new snapshot or stack count.
        assert_eq!(s.surface_items().next().unwrap().3.count, count as u32);
    }
}

#[test]
fn repeated_supply_and_processing_restore_the_original_hand() {
    let (mut s, items) = fixture();
    sync(&mut s, POS, 0);
    let (mut main, mut off) = (TOOL, FOOD);
    let mut remaining = 4;
    for i in 0..4 {
        let use_on = route(&s, &items);
        assert_eq!(use_on, SupplyFromOffhand);
        let batch = use_on
            .checked_packets(None, hit(i * 2 + 1), |_| false)
            .unwrap();
        assert_eq!(batch.len(), 3);
        for packet in batch {
            match packet {
                S::PlayerAction(p) if p.action == 7 => std::mem::swap(&mut main, &mut off),
                S::UseItemOn(p) => {
                    assert_eq!((p.hand, p.pos, main), (0, POS, FOOD));
                    remaining -= 1;
                }
                _ => panic!("unexpected packet"),
            }
        }
        assert_eq!((main, off, remaining), (TOOL, FOOD, 3 - i));
        s.begin_surface_bridge(POS, i as u64);
        assert_eq!(route(&s, &items), Pending);
        sync(&mut s, POS, 1);
        assert_eq!(route(&s, &items), MainHandOnly);
        let process = route(&s, &items)
            .checked_packets(None, hit(i * 2 + 2), |_| false)
            .unwrap();
        assert!(matches!(&process[..], [S::UseItemOn(p)] if p.hand == 0 && p.pos == POS));
        sync(&mut s, POS, 0);
    }
    assert_eq!(
        s.surface_use(
            POS,
            NAME,
            Some(&ItemStack::new(TOOL, 1)),
            None,
            &items,
            true
        ),
        MainHandOnly
    );
}

#[test]
fn pending_is_local_and_timeout_does_not_reuse_empty_evidence() {
    let (mut s, items) = fixture();
    assert_eq!(route(&s, &items), MainHandOnly);
    sync(&mut s, POS, 0);
    s.begin_surface_bridge(POS, 10);
    let other = [30, 65, 30];
    sync(&mut s, other, 0);
    assert_eq!(
        s.surface_use(
            other,
            NAME,
            Some(&ItemStack::new(TOOL, 1)),
            Some(&ItemStack::new(FOOD, 1)),
            &items,
            true
        ),
        SupplyFromOffhand
    );
    s.update_block_entity(
        POS,
        "unknown:other",
        NAME,
        &Tag::compound([("Items", Tag::List(vec![]))]),
    );
    s.expire_surface_bridges(29);
    assert_eq!(route(&s, &items), Pending);
    assert!(
        Pending
            .checked_packets(None, hit(5), |_| panic!())
            .is_none()
    );
    s.expire_surface_bridges(30);
    assert_eq!(route(&s, &items), MainHandOnly);
    sync(&mut s, POS, 0);
    assert_eq!(route(&s, &items), SupplyFromOffhand);
    for clear in 0..3 {
        s.begin_surface_bridge(POS, 42);
        match clear {
            0 => s.forget_block(POS),
            1 => s.forget_columns(|column| column == (-1, 0)),
            _ => s.clear_level(),
        }
        assert_eq!(route(&s, &items), MainHandOnly);
        sync(&mut s, POS, 0);
    }
}

#[test]
fn canceling_any_packet_prevents_a_partial_swap() {
    for reject in 0..4 {
        let mut index = 0;
        assert!(
            SupplyFromOffhand
                .checked_packets(Some(2), hit(42), |_| {
                    index += 1;
                    index == reject + 1
                })
                .is_none()
        );
    }
    let mut off = hit(7);
    off.hand = 1;
    assert!(
        MainHandOnly
            .checked_packets(None, off, |_| panic!())
            .is_none()
    );
    let batch = SupplyFromOffhand
        .checked_packets(Some(2), hit(42), |_| false)
        .unwrap();
    assert!(
        matches!(&batch[..], [S::SetCarriedItem(slot), S::PlayerAction(_), S::UseItemOn(_), S::PlayerAction(_)] if slot.slot == 2)
    );
}

#[test]
fn supply_reaches_older_wire_as_one_main_use_between_two_swaps() {
    use horizon_protocol::{
        PROTOCOL_VERSION, State,
        adapter::{ServerVersion, Session as Protocol},
        buf::{Reader, Writer, unpack_block_pos},
        ids,
    };
    let version = ServerVersion::V1_21_1;
    let wire = Protocol::new(version);
    let mut handshake = Writer::new();
    handshake.varint(ids::handshake::serverbound::INTENTION);
    handshake.varint(PROTOCOL_VERSION);
    handshake.string("localhost");
    handshake.u16(25565);
    handshake.varint(2);
    wire.serverbound(&handshake.data).unwrap();
    for id in [
        ids::login::serverbound::LOGIN_ACKNOWLEDGED,
        ids::configuration::serverbound::FINISH_CONFIGURATION,
    ] {
        let mut packet = Writer::new();
        packet.varint(id);
        wire.serverbound(&packet.data).unwrap();
    }
    assert_eq!(wire.writing(), State::Play);
    let batch = SupplyFromOffhand
        .checked_packets(None, hit(321), |_| false)
        .unwrap();
    assert_eq!(batch.len(), 3);
    for (index, packet) in batch.iter().enumerate() {
        let bytes = wire.serverbound(&packet.encode()).unwrap().unwrap();
        let mut reader = Reader::new(&bytes);
        assert_eq!(
            Some(reader.varint().unwrap()),
            version.serverbound_id(State::Play, packet.id())
        );
        if index == 1 {
            assert_eq!(reader.varint().unwrap(), 0);
            assert_eq!(unpack_block_pos(reader.i64().unwrap()), POS);
            assert_eq!(reader.varint().unwrap(), 1);
            for value in hit(321).cursor {
                assert_eq!(reader.f32().unwrap(), value);
            }
            assert!(!reader.bool().unwrap());
            assert_eq!(reader.varint().unwrap(), 321);
        } else {
            assert_eq!(reader.varint().unwrap(), 6);
            assert_eq!(reader.i64().unwrap(), 0);
            assert_eq!(reader.u8().unwrap(), 0);
            assert_eq!(reader.varint().unwrap(), 0);
        }
        assert!(reader.rest().is_empty());
    }
    assert!(wire.take_outgoing().is_empty());
}

/// Optional integration check for a captured server, using only the surface
/// and tool ids admitted by its block/item tables and local bytecode evidence.
pub(in crate::fabric_items) fn check_negotiated(s: &mut Session, resources: &std::path::Path) {
    let components: serde_json::Value =
        serde_json::from_slice(&std::fs::read(resources.join("items.json")).unwrap()).unwrap();
    let mut items = Items::empty();
    for (id, data) in components.as_object().unwrap() {
        let food = &data["minecraft:food"];
        if let (Some(n), Some(saturation)) =
            (food["nutrition"].as_u64(), food["saturation"].as_f64())
        {
            Arc::make_mut(&mut items.items).insert(
                id.as_str().into(),
                ItemInfo {
                    id: id.as_str().into(),
                    food: Some((n as u32, saturation as f32)),
                    ..Default::default()
                },
            );
        }
    }
    let names: Vec<_> = s
        .surfaces
        .iter()
        .filter(|(_, v)| v.main_hand_only)
        .map(|(k, _)| k.clone())
        .collect();
    let tools: Vec<_> = s
        .tools
        .iter()
        .map(|v| ItemStack::new(v.as_str(), 1))
        .collect();
    assert!(!items.items.is_empty() && !tools.is_empty() && !names.is_empty());
    let mut pairs = 0usize;
    for name in &names {
        s.update_block_entity(
            POS,
            name,
            name,
            &Tag::compound([("Items", Tag::List(vec![]))]),
        );
        for tool in &tools {
            for item in items.items.keys() {
                let food = ItemStack::new(item.as_ref(), 2);
                assert_eq!(
                    s.surface_use(POS, name, Some(tool), Some(&food), &items, true),
                    SupplyFromOffhand
                );
                pairs += 1;
            }
        }
        let food = ItemStack::new(items.items.keys().next().unwrap().as_ref(), 2);
        for count in [1, 3] {
            let stack = Tag::compound([
                ("Slot", Tag::Byte(0)),
                ("id", Tag::String(food.item.as_ref().into())),
                ("count", Tag::Int(count)),
            ]);
            s.update_block_entity(
                POS,
                name,
                name,
                &Tag::compound([("Items", Tag::List(vec![stack]))]),
            );
            assert_eq!(s.surface_items().next().unwrap().3.count, count as u32);
            for tool in &tools {
                for off in [Some(&food), None] {
                    assert_eq!(
                        s.surface_use(POS, name, Some(tool), off, &items, true),
                        MainHandOnly
                    );
                }
            }
        }
        s.forget_block(POS);
    }
    eprintln!(
        "Surface replay: {names:?}, {} negotiated tools, {pairs} supply combinations",
        tools.len()
    );
}
