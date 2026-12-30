use super::*;
use crate::{
    adapter::Session,
    packets::{
        Empty, configuration, handshake, login,
        play::{self, Serverbound as S},
    },
};

fn session(p: i32) -> Session {
    let s = Session::for_protocol(p).unwrap();
    let packet = s
        .serverbound(
            &handshake::Serverbound::Intention(handshake::Intention {
                protocol: crate::PROTOCOL_VERSION,
                host: "server.example".into(),
                port: 25567,
                intent: handshake::LOGIN,
            })
            .encode(),
        )
        .unwrap()
        .unwrap();
    let mut r = Reader::new(&packet);
    assert_eq!(r.varint().unwrap(), 0);
    assert_eq!(r.varint().unwrap(), p);
    assert_eq!(r.string(255).unwrap(), "server.example");
    assert_eq!(r.u16().unwrap(), 25567);
    assert_eq!(r.varint().unwrap(), handshake::LOGIN);
    assert!(r.rest().is_empty());
    s
}

fn playing(p: i32) -> Session {
    let s = session(p);
    assert_eq!(
        s.serverbound(&login::Serverbound::LoginAcknowledged(Empty).encode())
            .unwrap(),
        None
    );
    assert_eq!(s.writing(), State::Configuration);
    assert_eq!(
        s.serverbound(&configuration::Serverbound::FinishConfiguration(Empty).encode())
            .unwrap(),
        None
    );
    assert_eq!(s.writing(), State::Play);
    s
}

fn wire(s: &Session, packet: S) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    all.extend(s.serverbound(&packet.encode()).unwrap());
    all.extend(s.take_outgoing());
    all
}

#[test]
fn releases_are_unique_and_handshake_preserves_destination() {
    let mut ids = std::collections::HashSet::new();
    for (p, v) in versions() {
        assert!(!v.is_empty() && supported(p) && ids.insert(p));
        assert_eq!(session(p).wire_protocol(), p);
    }
    assert_eq!(ids.len(), 52);
    for n in [-1, 0, 3, 6, 46, 48, 106, 778, 0x4000_0001] {
        assert!(!supported(n));
        assert!(Session::for_protocol(n).is_err());
    }
}

#[test]
fn legacy_login_name_uuid_and_encryption_lengths() {
    for (p, _) in versions().filter(|v| v.0 < 764) {
        let s = session(p);
        let packet = s
            .serverbound(
                &login::Serverbound::Hello(login::ServerHello {
                    name: "TestPlayer".into(),
                    uuid: 0x1234,
                })
                .encode(),
            )
            .unwrap()
            .unwrap();
        let mut r = Reader::new(&packet);
        assert_eq!(r.varint().unwrap(), 0);
        assert_eq!(r.string(16).unwrap(), "TestPlayer");
        if (759..=760).contains(&p) {
            assert!(!r.bool().unwrap());
        }
        if p >= 760 {
            assert!(r.bool().unwrap());
            assert_eq!(r.uuid().unwrap(), 0x1234);
        }
        assert!(r.rest().is_empty(), "login {p}");
        let mut b = Bridge::new(p).unwrap();
        let mut key = Writer::new();
        key.varint(1);
        key.byte_array(&[1; 128]);
        key.byte_array(&[2; 128]);
        let bytes = b.outgoing(State::Login, key.data).unwrap().unwrap();
        let mut r = Reader::new(&bytes);
        assert_eq!(r.varint().unwrap(), 1);
        for i in [1, 2] {
            if i == 2 && (759..=760).contains(&p) {
                assert!(r.bool().unwrap());
            }
            if p < 47 {
                assert_eq!(r.u16().unwrap(), 128);
            } else {
                assert_eq!(r.varint().unwrap(), 128);
            }
            assert_eq!(r.bytes(128).unwrap(), &[i; 128]);
        }
        assert!(r.rest().is_empty());
    }
}

#[test]
fn login_17_accepts_compact_uuid_and_rejects_truncation() {
    let mut b = Bridge::new(4).unwrap();
    let mut w = Writer::new();
    w.string("0123456789abcdef0123456789abcdef");
    w.string("TestPlayer");
    let mut packets = b.incoming(State::Login, 2, w.data).unwrap();
    let (_, bytes) = packets.pop().unwrap();
    let mut r = Reader::new(&bytes);
    assert_eq!(r.uuid().unwrap(), 0x0123456789abcdef0123456789abcdef);
    assert_eq!(r.string(16).unwrap(), "TestPlayer");
    assert_eq!(r.varint().unwrap(), 0);
    assert!(b.incoming(State::Login, 2, vec![1, 0]).is_err());
    assert!(b.incoming(State::Login, 1, vec![0, 127, 255, 1]).is_err());
}

