// Local pipes never leave this binary. TCP peers, including invite tunnels,
// must use the selected release even when optional older clients are disabled.
use horizon_protocol::{PROTOCOL_VERSION, adapter::ServerVersion};

pub fn client_adapter(active: i32, requested: i32, allow_older: bool) -> Option<ServerVersion> {
    if requested != active && (!allow_older || requested > active) {
        return None;
    }
    let version = ServerVersion::from_protocol(requested)?;
    (version.at_most(ServerVersion::V26_4) && !version.at_most(ServerVersion::V1_20_3))
        .then_some(version)
}

pub fn native_connection(active: i32, requested: i32, memory: bool) -> bool {
    requested == PROTOCOL_VERSION && (memory || active == PROTOCOL_VERSION)
}

pub fn shown(active: i32, requested: i32, allow_older: bool) -> i32 {
    if client_adapter(active, requested, allow_older).is_some() { requested } else { active }
}
