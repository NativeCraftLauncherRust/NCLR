// The initial state list can precede UDP authentication. Retain it across
// voice-only reconnects but never across Minecraft connections.
pub fn receive_metadata(owner: usize, channel: &str, data: &[u8]) {
    if !channel.starts_with("voicechat:") {
        return;
    }
    if let Some(update) = nametags::decode(channel, data) {
        let l = LINK.lock().unwrap();
        if l.owner == owner && owner != 0 && l.asked {
            nametags::apply(l.uuid, update);
        }
    }
    receive_group(owner, channel, data);
}

pub fn receive_group(owner: usize, channel: &str, data: &[u8]) {
    let kind = match channel {
        "voicechat:add_group" => 1,
        "voicechat:remove_group" => 2,
        "voicechat:joined_group" => 3,
        _ => return,
    };
    if data.len() > 512 {
        return;
    }
    let mut l = LINK.lock().unwrap();
    if owner != l.owner || l.state == 0 || l.inbox.len() >= 256 {
        return;
    }
    let mut b = vec![kind];
    b.extend(data);
    l.inbox.push_back(b);
}
pub fn group_read() -> Vec<u8> {
    LINK.lock().unwrap().inbox.pop_front().unwrap_or_default()
}
pub fn group_write(data: &[u8]) {
    let mut l = LINK.lock().unwrap();
    if l.state != 2 || l.outbox.is_some() {
        return;
    }
    let Some((&op, p)) = data.split_first() else {
        return;
    };
    #[cfg(target_os = "ios")]
    if (op == 4 && p.is_empty()) || (op == 5 && p.len() == 16) {
        prompt(l.token, (op == 5).then_some(p));
        return;
    }
    let name = match op {
        1 if p.len() == 12
            && p[0] == 8
            && &p[1..5] == b"NCLR"
            && p[5..9].iter().all(u8::is_ascii_digit)
            && p[9..] == [0; 3] =>
        {
            "voicechat:create_group"
        }
        2 if p.len() == 17 && p[16] == 0 => "voicechat:set_group",
        3 if p.is_empty() => "voicechat:leave_group",
        _ => return,
    };
    l.outbox = Some((name, p.to_vec()));
}
pub fn outgoing(owner: usize) -> Option<(&'static str, Vec<u8>)> {
    let mut l = LINK.lock().unwrap();
    if owner != l.owner {
        return None;
    }
    if l.announced != (l.state == 2) {
        l.announced = l.state == 2;
        return Some(("voicechat:update_state", vec![u8::from(!l.announced)]));
    }
    l.outbox.take()
}
pub fn reset(owner: usize) {
    let mut l = LINK.lock().unwrap();
    if l.owner == owner {
        l.clear_session();
    }
}

// Group credentials stay in native UI and never enter the downloadable guest.
#[cfg(target_os = "ios")]
fn prompt(token: u64, group: Option<&[u8]>) {
    extern "C" {
        fn svc_group_prompt(token: u64, id: *const u8);
    }
    unsafe { svc_group_prompt(token, group.map_or(std::ptr::null(), |id| id.as_ptr())) }
}
#[cfg(target_os = "ios")]
#[no_mangle]
pub unsafe extern "C" fn svc_group_result(
    token: u64,
    group: *const u8,
    title: *const std::ffi::c_char,
    password: *const std::ffi::c_char,
    kind: u8,
) {
    let mut l = LINK.lock().unwrap();
    if l.token != token || l.state != 2 || kind > 2 || password.is_null() {
        return;
    }
    let mut b = Vec::with_capacity(128);
    let name = if group.is_null() {
        if title.is_null() {
            return;
        }
        let Ok(text) = std::ffi::CStr::from_ptr(title).to_str() else {
            return;
        };
        if text.trim().is_empty() || text.encode_utf16().count() > 24 {
            return;
        }
        b.push(text.len() as u8);
        b.extend(text.as_bytes());
        "voicechat:create_group"
    } else {
        b.extend(std::slice::from_raw_parts(group, 16));
        "voicechat:set_group"
    };
    let Ok(pass) = std::ffi::CStr::from_ptr(password).to_str() else {
        return;
    };
    if pass.encode_utf16().count() > 24 {
        return;
    }
    b.push((!pass.is_empty()) as u8);
    if !pass.is_empty() {
        b.push(pass.len() as u8);
        b.extend(pass.as_bytes())
    }
    if group.is_null() {
        b.extend([0, kind])
    }
    l.outbox = Some((name, b));
}