#[test]
fn spectator_click_is_one_targeted_interaction_since_1_8() {
    for (p, _) in versions().filter(|v| v.0 < 764) {
        let s = playing(p);
        let click = |target| wire(&s, S::SpectatorAction(play::SpectatorAction { target }));
        assert!(click(None).is_empty());
        let packets = click(Some(300));
        let uuid = 0x1234_u128;
        let teleport = wire(&s, S::TeleportToEntity(play::TeleportToEntity { uuid }));
        if p < 47 {
            assert!(teleport.is_empty());
            assert!(packets.is_empty());
            continue;
        }
        assert_eq!(teleport.len(), 1, "protocol {p}");
        let mut r = Reader::new(&teleport[0]);
        assert_eq!(
            by_id(profile(p).unwrap().outgoing, r.varint().unwrap()),
            Some("spectate")
        );
        assert_eq!(r.uuid().unwrap(), uuid);
        assert!(r.rest().is_empty());
        assert_eq!(packets.len(), 1, "protocol {p}");
        let mut r = Reader::new(&packets[0]);
        assert_eq!(
            by_id(profile(p).unwrap().outgoing, r.varint().unwrap()),
            Some("use_entity")
        );
        assert_eq!(r.varint().unwrap(), 300);
        assert_eq!(r.varint().unwrap(), 1);
        if p >= 735 {
            assert!(!r.bool().unwrap());
        }
        assert!(r.rest().is_empty());
    }
}

#[test]
fn classic_attack_uses_one_swing_and_no_offhand() {
    for p in [4, 5, 47, 107, 210, 315, 735, 763] {
        let s = playing(p);
        let classic = CombatMode::for_protocol(p);
        assert_eq!(classic.swing_first(), p <= 47);
        assert_eq!(classic.sword_blocks("minecraft:diamond_sword"), p <= 47);
        assert!(!classic.sword_blocks("minecraft:shield"));
        assert!(!classic.sword_blocks("custom:stone_sword"));
        let swing = S::Punch(Empty);
        let hit = S::Attack(play::Attack { id: 300 });
        let pair = if classic.swing_first() {
            [swing, hit]
        } else {
            [hit, swing]
        };
        let mut packets = pair
            .into_iter()
            .flat_map(|msg| wire(&s, msg))
            .collect::<Vec<_>>();
        assert_eq!(packets.len(), 2);
        if p <= 47 {
            packets.reverse();
        }
        let profile = profile(p).unwrap();
        let mut r = Reader::new(&packets[0]);
        assert_eq!(
            by_id(profile.outgoing, r.varint().unwrap()),
            Some("use_entity")
        );
        let target = if p < 47 { r.i32() } else { r.varint() }.unwrap();
        assert_eq!(target, 300);
        assert_eq!(r.u8().unwrap(), 1);
        if p >= 735 {
            assert!(!r.bool().unwrap());
        }
        assert!(r.rest().is_empty());
        let mut r = Reader::new(&packets[1]);
        assert_eq!(
            by_id(profile.outgoing, r.varint().unwrap()),
            Some("arm_animation")
        );
        if p < 47 {
            assert_eq!(r.i32().unwrap(), 0);
            assert_eq!(r.u8().unwrap(), 1);
        }
        if p >= 107 {
            assert_eq!(r.varint().unwrap(), 0);
        }
        assert!(r.rest().is_empty());
        let swap = S::PlayerAction(play::PlayerAction {
            action: 7,
            pos: [0; 3],
            direction: 0,
            sequence: 0,
        });
        assert_eq!(wire(&s, swap).is_empty(), p <= 47);
        let off = S::UseItem(play::UseItem {
            hand: 1,
            sequence: 2,
            yaw: 0.,
            pitch: 0.,
        });
        assert_eq!(wire(&s, off).is_empty(), p <= 47);
        let main = S::UseItem(play::UseItem {
            hand: 0,
            sequence: 3,
            yaw: 0.,
            pitch: 0.,
        });
        let data = wire(&s, main);
        assert_eq!(data.len(), 1);
        let mut r = Reader::new(&data[0]);
        let name = by_id(profile.outgoing, r.varint().unwrap());
        if p <= 47 {
            assert_eq!(name, Some("block_place"));
            assert!(
                r.bytes(if p < 47 { 10 } else { 9 })
                    .unwrap()
                    .iter()
                    .all(|&v| v == 255)
            );
        } else {
            assert_eq!(name, Some("use_item"));
        }
        let release = S::PlayerAction(play::PlayerAction {
            action: 6,
            pos: [0; 3],
            direction: 0,
            sequence: 0,
        });
        let data = wire(&s, release);
        assert_eq!(data.len(), 1);
        let mut r = Reader::new(&data[0]);
        assert_eq!(
            by_id(profile.outgoing, r.varint().unwrap()),
            Some("block_dig")
        );
        assert_eq!(r.varint().unwrap(), 5);
    }
}

#[test]
fn entity_interaction_is_not_repeated_on_17() {
    for p in [4, 5, 47, 107, 763] {
        let s = playing(p);
        let interaction = |hand| {
            S::Interact(play::Interact {
                id: 58,
                hand,
                location: [0.2, 0.5, 0.7],
                secondary: true,
            })
        };
        let packets = wire(&s, interaction(0));
        assert_eq!(packets.len(), if p < 47 { 1 } else { 2 });
        if p < 47 {
            assert_eq!(packets[0], vec![2, 0, 0, 0, 58, 0]);
        }
        assert_eq!(wire(&s, interaction(1)).is_empty(), p < 107);
    }
}

