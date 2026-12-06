//! Horizon 里的 SVC 语音会话：控制面握手 + 组状态。
//!
//! 引擎侧只需要三处调用：
//! - 进入服务器后每 tick 调 [`Session::poll_request`]，返回 `Some(channel, payload)` 就发出去
//! - 收到 `voicechat:*` 的自定义包时调 [`Session::on_payload`]
//! - 断开/切服时调 [`Session::reset`]
//!
//! 这个 crate 不依赖 Horizon 类型，方便单测；引擎侧只是转发。

pub mod codec;
pub mod command;
pub mod control;
pub mod crypto;
pub mod endpoint;
pub mod envelope;
pub mod link;
pub mod mic;
pub mod packet;
pub mod register;

/// SVC 的客户端兼容版本号（`RequestSecretPacket` 里那个 int）。
///
/// 目前只验证了「要有一个值」；服务端不匹配会拒绝，具体版本随 SVC 升级再调。
pub const COMPATIBILITY_VERSION: i32 = 20;

/// 会话状态。
#[derive(Default)]
pub struct Session {
    /// 这次连接已经发过 `request_secret`。
    requested: bool,
    /// 服务端给的密钥与端口。
    secret: Option<control::SecretInfo>,
    /// 当前所在组；`None` 表示只听附近的人。
    group: Option<u128>,
    /// 服务端广播的组列表（`add_group` / `remove_group`）。
    groups: Vec<control::ClientGroup>,
    /// 组列表变过，引擎该重写面板读的文件。
    groups_dirty: bool,
}

impl Session {
    pub fn new() -> Self {
        Self::default()
    }

    /// 断开或切服时清干净。
    pub fn reset(&mut self) {
        self.requested = false;
        self.secret = None;
        self.group = None;
        self.groups.clear();
    }

    /// 还没发握手就返回要发的负载（一次性）。
    pub fn poll_request(&mut self) -> Option<(&'static str, Vec<u8>)> {
        if self.requested {
            return None;
        }
        self.requested = true;
        Some((control::channel::REQUEST_SECRET, control::request_secret(COMPATIBILITY_VERSION)))
    }

    /// 服务端给过密钥了吗。
    pub fn secret(&self) -> Option<&control::SecretInfo> {
        self.secret.as_ref()
    }

    /// 当前组。
    pub fn group(&self) -> Option<u128> {
        self.group
    }

    /// 处理一个 `voicechat:*` 包。返回是否是我们认识的通道。
    pub fn on_payload(&mut self, channel: &str, data: &[u8]) -> bool {
        match channel {
            control::channel::SECRET => match control::parse_secret(data) {
                Ok(info) => {
                    self.secret = Some(info);
                    true
                }
                Err(_) => true,
            },
            control::channel::JOINED_GROUP => {
                if let Ok((group, _wrong_password)) = control::parse_joined_group(data) {
                    self.group = group;
                }
                true
            }
            control::channel::ADD_GROUP => {
                if let Ok(group) = control::parse_client_group(data) {
                    self.groups.retain(|known| known.id != group.id);
                    self.groups.push(group);
                    self.groups_dirty = true;
                }
                true
            }
            control::channel::REMOVE_GROUP => {
                if data.len() >= 16 {
                    let mut id = [0u8; 16];
                    id.copy_from_slice(&data[..16]);
                    let id = u128::from_be_bytes(id);
                    self.groups.retain(|known| known.id != id);
                    self.groups_dirty = true;
                    if self.group == Some(id) {
                        self.group = None;
                    }
                }
                true
            }
            _ => channel.starts_with("voicechat:"),
        }
    }


    /// 组列表自上次写出后变过吗；取走即清零。
    pub fn take_groups_dirty(&mut self) -> bool {
        std::mem::take(&mut self.groups_dirty)
    }

    /// 服务端广播的组。
    pub fn groups(&self) -> &[control::ClientGroup] {
        &self.groups
    }

    /// 按名字找组（不区分大小写），面板上「加入」用。
    pub fn find_group(&self, name: &str) -> Option<&control::ClientGroup> {
        let wanted = name.trim().to_lowercase();
        self.groups.iter().find(|group| group.name.to_lowercase() == wanted)
    }

    /// 按名字加入：找到组就返回要发的 `set_group` 负载。
    pub fn join_by_name(&mut self, name: &str, password: Option<&str>) -> Option<Vec<u8>> {
        let id = self.find_group(name)?.id;
        self.join(id, password)
    }

    /// 要加入某个组时要发的包。
    pub fn join(&mut self, group: u128, password: Option<&str>) -> Option<Vec<u8>> {
        let payload = control::join_group(group, password).ok()?;
        Some(payload)
    }

    /// 建组要发的包。
    pub fn create(&self, name: &str, password: Option<&str>, group_type: i16) -> Option<Vec<u8>> {
        control::create_group(name, password, group_type).ok()
    }

