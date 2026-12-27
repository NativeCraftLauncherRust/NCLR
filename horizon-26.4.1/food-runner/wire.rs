#[path = "../pack_login.rs"]
mod pack_login;
#[path = "../shared-core/peer_protocol.rs"]
mod peer_protocol;
use horizon_protocol::{
    PROTOCOL_VERSION,
    connection::Connection,
    packets::{Empty, configuration as cfg, handshake, login, play},
};
use std::{
    net::{TcpListener, TcpStream},
    time::Duration,
};

pub fn roundtrip(selected: i32, expected: i32, aliases: bool) {
    let (active, game) = crate::baseline_rules::game_identity();
    assert_eq!(active, selected);
    assert_eq!(game, if selected == 777 { "26.3" } else { "26.4.1" });
    let other = if selected == 777 { 779 } else { 777 };
    assert!(peer_protocol::native_connection(active, 779, true));
    assert!(!peer_protocol::native_connection(active, other, false));
    assert!(peer_protocol::client_adapter(active, other, false).is_none());
    assert_eq!(peer_protocol::shown(active, other, false), active);
    assert_eq!(peer_protocol::shown(active, 777, true), 777);
    assert_eq!(peer_protocol::shown(active, 779, true), active);
    assert!(peer_protocol::client_adapter(active, 765, true).is_none());
    for compressed in [false, true] {
        connection(selected, expected, compressed, aliases, false);
        connection(selected, expected, compressed, aliases, true);
    }
    println!(
        "PASS TCP independent and hosted pack {expected} known_core={:?} login/registry(aliases={aliases})/play with and without compression", crate::baseline_rules::negotiated_core()
    );
}