#[test]
fn before_join_replies_are_bounded_and_keepalives_are_not_queued() {
    for (p, _) in versions().filter(|v| v.0 < 764) {
        let mut b = Bridge::new(p).unwrap();
        let packet = |name| number(profile(p).unwrap().incoming, name).unwrap();
        let ping = (-1234i64).to_be_bytes();
        let bytes = b.send_play("keep_alive", &ping).unwrap().unwrap();
        let mut r = Reader::new(&bytes);
        r.varint().unwrap();
        let action = b
            .incoming(
                State::Configuration,
                packet("keep_alive"),
                r.rest().to_vec(),
            )
            .unwrap();
        assert_eq!(action, vec![(3, ping.to_vec())]);
        assert!(b.pending.is_empty());
        assert_eq!(
            b.incoming(State::Configuration, packet("kick_disconnect"), vec![1, 2])
                .unwrap(),
            vec![(1, vec![1, 2])]
        );
        for _ in 0..64 {
            assert!(
                b.incoming(State::Configuration, packet("position"), vec![])
                    .unwrap()
                    .is_empty()
            );
        }
        assert!(
            b.incoming(State::Configuration, packet("position"), vec![])
                .is_err()
        );
        assert!(
            b.incoming(State::Configuration, packet("login"), vec![0; 3])
                .is_err()
        );
    }
}

#[test]
fn error_context_excludes_untrusted_contents() {
    let e = diagnostic(
        47,
        State::Play,
        "decode",
        0x21,
        Error::new("private user message"),
    );
    assert!(e.0.contains("47 Play decode 0x21"));
    assert!(!e.0.contains("private"));
}

#[test]
fn terrain_before_teleport_tracks_the_spawn_area_only_until_positioned() {
    for p in [393, 401, 404] {
        let mut b = Bridge::new(p).unwrap();
        let mut center = (0i32, 0i32);
        for x in -97..=-77 {
            for z in 500..=520 {
                if let Some((id, bytes)) = b.early_center(x, z) {
                    assert_eq!(by_id(base().incoming, id), Some("update_view_position"));
                    let mut r = Reader::new(&bytes);
                    center = (r.varint().unwrap(), r.varint().unwrap());
                }
                assert!(center.0.abs_diff(x) <= 13 && center.1.abs_diff(z) <= 13);
            }
        }
        assert_eq!(center, (-87, 510));
        let mut pos = Writer::new();
        for n in [-1376.1, 8.0, 8160.0] {
            pos.f64(n);
        }
        pos.f32(0.);
        pos.f32(0.);
        pos.u8(0);
        pos.varint(1);
        let packets = b.receive_play("position", pos.data).unwrap();
        assert_eq!(packets[0], chunk::view_center(-87, 510));
        assert!(b.early_center(23, 32).is_none());
    }
    assert!(Bridge::new(477).unwrap().early_center(12, 15).is_none());
}

#[test]
fn encrypted_handshake_to_compressed_login_uses_each_release_layout() {
    use crate::connection::{Connection, Pipe};
    use crate::rsa::{RsaPrivateKey, RsaPublicKey};
    let server_key = RsaPrivateKey::generate(1024).unwrap();
    let uuid = 0x00112233445566778899aabbccddeeff;
    for (p, _) in versions() {
        let (a, b) = Pipe::pair();
        let mut client = Connection::local(a);
        let mut server = Connection::local(b);
        client.adapt_protocol(p).unwrap();
        client
            .send(
                &handshake::Serverbound::Intention(handshake::Intention {
                    protocol: crate::PROTOCOL_VERSION,
                    host: "test.local".into(),
                    port: 25565,
                    intent: handshake::LOGIN,
                })
                .encode(),
            )
            .unwrap();
        let (id, bytes) = server.recv().unwrap();
        assert_eq!(id, 0);
        assert_eq!(Reader::new(&bytes).varint().unwrap(), p);
        client
            .send(
                &login::Serverbound::Hello(login::ServerHello {
                    name: "Fixture".into(),
                    uuid,
                })
                .encode(),
            )
            .unwrap();
        assert_eq!(server.recv().unwrap().0, 0);
        let challenge = [12, 34, 56, 78];
        let mut hello = Writer::new();
        hello.varint(1);
        hello.string("");
        for field in [server_key.public_der().as_slice(), challenge.as_slice()] {
            if p < 47 {
                hello.i16(field.len() as i16);
                hello.bytes(field);
            } else {
                hello.byte_array(field);
            }
        }
        if p >= 766 {
            hello.bool(true);
        }
        server.send(&hello.data).unwrap();
        let (id, bytes) = client.recv().unwrap();
        let login::Clientbound::Hello(h) = login::Clientbound::decode(id, &bytes).unwrap() else {
            panic!("missing hello")
        };
        assert!(h.should_authenticate, "{p}");
        assert_eq!(h.challenge, challenge);
        let key = RsaPublicKey::from_der(&h.public_key).unwrap();
        let secret = crate::crypto::generate_secret().unwrap();
        client
            .send(
                &login::Serverbound::Key(login::Key {
                    key: key.encrypt(&secret).unwrap(),
                    challenge: key.encrypt(&h.challenge).unwrap(),
                })
                .encode(),
            )
            .unwrap();
        let (id, bytes) = server.recv().unwrap();
        assert_eq!(id, 1);
        let mut r = Reader::new(&bytes);
        for (i, want) in [secret.as_slice(), challenge.as_slice()]
            .into_iter()
            .enumerate()
        {
            if i == 1 && matches!(p, 759 | 760) {
                assert!(r.bool().unwrap());
            }
            let n = if p < 47 {
                usize::from(r.u16().unwrap())
            } else {
                r.count(4096).unwrap()
            };
            assert_eq!(server_key.decrypt(r.bytes(n).unwrap()).unwrap(), want);
        }
        assert!(r.rest().is_empty());
        server.enable_encryption(&secret);
        client.enable_encryption(&secret);
        if p >= 47 {
            server.send(&[3, 1]).unwrap();
            let (id, bytes) = client.recv().unwrap();
            assert!(matches!(
                login::Clientbound::decode(id, &bytes).unwrap(),
                login::Clientbound::Compression(_)
            ));
            server.set_compression(1);
            client.set_compression(1);
        }
        let mut ok = Writer::new();
        ok.varint(2);
        if p < 735 {
            ok.string(&crate::crypto::uuid_string(uuid));
        } else {
            ok.uuid(uuid);
        }
        ok.string("Fixture");
        if p >= 759 {
            ok.varint(0);
        }
        if (766..=767).contains(&p) {
            ok.bool(false);
        }
        if p >= 776 {
            ok.uuid(9);
        }
        server.send(&ok.data).unwrap();
        let (id, bytes) = client.recv().unwrap_or_else(|e| panic!("login {p}: {e}"));
        let login::Clientbound::LoginFinished(result) =
            login::Clientbound::decode(id, &bytes).unwrap_or_else(|e| panic!("profile {p}: {e}"))
        else {
            panic!("no profile")
        };
        assert_eq!(result.profile.uuid, uuid);
        assert_eq!(result.profile.name, "Fixture");
    }
}

