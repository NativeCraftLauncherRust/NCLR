#[path = "../pack_login.rs"]
mod pack_login;
use horizon_protocol::{
    PROTOCOL_VERSION,
    connection::Connection,
    packets::{Empty, configuration as cfg, handshake, login, play},
};
use std::{
    net::{TcpListener, TcpStream},
    time::Duration,
};

pub fn roundtrip(selected: i32, expected: i32) {
    for compressed in [false, true] {
        connection(selected, expected, compressed);
    }
    println!("PASS TCP pack {expected} login/configuration/play with and without compression");
}

fn connection(selected: i32, expected: i32, compressed: bool) {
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
    if expected == 779 {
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
    let mut packet = vec![if expected == 777 { 45 } else { 46 }];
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
