use super::*;
// The native voice bridge owns one process-wide session.
static SESSION_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[test]
fn udp_session() {
    run_udp_session(false);
}

#[test]
fn numeric_voice_host_overrides_only_port() {
    run_udp_session(true);
}

fn run_udp_session(mapped: bool) {
    let _guard = SESSION_TEST.lock().unwrap();
    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    sock.set_read_timeout(Some(Duration::from_millis(700)))
        .unwrap();
    let key = [1; 16];
    let user = [2; 16];
    let mut secret = key.to_vec();
    let actual = sock.local_addr().unwrap().port();
    let port = if mapped {
        actual.saturating_sub(1).max(1)
    } else {
        actual
    };
    secret.extend(i32::from(port).to_be_bytes());
    secret.extend(user);
    secret.push(0);
    secret.extend(1024i32.to_be_bytes());
    secret.extend(48f64.to_be_bytes());
    secret.extend(1000i32.to_be_bytes());
    let target = if mapped {
        actual.to_string()
    } else {
        String::new()
    };
    secret.extend([1, target.len() as u8]);
    secret.extend(target.as_bytes());
    secret.push(0);
    join(23, "127.0.0.1".into(), u128::from_be_bytes(user));
    command(&[1, 1, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(request(23).unwrap(), REQUEST);
    assert!(request(23).is_none());
    // Full state arrives in the Minecraft channel before UDP is ready.
    let mut states = 1i32.to_be_bytes().to_vec();
    states.extend([0, 1]);
    states.extend(42u128.to_be_bytes());
    states.extend(b"\x03Ada\x00");
    receive_metadata(23, "voicechat:states", &states);
    let mut tags = NameTags::default();
    tags.refresh();
    assert_eq!(tags.icon(42), None);
    accept(23, &secret);
    let c = Aes128Gcm::new_from_slice(&key).unwrap();
    let recv = || {
        let mut b = [0; 2100];
        let (n, addr) = sock.recv_from(&mut b).unwrap();
        assert_eq!(&b[1..17], &user);
        let mut p = vec![b[0]];
        p.extend(&b[17..n]);
        (open(&c, &p).unwrap(), addr)
    };
    let (auth, addr) = recv();
    assert_eq!(auth, [&[5][..], &user, &key].concat());
    let send = |p: &[u8]| sock.send_to(&seal(&c, &[], p).unwrap(), addr).unwrap();
    send(&[6]);
    assert_eq!(recv().0, [9]);
    send(&[10]);
    send(&[8]);
    assert_eq!(recv().0, [8]);
    assert_eq!(read(), [1, 2, 2]);
    tags.refresh();
    assert_eq!(tags.icon(42), Some(NameIcon::Disconnected));
    receive_metadata(22, "voicechat:remove_state", &42u128.to_be_bytes());
    tags.refresh();
    assert_eq!(tags.icon(42), Some(NameIcon::Disconnected));
    // A real encoded frame, including the whisper bit and category flag.
    let mut enc = OpusEncoder::new(48000, 1, Application::Voip).unwrap();
    let mut raw = [0u8; 1275];
    let n = enc.encode(&[0.05; 960], 960, &mut raw).unwrap();
    let mut mixer = Mixer::default();
    for (i, flags) in [3, 2].into_iter().enumerate() {
        let mut p = vec![0; 16];
        p.extend(42u128.to_be_bytes());
        put(&mut p, &raw[..n]);
        p.extend((i as i64).to_be_bytes());
        p.extend(48f32.to_be_bytes());
        p.extend([flags, 1, b'x']);
        mixer.push(&p, 2).unwrap();
    }
    for icon in [NameIcon::Whisper, NameIcon::Speaker] {
        mixer.mix();
        tags.refresh();
        assert_eq!(tags.icon(42), Some(icon));
    }
    // Custom input requires native consent even with an authenticated SVC socket.
    command(&[1, 1, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    pcm_write(&[1, 1]);
    let pending = pcm_read();
    assert_eq!(&pending[..3], &[1, 1, 0]);
    let generation = u64::from_le_bytes(pending[3..].try_into().unwrap());
    let mut samples = vec![1, 3];
    samples.extend(generation.to_le_bytes());
    for idx in 0..960 {
        let v = (5000.0 * (idx as f32 * 0.06).sin()) as i16;
        samples.extend(v.to_le_bytes());
    }
    pcm_write(&samples); // pre-consent: ignored
    assert_eq!(pcm_read()[2], 0);
    svc_pcm_confirmed(super::super::control::current_token(), generation, true);
    assert_eq!(&pcm_read()[..3], &[1, 2, 6]);
    pcm_write(&samples);
    let voice = recv().0;
    assert_eq!(voice[0], 1); // ordinary microphone packet, not a new server channel
    let mut body = &voice[1..];
    let encoded = array(&mut body).unwrap();
    assert!(!encoded.is_empty());
    assert_eq!(body.len(), 9);
    assert_eq!(body[8], 0); // normal distance, not whisper
    let mut decoded = [0.0; 960];
    let mut decoder = OpusDecoder::new(48000, 1).unwrap();
    assert_eq!(decoder.decode(encoded, 960, &mut decoded).unwrap(), 960);
    assert!(decoded.iter().any(|v| v.abs() > 0.01));
    assert_eq!(recv().0[1], 0); // end of speech on underrun
    pcm_write(&[1, 2]);
    assert_eq!(pcm_read()[1], 0);
    pcm_write(&samples); // old-generation data cannot restart the source
    assert_eq!(pcm_read()[2], 0);
    assert!(settings_read().windows(3).any(|name| name == b"Ada"));
    receive_metadata(23, "voicechat:remove_state", &42u128.to_be_bytes());
    tags.refresh();
    assert_eq!(tags.icon(42), None);
    receive_metadata(23, "voicechat:state", &states[4..]);
    tags.refresh();
    assert_eq!(tags.icon(42), Some(NameIcon::Disconnected));
    // Command 3 holds uplink without dropping the session or speaking mode.
    let active = super::super::control::current_token();
    command(&[1, 3, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(read(), [1, 2, 2]);
    assert!(!fresh(active));
    assert_eq!(alive(active), Some(false));
    command(&[1, 2, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert!(fresh(active));
    assert_eq!(alive(active), Some(true));
    command(&[1, 1, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert!(fresh(active));
    assert_eq!(alive(active), Some(false));
    assert_eq!(read(), [1, 2, 2]);
    // Game ticks may pause while iOS opens the microphone. The server
    // still sees keep-alives from the same authenticated UDP port.
    command(&[1, 2, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    let token = super::super::control::current_token();
    assert!(fresh(token));
    std::thread::sleep(Duration::from_millis(1250));
    assert!(!fresh(token));
    assert_eq!(alive(token), Some(false));
    assert_eq!(
        read(),
        [1, 2, 2],
        "microphone startup discarded the session"
    );
    send(&[8]);
    assert_eq!(recv(), (vec![8], addr));
    command(&[1, 1, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert!(request(23).is_none());
    let mut ping = [0u8; 25];
    ping[0] = 7;
    send(&ping);
    assert_eq!(recv().0, ping);
    assert_eq!(outgoing(23).unwrap().1, [0]);
    receive_group(23, "voicechat:remove_group", &[4; 16]);
    assert_eq!(group_read().len(), 17);
    group_write(b"\x01\x08NCLR1024\0\0\0");
    assert_eq!(outgoing(23).unwrap().0, "voicechat:create_group");
    group_write(&[3]);
    assert_eq!(outgoing(23).unwrap().0, "voicechat:leave_group");
    command(&[1, 0, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(read(), [1, 0, 2]);
    tags.refresh();
    assert_eq!(tags.icon(42), None);
    command(&[1, 1, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert!(request(23).is_none());
    // The real server looks up an existing peer by UUID and replies to
    // its first socket address, not the source of the new authentication.
    assert_eq!(recv(), (auth.clone(), addr));
    send(&[6]);
    assert_eq!(recv(), (vec![9], addr));
    send(&[10]);
    send(&[8]);
    assert_eq!(recv(), (vec![8], addr));
    assert_eq!(read(), [1, 2, 2]);
    tags.refresh();
    assert_eq!(tags.icon(42), Some(NameIcon::Disconnected));
    // StartConfiguration closes the UDP transport but keeps attachment.
    reset(23);
    tags.refresh();
    assert_eq!(tags.icon(42), None);
    assert_eq!(read(), [1, 0, 2]);
    assert!(request(23).is_none());
    command(&[1, 1, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(read(), [1, 1, 2]);
    assert_eq!(request(23).unwrap(), REQUEST);
    assert!(request(23).is_none());
    // A real leave revokes attachment; a new join needs a fresh opt-in.
    leave(23);
    assert_eq!(read(), [1, 0, 0]);
    assert!(request(23).is_none());
    command(&[1, 1, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(read(), [1, 0, 0]);
    join(23, "127.0.0.1".into(), u128::from_be_bytes(user));
    assert_eq!(read(), [1, 0, 2]);
    assert!(request(23).is_none());
    command(&[1, 1, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(read(), [1, 1, 2]);
    assert_eq!(request(23).unwrap(), REQUEST);
    leave(23);
}

#[test]
fn server_rotates_secret_across_reconnect() {
    let _guard = SESSION_TEST.lock().unwrap();
    // The first secret changes the hostname. Its replacement moves to
    // another UDP listener and overrides the original server port too.
    let initial = UdpSocket::bind("127.0.0.1:0").unwrap();
    let relay = UdpSocket::bind("127.0.0.1:0").unwrap();
    let owner = 64;
    let user = [7; 16];
    let cmd = |op| command(&[1, op, 20, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    let secret = |key: u8| {
        let mut p = vec![key; 16];
        p.extend(i32::from(initial.local_addr().unwrap().port()).to_be_bytes());
        p.extend(user);
        p.push(0);
        p.extend(1024i32.to_be_bytes());
        p.extend(48f64.to_be_bytes());
        p.extend(1000i32.to_be_bytes());
        let target = if key == 1 {
            "127.0.0.1".to_owned()
        } else {
            relay.local_addr().unwrap().to_string()
        };
        p.extend([1, target.len() as u8]);
        p.extend(target.as_bytes());
        p.push(0);
        p
    };
    let handshake = |key: u8| {
        let sock = if key == 1 { &initial } else { &relay };
        sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let c = Aes128Gcm::new_from_slice(&[key; 16]).unwrap();
        let recv = || {
            let mut buf = [0; 2100];
            let (n, peer) = sock.recv_from(&mut buf).unwrap();
            assert_eq!(&buf[1..17], &user);
            let mut packet = vec![buf[0]];
            packet.extend(&buf[17..n]);
            (open(&c, &packet).expect("client used stale secret"), peer)
        };
        let (auth, peer) = recv();
        assert_eq!(auth, [&[5][..], &user, &[key; 16]].concat());
        let send = |id| sock.send_to(&seal(&c, &[], &[id]).unwrap(), peer).unwrap();
        send(6);
        assert_eq!(recv(), (vec![9], peer));
        send(10);
        send(8);
        assert_eq!(recv(), (vec![8], peer));
        assert_eq!(read(), [1, 2, 2]);
    };
    join(owner, "localhost".into(), u128::from_be_bytes(user));
    cmd(1);
    assert_eq!(request(owner).unwrap(), REQUEST);
    accept(owner, &secret(1));
    handshake(1);

    // While off, accept the server's replacement without starting audio.
    cmd(0);
    let off = current_token();
    accept(owner, &secret(2));
    accept(owner + 1, &secret(3));
    let mut wrong_player = secret(4);
    wrong_player[20] ^= 1;
    accept(owner, &wrong_player);
    assert_eq!(read(), [1, 0, 2]);
    assert_eq!(alive(off), None);
    assert!(request(owner).is_none());
    cmd(1);
    assert!(request(owner).is_none());
    handshake(2);

    // The server can time out the old peer while we're authenticating.
    cmd(0);
    cmd(1);
    assert!(request(owner).is_none());
    let stale = current_token();
    let mut buf = [0; 2100];
    relay.recv_from(&mut buf).unwrap();
    accept(owner, &secret(3));
    assert_ne!(current_token(), stale);
    status(stale, 8);
    handshake(3);
    let active = current_token();
    accept(owner, &secret(3));
    accept(owner, &[0]);
    assert_eq!(current_token(), active);
    assert_eq!(read(), [1, 2, 2]);
    // Live rotation, followed by a late packet after microphone denial.
    accept(owner, &secret(4));
    handshake(4);
    nclr_voice_denied(current_token());
    accept(owner, &secret(5));
    assert_eq!(read(), [1, 4, 2]);
    leave(owner);
    accept(owner, &secret(6));
    assert_eq!(read(), [1, 0, 0]);
}
#[test]
fn roundtrip() {
    let c = Aes128Gcm::new_from_slice(&[1; 16]).unwrap();
    let mut b = seal(&c, &[], &[1; 300]).unwrap();
    assert_eq!(open(&c, &b).unwrap(), [1; 300]);
    for i in 0..b.len() {
        assert!(open(&c, &b[..i]).is_none())
    }
    *b.last_mut().unwrap() ^= 1;
    assert!(open(&c, &b).is_none());
}
#[test]
fn sound() {
    let _guard = SESSION_TEST.lock().unwrap();
    let mut mix = Mixer::default();
    let mut enc = OpusEncoder::new(48000, 1, Application::Voip).unwrap();
    let mut raw = [0; 1275];
    for i in 0..10i64 {
        let n = enc
            .encode(
                &std::array::from_fn::<_, 960, _>(|j| 0.25 * (j as f32 * 0.06).sin()),
                960,
                &mut raw,
            )
            .unwrap();
        let mut p = vec![0; 32];
        put(&mut p, &raw[..n]);
        p.extend(i.to_be_bytes());
        assert!(mix.push(&p, 3).is_some());
        assert!(mix.push(&p, 3).is_none());
    }
    assert_eq!(mix.0[&[0; 16]].queue.len(), 6);
    assert!(mix.mix().iter().any(|v| v.unsigned_abs() > 100));
}