#[test]
fn menu_channels_and_numeric_effect_ids_follow_the_server_release() {
    for p in [
        4, 5, 47, 107, 340, 393, 401, 404, 477, 754, 755, 756, 759, 760, 763,
    ] {
        let s = playing(p);
        let table = profile(p).unwrap();
        for (packet, name, channel) in [
            (
                S::SetBeacon(play::SetBeacon {
                    primary: Some(0),
                    secondary: None,
                }),
                "set_beacon_effect",
                "MC|Beacon",
            ),
            (
                S::SelectTrade(play::SelectTrade { item: 3 }),
                "select_trade",
                "MC|TrSel",
            ),
            (
                S::RenameItem(play::RenameItem {
                    name: "铁剑".into(),
                }),
                "name_item",
                "MC|ItemName",
            ),
        ] {
            let sent = wire(&s, packet);
            assert_eq!(sent.len(), 1, "{p} {name}");
            let mut r = Reader::new(&sent[0]);
            let packet = by_id(table.outgoing, r.varint().unwrap());
            if p < 393 {
                assert_eq!(packet, Some("custom_payload"));
                assert_eq!(r.string(16).unwrap(), channel);
                if p < 47 {
                    assert_eq!(usize::from(r.u16().unwrap()), r.remaining());
                }
            } else {
                assert_eq!(packet, Some(name));
            }
            match channel {
                "MC|TrSel" => assert_eq!(
                    if p < 393 {
                        r.i32().unwrap()
                    } else {
                        r.varint().unwrap()
                    },
                    3
                ),
                "MC|ItemName" if p < 47 => assert_eq!(r.rest(), "铁剑".as_bytes()),
                "MC|ItemName" => assert_eq!(r.string(30).unwrap(), "铁剑"),
                _ if p < 393 => assert_eq!([r.i32().unwrap(), r.i32().unwrap()], [1, 0]),
                _ if p < 759 => assert_eq!([r.varint().unwrap(), r.varint().unwrap()], [1, 0]),
                _ => {
                    assert!(r.bool().unwrap());
                    assert_eq!(r.varint().unwrap(), 1);
                    assert!(!r.bool().unwrap());
                }
            }
            assert!(r.rest().is_empty());
        }
    }
}

#[test]
fn edit_book_uses_old_channels_and_switches_from_written_to_writable_in_19() {
    for p in [
        4, 5, 47, 107, 340, 393, 401, 404, 477, 754, 755, 756, 759, 763,
    ] {
        let s = playing(p);
        let sent = wire(
            &s,
            S::EditBook(play::EditBook {
                slot: 0,
                pages: vec!["One".into(), "二".into()],
                title: Some("Signed".into()),
            }),
        );
        assert_eq!(sent.len(), 1, "book {p}");
        let mut r = Reader::new(&sent[0]);
        let name = by_id(profile(p).unwrap().outgoing, r.varint().unwrap());
        if p < 393 {
            assert_eq!(name, Some("custom_payload"));
            assert_eq!(r.string(16).unwrap(), "MC|BSign");
            if p < 47 {
                assert_eq!(usize::from(r.u16().unwrap()), r.remaining());
            }
            assert_eq!(r.i16().unwrap(), if p < 107 { 387 } else { 386 });
        } else {
            assert_eq!(name, Some("edit_book"));
            if p >= 756 {
                assert_eq!(r.varint().unwrap(), 0);
                assert_eq!(r.varint().unwrap(), 2);
            } else {
                let mut w = Writer::new();
                Bridge::new(p).unwrap().slot(&mut r, &mut w).unwrap();
                let mut book = Reader::new(&w.data);
                assert!(book.bool().unwrap());
                assert_eq!(
                    by_id(
                        super::super::v1_20_2_ids::OLD_ITEM_NAMES,
                        book.varint().unwrap()
                    ),
                    Some("minecraft:writable_book")
                );
            }
        }
    }
}