fn connection(selected: i32, expected: i32, compressed: bool, aliases: bool, hosted: bool) {
    assert_eq!(PROTOCOL_VERSION, 779);
    assert_eq!(selected, expected);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let connect = |s: TcpStream| {
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        s.set_write_timeout(Some(Duration::from_secs(3))).unwrap();
        Connection::from_stream(s).unwrap()
    };
    let mut client = connect(TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap());
    let mut peer = connect(listener.accept().unwrap().0);
    client.adapt_protocol(selected).unwrap();
    client
        .send(
            &handshake::Serverbound::Intention(handshake::Intention {
                protocol: PROTOCOL_VERSION,
                host: "127.0.0.1".into(),
                port: addr.port(),
                intent: handshake::LOGIN,
            })
            .encode(),
        )
        .unwrap();
    let (id, bytes) = peer.recv().unwrap();
    let hello = handshake::decode_intention(id, &bytes, 255).unwrap();
    assert_eq!((hello.protocol, hello.intent), (expected, handshake::LOGIN));

    if hosted {
        if let Some(adapter) = peer_protocol::client_adapter(selected, hello.protocol, false) {
            peer.serve_older(adapter);
        } else {
            assert!(peer_protocol::native_connection(selected, hello.protocol, peer.is_memory()));
        }
        assert_eq!(peer.session_protocol(), selected);
    }
    let name = "PackProbe";
    client
        .send(
            &login::Serverbound::Hello(login::ServerHello {
                name: name.into(),
                uuid: 42,
            })
            .encode(),
        )
        .unwrap();
    let (id, bytes) = peer.recv().unwrap();
    let login::Serverbound::Hello(user) = login::Serverbound::decode(id, &bytes).unwrap() else {
        panic!()
    };
    assert_eq!((user.name.as_str(), user.uuid), (name, 42));
    let mut pending = None;
    if compressed {
        peer.send(&[3, 1]).unwrap();
        let (id, bytes) = client.recv().unwrap();
        assert_eq!(id, 3);
        if client.older_server().is_some_and(|v| !v.is_pinned_layout()) {
            let threshold = horizon_protocol::buf::Reader::new(&bytes).varint().unwrap();
            client.set_compression(threshold);
            peer.set_compression(1);
        } else {
            let login::Clientbound::SetupCompression(p) =
                login::Clientbound::decode(id, &bytes).unwrap()
            else {
                panic!()
            };
            pending = Some(p.threshold);
        }
    }
    let options = if compressed {
        horizon_protocol::crypto::OPTION_COMPRESSION
    } else {
        0
    };
    // Independent peer layout. 777 has a session UUID but no options byte.
    let mut finish = vec![2];
    finish.extend(42u128.to_be_bytes());
    finish.push(name.len() as u8);
    finish.extend(name.as_bytes());
    finish.push(0);
    finish.extend(123u128.to_be_bytes());
    if hosted || expected == 779 {
        finish.push(options);
    }
    peer.send(&finish).unwrap();
    let (id, bytes) = client.recv().unwrap();
    assert_eq!(id, 2);
    if client.older_server().is_some_and(|v| !v.is_pinned_layout()) {
        assert_eq!(expected, 777);
        let (profile, session) = pack_login::legacy_finished(&bytes).unwrap();
        assert_eq!((profile.name.as_str(), session), (name, 123));
        assert!(pack_login::legacy_finished(&bytes[..bytes.len() - 1]).is_err());
        let mut extra = bytes;
        extra.push(0);
        assert!(pack_login::legacy_finished(&extra).is_err());
        client
            .send(&login::Serverbound::LoginAcknowledged(Empty).encode())
            .unwrap();
    } else {
        assert_eq!(expected, 779);
        let login::Clientbound::LoginFinished(user) =
            login::Clientbound::decode(id, &bytes).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            (user.profile.name.as_str(), user.session, user.options),
            (name, 123, options)
        );
        horizon_protocol::login_client::apply_connection_options(
            &mut client,
            user.options,
            pending,
            None,
            &login::Serverbound::LoginAcknowledged(Empty).encode(),
        )
        .unwrap();
    }
    assert_eq!(peer.recv().unwrap(), (3, vec![]));
    if compressed && expected == 779 {
        peer.set_compression(1);
    }
    known_packs(&mut peer, &mut client, expected, hosted);
    registry(&mut peer, &mut client, expected, aliases);
    peer.send(&[3]).unwrap();
    let (id, bytes) = client.recv().unwrap();
    assert!(matches!(
        cfg::Clientbound::decode(id, &bytes).unwrap(),
        cfg::Clientbound::FinishConfiguration(_)
    ));
    client
        .send(&cfg::Serverbound::FinishConfiguration(Empty).encode())
        .unwrap();
    assert_eq!(peer.recv().unwrap(), (3, vec![]));

    let nonce = -0x102030405060708i64;
    let mut packet = vec![if !hosted && expected == 777 { 45 } else { 46 }];
    packet.extend(nonce.to_be_bytes());
    peer.send(&packet).unwrap();
    let (id, bytes) = client.recv().unwrap();
    assert_eq!(id, 46);
    let play::Clientbound::KeepAlive(p) = play::Clientbound::decode(id, &bytes).unwrap() else {
        panic!()
    };
    assert_eq!(p.id, nonce);
    client
        .send(&play::Serverbound::KeepAlive(p).encode())
        .unwrap();
    assert_eq!(peer.recv().unwrap(), (28, nonce.to_be_bytes().to_vec()));
}

#[path = "../shared-core/registry_install.rs"]
mod registry_install;