    /// 离组要发的包。
    pub fn leave(&mut self) -> Vec<u8> {
        self.group = None;
        control::leave_group()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_handshake_is_sent_once() {
        let mut session = Session::new();
        let (channel, payload) = session.poll_request().expect("first poll sends");
        assert_eq!(channel, "voicechat:request_secret");
        assert_eq!(payload, control::request_secret(COMPATIBILITY_VERSION));
        assert!(session.poll_request().is_none(), "second poll is silent");
    }

    #[test]
    fn reset_allows_a_new_handshake() {
        let mut session = Session::new();
        let _ = session.poll_request();
        session.reset();
        assert!(session.poll_request().is_some());
    }

    #[test]
    fn a_secret_payload_is_kept() {
        let mut session = Session::new();
        let mut writer_payload = Vec::new();
        // 造一个最小 secret 负载
        writer_payload.extend_from_slice(&[7u8; 16]);
        writer_payload.extend_from_slice(&(24454i32).to_be_bytes());
        writer_payload.extend_from_slice(&[0u8; 16]);
        writer_payload.push(0);
        writer_payload.extend_from_slice(&(1024i32).to_be_bytes());
        writer_payload.extend_from_slice(&(48.0f64).to_be_bytes());
        writer_payload.extend_from_slice(&(1000i32).to_be_bytes());
        writer_payload.push(1);
        writer_payload.push(0); // 空 voiceHost 的 VarInt 长度
        writer_payload.push(0);

        assert!(session.on_payload("voicechat:secret", &writer_payload));
        let info = session.secret().expect("secret stored");
        assert_eq!(info.port, 24454);
        assert!(info.groups);
    }

    #[test]
    fn group_packets_are_tracked() {
        let mut session = Session::new();
        let mut joined = Vec::new();
        joined.push(1);
        joined.extend_from_slice(&9u128.to_be_bytes());
        joined.push(0);
        assert!(session.on_payload("voicechat:joined_group", &joined));
        assert_eq!(session.group(), Some(9));

        assert_eq!(session.leave(), Vec::<u8>::new());
        assert_eq!(session.group(), None);

        let removed = session.on_payload("voicechat:remove_group", &9u128.to_be_bytes());
        assert!(removed);
    }


    #[test]
    fn the_group_list_tracks_add_and_remove() {
        let mut session = Session::new();
        let mut entry = Vec::new();
        entry.extend_from_slice(&5u128.to_be_bytes());
        entry.push(5);
        entry.extend_from_slice(b"squad");
        entry.push(0);
        entry.push(0);
        entry.push(0);
        entry.extend_from_slice(&0i16.to_be_bytes());
        assert!(session.on_payload("voicechat:add_group", &entry));
        assert_eq!(session.groups().len(), 1);
        assert_eq!(session.find_group("SQUAD").map(|group| group.id), Some(5));
        assert!(session.join_by_name("squad", None).is_some(), "join by name works");

        assert!(session.on_payload("voicechat:remove_group", &5u128.to_be_bytes()));
        assert!(session.groups().is_empty());
        assert!(session.find_group("squad").is_none());
    }

    #[test]
    fn unknown_voicechat_channels_are_claimed() {
        let mut session = Session::new();
        assert!(session.on_payload("voicechat:something_new", &[]));
        assert!(!session.on_payload("minecraft:brand", &[]));
    }
}

/// 距离增益：0 距离满音量，到 `range` 衰减到 0（平方曲线，和手机原生模组一致）。
///
/// SVC 下行只给距离不给方向，所以客户端自己按这个曲线衰减，再居中播放；
/// 这样音量是对的，方向等以后能把 UUID 映射到实体位置再交给引擎。
pub fn proximity_gain(distance: f32, range: f32) -> f32 {
    if !range.is_finite() || range <= 0.0 || distance < 0.0 || distance >= range {
        return 0.0;
    }
    let t = distance / range;
    1.0 - t * t
}

#[cfg(test)]
mod gain_tests {
    use super::*;

    #[test]
    fn full_volume_at_zero_and_silence_at_the_range() {
        assert!((proximity_gain(0.0, 48.0) - 1.0).abs() < 1e-6);
        assert_eq!(proximity_gain(48.0, 48.0), 0.0);
        assert_eq!(proximity_gain(100.0, 48.0), 0.0);
    }

    #[test]
    fn it_falls_with_distance() {
        let near = proximity_gain(10.0, 48.0);
        let far = proximity_gain(40.0, 48.0);
        assert!(near > far && far > 0.0, "{near} {far}");
        assert!((proximity_gain(24.0, 48.0) - 0.75).abs() < 1e-6, "half way is three quarters");
    }
}
#[cfg(any(target_os = "ios", feature = "native-opus"))]
mod native_opus;