#[test]
fn only_17_allows_zero_padding_in_trader_list() {
    for p in [4, 5, 47, 107, 340, 393, 404] {
        let b = Bridge::new(p).unwrap();
        let mut input = Writer::new();
        input.string(if p < 393 {
            "MC|TrList"
        } else {
            "minecraft:trader_list"
        });
        if p < 47 {
            input.i16(256);
        }
        input.i32(1);
        input.u8(0);
        input.bytes(&[0; 251]);
        assert_eq!(b.receive_custom(&input.data).is_ok(), p < 47);
        *input.data.last_mut().unwrap() = 2;
        assert!(b.receive_custom(&input.data).is_err());
    }
}

fn pinned(source: Packets) -> Vec<play::Clientbound> {
    let s = session(764);
    let mut login = Writer::new();
    login.uuid(42);
    login.string("Fixture");
    login.varint(0);
    s.clientbound(2, login.data).unwrap();
    assert_eq!(s.reading(), State::Configuration);
    s.clientbound(2, vec![]).unwrap();
    // The adapter emits built-in configuration registries at finish.
    while let Some((id, bytes)) = s.next_incoming() {
        configuration::Clientbound::decode(id, &bytes).unwrap();
    }
    assert_eq!(s.reading(), State::Play);
    let mut packets = Vec::new();
    for (id, bytes) in source {
        if let Some((id, payload)) = s.clientbound(id, bytes).unwrap() {
            packets.push(play::Clientbound::decode(id, &payload).unwrap());
        }
        while let Some((id, payload)) = s.next_incoming() {
            packets.push(play::Clientbound::decode(id, &payload).unwrap());
        }
    }
    packets
}

#[test]
fn pre_flattening_stats_use_the_correct_registry_and_skip_unknowns() {
    for p in [4, 47, 107, 340, 393, 401, 477, 735, 755, 763] {
        let mut b = Bridge::new(p).unwrap();
        let mut w = Writer::new();
        w.varint(4);
        if p < 393 {
            for (key, n) in [
                ("stat.jump", 2),
                ("stat.mineBlock.minecraft.stone", 11),
                ("stat.useItem.minecraft.diamond_sword", 5),
                ("achievement.openInventory", 1),
            ] {
                w.string(key);
                w.varint(n);
            }
        } else {
            let sword = (0..b.profile.items.1 as i32)
                .find(|&id| {
                    b.profile.items.get(id)
                        == number(
                            super::super::v1_20_2_ids::OLD_ITEM_NAMES,
                            "minecraft:diamond_sword",
                        )
                })
                .unwrap();
            let jump = if p < 735 {
                19
            } else if p < 755 {
                20
            } else {
                21
            };
            for (ty, id, n) in [(8, jump, 2), (0, 1, 11), (2, sword, 5), (99, 3333, 1)] {
                w.varint(ty);
                w.varint(id);
                w.varint(n);
            }
        }
        let packets = b.receive_play("statistics", w.data).unwrap();
        let mut r = Reader::new(&packets[0].1);
        assert_eq!(r.varint().unwrap(), 3);
        assert_eq!(
            [
                r.varint().unwrap(),
                r.varint().unwrap(),
                r.varint().unwrap()
            ],
            [8, 21, 2]
        );
        let out = pinned(packets);
        let [play::Clientbound::AwardStats(s)] = out.as_slice() else {
            panic!("statistics {p}")
        };
        assert_eq!(s.stats.iter().map(|v| v.2).collect::<Vec<_>>(), [2, 11, 5]);
    }
}