fn known_packs(peer: &mut Connection, client: &mut Connection, wire: i32, hosted: bool) {
    let game = crate::baseline_rules::game_identity().1;
    let negotiated = crate::baseline_rules::negotiated_core();
    let server = if hosted || wire == 779 { "26.4.1" } else { "26.3" };
    let pack = |namespace: &str, id: &str, version: &str| cfg::KnownPack {
        namespace: namespace.into(), id: id.into(), version: version.into(),
    };
    let core = pack("minecraft", "core", server);
    let mut offers = vec![pack("mod", "core", game), pack("minecraft", "other", game),
                          pack("minecraft", "core", "26.2")];
    if !hosted {
        offers.push(pack("minecraft", "core", if wire == 777 { "26.4.1" } else { "26.3" }));
    }
    assert!(registry_install::known_core(offers.clone(), game).is_empty());
    if hosted {
        // A shared 779 host may not promise native resources to a 777 client.
        offers = if crate::baseline_rules::offer_core(server) { vec![core.clone()] } else { Vec::new() };
    } else {
        offers.extend([core.clone(), core.clone()]);
    }
    peer.send(&cfg::Clientbound::SelectKnownPacks(cfg::SelectKnownPacks { packs: offers }).encode()).unwrap();
    let (id, bytes) = client.recv().unwrap();
    let cfg::Clientbound::SelectKnownPacks(request) = cfg::Clientbound::decode(id, &bytes).unwrap()
        else { panic!("missing core offer") };
    let packs = match negotiated {
        Some(name) => registry_install::known_core(request.packs, name),
        None => Vec::new(),
    };
    let elide = negotiated.is_some() && (!hosted || wire == 779);
    assert_eq!(packs, if elide { vec![pack("minecraft", "core", game)] } else { Vec::new() });
    client.send(&cfg::Serverbound::SelectKnownPacks(cfg::SelectKnownPacks { packs }).encode()).unwrap();
    let (id, bytes) = peer.recv().unwrap();
    assert_eq!(id, 7);
    assert_eq!(cfg::Serverbound::decode(id, &bytes).unwrap(),
        cfg::Serverbound::SelectKnownPacks(cfg::SelectKnownPacks { packs: if elide { vec![core] } else { Vec::new() } }));
}

fn registry(peer: &mut Connection, client: &mut Connection, expected: i32, aliases: bool) {
    use horizon_protocol::registry::Dynamic;
    let key = "minecraft:worldgen/biome";
    let wire = client.writer.wire_protocol();
    assert_eq!(wire, expected);
    let target = format!("test:v{wire}");
    let mut registries = Dynamic::default();
    let mut receive = |second: &str| {
        // Independent 777/779 RegistryData layout with opaque string NBT.
        let mut packet = vec![7, key.len() as u8];
        packet.extend(key.as_bytes());
        packet.push(2);
        for (name, value) in [("test:old", b'A'), (second, b'B')] {
            packet.push(name.len() as u8);
            packet.extend(name.as_bytes());
            packet.extend([1, 8, 0, 1, value]);
        }
        peer.send(&packet).unwrap();
        let (id, bytes) = client.recv().unwrap();
        let cfg::Clientbound::RegistryData(data) = cfg::Clientbound::decode(id, &bytes).unwrap()
        else {
            panic!()
        };
        data
    };
    let map = |wire, r: &mut cfg::RegistryData| {
        crate::baseline_rules::apply_registry_aliases(
            wire,
            &r.registry,
            &mut r.entries,
            |e| &e.id,
            |e, id| e.id = id,
        )
    };
    let first = if aliases { target.as_str() } else { "test:old" };
    registry_install::install(&mut registries, receive("mod:other"), wire, map, |r| {
        assert_eq!(r.entries[0].id, first);
    })
    .unwrap();
    if aliases {
        let result =
            registry_install::install(&mut registries, receive(&target), wire, map, |_| {
                panic!("prepared conflicting entries")
            });
        assert!(matches!(result, Err(registry_install::Failure::Alias(_))));
    }
    assert_eq!(registries.len(key), 2);
    for (index, id, payload) in [(0, first, "A"), (1, "mod:other", "B")] {
        assert_eq!(registries.id(key, id), Some(index));
        assert_eq!(registries.name(key, index), Some(id));
        assert_eq!(
            registries.entry_json(key, index),
            Some(serde_json::json!(payload))
        );
    }
}