#[test]
fn held_map_preserves_independent_columns_markers_and_scale() {
    let mut b = Bridge::new(4).unwrap();
    let mut update = |data: &[u8]| {
        let mut w = Writer::new();
        w.varint(43);
        w.i16(data.len() as i16);
        w.bytes(data);
        let out = pinned(b.receive_play("map", w.data)?);
        let play::Clientbound::MapItemData(m) = out.into_iter().next().unwrap() else {
            panic!("map")
        };
        Ok::<_, Error>(m)
    };
    assert_eq!(update(&[2, 3]).unwrap().scale, 3);
    let m = update(&[1, 0x13, 10, 20]).unwrap();
    let icons = m.decorations.unwrap();
    assert_eq!((icons[0].rot, icons[0].x, icons[0].y), (3, 10, 20));
    assert!(m.patch.is_none());
    let m = update(&[0, 7, 16, 255, 127, 0]).unwrap();
    assert_eq!((m.map_id, m.scale, m.decorations.is_none()), (43, 3, true));
    let patch = m.patch.unwrap();
    assert_eq!(
        (patch.start_x, patch.start_y, patch.width, patch.height),
        (7, 16, 1, 3)
    );
    assert_eq!(patch.colors, [255, 127, 0]);
    assert!(update(&[0, 0, 127, 1, 2]).is_err());
    for p in [47, 107, 393, 477, 755, 763] {
        let mut b = Bridge::new(p).unwrap();
        let mut w = Writer::new();
        w.varint(3);
        w.i8(1);
        if (107..755).contains(&p) {
            w.bool(true);
        }
        if p >= 477 {
            w.bool(true);
        }
        if p >= 755 {
            w.bool(true);
        }
        w.varint(1);
        if p < 393 {
            w.bytes(&[0x23, 10, 20]);
        } else {
            w.varint(2);
            w.bytes(&[10, 20, 3]);
            w.bool(true);
            w.string(r#"{"text":"marker"}"#);
        }
        w.bytes(&[1, 1, 0, 0]);
        w.byte_array(&[19]);
        let packets = pinned(b.receive_play("map", w.data).unwrap());
        let [play::Clientbound::MapItemData(m)] = packets.as_slice() else {
            panic!("map {p}")
        };
        assert_eq!(m.locked, p >= 477);
        assert_eq!(m.patch.as_ref().unwrap().colors, [19]);
        assert_eq!(m.decorations.as_ref().unwrap()[0].name.is_some(), p >= 393);
    }
}

#[test]
fn separate_painting_and_thunderbolt_spawns_and_bed_pose_are_play_packets() {
    for p in [4, 5, 47, 107, 340, 393, 404, 477, 578, 735, 758] {
        let mut b = Bridge::new(p).unwrap();
        let mut painting = Writer::new();
        painting.varint(79);
        if p >= 107 {
            painting.uuid(77);
        }
        if p < 393 {
            painting.string("DonkeyKong");
        } else {
            painting.varint(25);
        }
        if p < 47 {
            painting.i32(-13);
            painting.i32(65);
            painting.i32(3);
            painting.i32(0);
        } else {
            painting.i64(if p < 477 {
                (-13_i64 << 38) | (65 << 26) | 3
            } else {
                crate::buf::pack_block_pos([-13, 65, 3])
            });
            painting.u8(0);
        }
        let packets = b
            .receive_play("spawn_entity_painting", painting.data)
            .unwrap();
        assert_eq!(packets[1].1, [79, 8, 24, 29, 255]);
        let out = pinned(packets);
        let [
            play::Clientbound::AddEntity(e),
            play::Clientbound::SetEntityData(meta),
        ] = out.as_slice()
        else {
            panic!("painting {p}")
        };
        assert_eq!(e.position, [-13., 65., 3.]);
        assert_eq!((e.id, meta.id), (79, 79));
        if p < 735 {
            let mut w = Writer::new();
            w.varint(5);
            w.u8(1);
            for i in [-10, 12, 17] {
                if p < 107 {
                    w.i32(i * 32);
                } else {
                    w.f64(f64::from(i));
                }
            }
            let out = pinned(b.receive_play("spawn_entity_weather", w.data).unwrap());
            let [play::Clientbound::AddEntity(e)] = out.as_slice() else {
                panic!("lightning")
            };
            assert_eq!(e.position, [-10., 12., 17.]);
        }
        if p < 477 {
            let mut w = Writer::new();
            if p < 47 {
                w.i32(18);
                w.i32(2);
                w.u8(67);
                w.i32(-9);
            } else {
                w.varint(18);
                w.i64((2_i64 << 38) | (67 << 26) | 0x3fffff7);
            }
            let out = pinned(b.receive_play("bed", w.data).unwrap());
            assert!(matches!(
                out.as_slice(),
                [play::Clientbound::SetEntityData(_)]
            ));
            let out = pinned(b.receive_play("animation", vec![18, 2]).unwrap());
            assert!(matches!(
                out.as_slice(),
                [_, play::Clientbound::SetEntityData(_)]
            ));
        }
    }
}

// Exercise the complete two-stage receive path. Calling Bridge::join alone
// misses collisions between intermediate and pinned configuration IDs.
fn configuring(p: i32) -> Session {
    let s = session(p);
    let mut ok = Writer::new();
    if p < 735 {
        ok.string("01234567-89ab-cdef-0123-456789abcdef");
    } else {
        ok.uuid(42);
    }
    ok.string("Fixture");
    if p >= 759 {
        ok.varint(0);
    }
    let (id, data) = s.clientbound(2, ok.data).unwrap().unwrap();
    assert!(matches!(
        login::Clientbound::decode(id, &data).unwrap(),
        login::Clientbound::LoginFinished(_)
    ));
    assert!(
        s.serverbound(&login::Serverbound::LoginAcknowledged(Empty).encode())
            .unwrap()
            .is_none()
    );
    assert_eq!(
        (s.reading(), s.writing()),
        (State::Configuration, State::Configuration)
    );
    s
}

fn named(w: &mut Writer, tag: Tag) {
    use horizon_core::nbt::{Limits, NamedTag, write_named_into};
    write_named_into(
        &NamedTag {
            name: "".into(),
            tag,
        },
        Limits::network(),
        &mut w.data,
    )
    .unwrap();
}

fn dimension(height: i32) -> Tag {
    Tag::compound([
        ("height", Tag::Int(height)),
        ("min_y", Tag::Int(-64)),
        ("effects", Tag::String("minecraft:overworld".into())),
        ("has_skylight", Tag::Byte(1)),
    ])
}

fn join_game(p: i32, height: i32, biome: i32) -> Vec<u8> {
    let mut w = Writer::new();
    w.i32(12);
    if p >= 751 {
        w.bool(false);
    }
    w.u8(1);
    if p >= 735 {
        w.i8(-1);
        w.varint(1);
        w.string("minecraft:overworld");
        let entry = |id, key: &str, data| {
            Tag::compound([
                ("id", Tag::Int(id)),
                ("name", Tag::String(key.into())),
                ("element", data),
            ])
        };
        let registry = |key: &str, entries| {
            Tag::compound([
                ("type", Tag::String(key.into())),
                ("value", Tag::List(entries)),
            ])
        };
        let dims = "minecraft:dimension_type";
        let biomes = "minecraft:worldgen/biome";
        let mut types = vec![entry(0, "minecraft:overworld", dimension(256))];
        if p >= 755 {
            types.push(entry(1, "test:tall", dimension(height)));
        }
        named(
            &mut w,
            Tag::compound([
                (dims, registry(dims, types)),
                (
                    biomes,
                    registry(
                        biomes,
                        vec![entry(
                            biome,
                            "test:grove",
                            Tag::Compound(Default::default()),
                        )],
                    ),
                ),
            ]),
        );
        if (751..759).contains(&p) {
            named(&mut w, dimension(if p >= 755 { height } else { 256 }));
        } else {
            w.string(if p >= 759 {
                "test:tall"
            } else {
                "minecraft:overworld"
            });
        }
        w.string("minecraft:overworld");
    } else if p < 108 {
        w.u8(0);
    } else {
        w.i32(0);
    }
    if p < 477 {
        w.u8(1);
    }
    if p >= 573 {
        w.i64(10);
    }
    w.u8(8); // also a one-byte VarInt
    if p < 735 {
        w.string("default");
    }
    if p >= 477 {
        w.varint(8);
    }
    if p >= 757 {
        w.varint(6);
    }
    if p >= 47 {
        w.bool(false);
    }
    if p >= 573 {
        w.bool(true);
    }
    if p >= 735 {
        w.bool(false);
        w.bool(false);
    }
    if p >= 759 {
        w.bool(false);
    }
    if p >= 763 {
        w.varint(0);
    }
    w.data
}

fn receive(s: &Session, id: i32, data: Vec<u8>) -> Packets {
    let mut packets: Packets = s.clientbound(id, data).unwrap().into_iter().collect();
    while let Some(packet) = s.next_incoming() {
        packets.push(packet);
    }
    packets
}

fn finish_join(s: &Session, packets: Packets) -> crate::registry::Dynamic {
    let mut registry = crate::registry::Dynamic::default();
    let mut finished = false;
    let mut joined = false;
    for (id, data) in packets {
        if !finished {
            match configuration::Clientbound::decode(id, &data).unwrap() {
                configuration::Clientbound::RegistryData(packet) => {
                    registry.try_add(packet).unwrap()
                }
                configuration::Clientbound::FinishConfiguration(_) => {
                    assert!(registry.len("minecraft:dimension_type") > 0);
                    assert!(registry.len("minecraft:worldgen/biome") > 0);
                    assert_eq!(s.writing(), State::Configuration);
                    s.serverbound(&configuration::Serverbound::FinishConfiguration(Empty).encode())
                        .unwrap();
                    finished = true;
                }
                _ => panic!("unexpected configuration id {id}"),
            }
        } else {
            let packet = play::Clientbound::decode(id, &data).unwrap();
            if !joined {
                let play::Clientbound::Login(login) = packet else {
                    panic!("missing join")
                };
                assert_eq!(login.player_id, 12);
                if s.wire_protocol() >= 755 {
                    assert_eq!(login.spawn.dimension_type, 1);
                }
                joined = true;
            }
        }
    }
    assert!(finished && joined);
    assert_eq!((s.reading(), s.writing()), (State::Play, State::Play));
    registry
}

#[test]
fn all_legacy_sessions_finish_configuration_before_play() {
    for (p, _) in versions().filter(|v| v.0 < 764) {
        let s = configuring(p);
        let id = number(profile(p).unwrap().incoming, "login").unwrap();
        let packets = receive(&s, id, join_game(p, 384, 0));
        finish_join(&s, packets);
    }
}

#[test]
fn proxy_758_prejoin_queue_and_changed_registry_on_second_join() {
    let s = configuring(758);
    let id = |name| number(profile(758).unwrap().incoming, name).unwrap();
    let settings =
        configuration::Serverbound::ClientInformation(configuration::ClientInformation::new(8))
            .encode();
    assert!(s.serverbound(&settings).unwrap().is_none());
    let heartbeat = 1234i64.to_be_bytes();
    assert_eq!(
        receive(&s, id("keep_alive"), heartbeat.to_vec()),
        [(cfg::KEEP_ALIVE, heartbeat.to_vec())]
    );
    let pong = s
        .serverbound(&body(cfg_out::KEEP_ALIVE, &heartbeat))
        .unwrap()
        .unwrap();
    assert_eq!(
        pong,
        body(
            number(profile(758).unwrap().outgoing, "keep_alive").unwrap(),
            &heartbeat
        )
    );
    assert!(receive(&s, id("difficulty"), vec![2, 0]).is_empty());
    let packets = receive(&s, 0x26, join_game(758, 384, 173));
    assert_eq!(
        packets.last().unwrap().0,
        crate::ids::play::clientbound::CHANGE_DIFFICULTY
    );
    let registry = finish_join(&s, packets);
    assert_eq!(
        registry.name("minecraft:worldgen/biome", 173),
        Some("test:grove")
    );
    assert_eq!(registry.dimension(1).sections(), 24);
    let same = receive(&s, 0x26, join_game(758, 384, 173));
    assert_eq!(same.len(), 1);
    assert_eq!(same[0].0, crate::ids::play::clientbound::LOGIN);
    let mut next = receive(&s, 0x26, join_game(758, 320, 0));
    assert_eq!(
        next.remove(0).0,
        crate::ids::play::clientbound::START_CONFIGURATION
    );
    assert!(
        s.serverbound(&S::ConfigurationAcknowledged(Empty).encode())
            .unwrap()
            .is_none()
    );
    let registry = finish_join(&s, next);
    assert_eq!(registry.dimension(1).sections(), 20);
    assert_eq!(registry.len("minecraft:worldgen/biome"), 1);
}

#[test]
fn invalid_758_registry_reports_intermediate_phase_and_id_without_payload() {
    for id in [-1, 65535, i32::MAX] {
        let s = configuring(758);
        let e = s.clientbound(0x26, join_game(758, 384, id)).unwrap_err();
        assert!(
            e.0.contains("758 Configuration decode 0x26")
                && e.0.contains("764 Configuration registry_data 0x05"),
            "{}",
            e.0
        );
        assert!(!e.0.contains("grove"));
        assert!(s.next_incoming().is_none());
    }
}

#[test]
fn pre_join_configuration_channels_and_tags_keep_their_ids() {
    let s = configuring(763);
    let id = |name| number(profile(763).unwrap().incoming, name).unwrap();
    let mut brand = Writer::new();
    brand.string("minecraft:brand");
    brand.string("Fixture");
    for (name, pinned, data) in [
        ("feature_flags", cfg::UPDATE_ENABLED_FEATURES, vec![0]),
        ("tags", cfg::UPDATE_TAGS, vec![0]),
        ("custom_payload", cfg::CUSTOM_PAYLOAD, brand.data),
        ("ping", cfg::PING, vec![0, 0, 0, 7]),
    ] {
        let packets = receive(&s, id(name), data);
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].0, pinned);
        configuration::Clientbound::decode(pinned, &packets[0].1).unwrap();
        assert_eq!(s.reading(), State::Configuration);
    }
    let mut b = Bridge::new(756).unwrap();
    b.join(&join_game(756, 384, 42), true).unwrap();
    let mut tags = Writer::new();
    tags.varint(1);
    tags.string("minecraft:worldgen/biome");
    tags.varint(1);
    tags.string("test:spawn");
    tags.bytes(&[2, 42, 11]);
    let mapped = b.tags(&mut Reader::new(&tags.data)).unwrap();
    let configuration::Clientbound::UpdateTags(tags) =
        configuration::Clientbound::decode(cfg::UPDATE_TAGS, &mapped).unwrap()
    else {
        panic!()
    };
    assert_eq!(tags.registries[0].tags[0].ids, [0]);
}

#[test]
fn command_and_structure_edits_reach_the_selected_server() {
    let pos = [-75, 38, 1234];
    for p in [393, 404, 477, 735, 758, 763] {
        let s = playing(p);
        let table = profile(p).unwrap().outgoing;
        let name = |r: &mut Reader<'_>| by_id(table, r.varint().unwrap()).unwrap();
        let command = wire(
            &s,
            S::SetCommandBlock(play::SetCommandBlock {
                pos,
                command: "say ok".into(),
                mode: 1,
                flags: 5,
            }),
        );
        let mut r = Reader::new(&command[0]);
        assert_eq!(name(&mut r), "update_command_block");
        assert_eq!(super::play::read_pos(p, &mut r).unwrap(), pos);
        assert_eq!(r.string(64).unwrap(), "say ok");
        assert_eq!(r.rest(), [1, 5]);
        let minecart = wire(
            &s,
            S::SetCommandMinecart(play::SetCommandMinecart {
                entity: 412,
                command: "say ok".into(),
                track_output: true,
            }),
        );
        let mut r = Reader::new(&minecart[0]);
        assert_eq!(name(&mut r), "update_command_block_minecart");
        assert_eq!(r.varint().unwrap(), 412);
        let structure = wire(
            &s,
            S::SetStructureBlock(play::SetStructureBlock {
                pos,
                update_type: 0,
                mode: 0,
                name: "test:house".into(),
                offset: [0; 3],
                size: [4; 3],
                mirror: 0,
                rotation: 0,
                data: String::new(),
                ignore_entities: true,
                strict: true,
                show_air: false,
                show_bounding_box: true,
                integrity: 1.,
                seed: 5,
            }),
        );
        let mut r = Reader::new(&structure[0]);
        assert_eq!(name(&mut r), "update_structure_block");
        assert_eq!(super::play::read_pos(p, &mut r).unwrap(), pos);
        assert_eq!(r.rest().last(), Some(&5));
        let generate = wire(
            &s,
            S::JigsawGenerate(play::JigsawGenerate {
                pos,
                levels: 2,
                keep_jigsaws: true,
            }),
        );
        let jigsaw = wire(
            &s,
            S::SetJigsawBlock(play::SetJigsawBlock {
                pos,
                name: "test:a".into(),
                target: "test:b".into(),
                pool: "test:c".into(),
                final_state: "minecraft:air".into(),
                joint: "aligned".into(),
                selection_priority: 3,
                placement_priority: 2,
            }),
        );
        if p < 735 {
            assert!(generate.is_empty() && jigsaw.is_empty());
        } else {
            assert_eq!(name(&mut Reader::new(&generate[0])), "generate_structure");
            let mut r = Reader::new(&jigsaw[0]);
            assert_eq!(name(&mut r), "update_jigsaw_block");
            assert_eq!(super::play::read_pos(p, &mut r).unwrap(), pos);
            for _ in 0..5 {
                r.string(64).unwrap();
            }
            assert_eq!(r.remaining(), 0);
        }
    }
}
