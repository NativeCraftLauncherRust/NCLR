# 集成局域网关闭正版验证 API

Horizon 的集成服务端（单人世界点「对局域网开放」）在房主已登录微软账号时固定启用
正版验证（`OnlineMode::lan()`）。此前 wasm 模组没有接口关闭它，离线 / 非正版玩家
会在加密握手阶段被拒。该补丁给逻辑服务端新增两个 NCLR 私有 host call，让联机设置
类模组可以在房间开启后按需关闭本房间的正版验证。

## 新增接口

| import ID | owner | 方法 | 说明 |
| --- | --- | --- | --- |
| 2106 | `ServerHost` | `nclr_lan_online_mode(&self) -> Option<bool>` | 当前集成局域网房间是否要求微软账号验证；没有打开集成服务端时返回 `None`。 |
| 2107 | `ServerHost` | `nclr_lan_set_online_mode(&mut self, online: bool) -> Option<bool>` | 切换之后的登录是否要求正版验证，返回生效后的值；没有集成服务端或无法开启时返回 `None`。 |

方法以 `nclr_` 前缀独立声明在
`crates/horizon-mod-vocab/src/host/nclr_lan.rs` 的 `NclrLanServerHost` 中，两者都是
`#[access(WorldOnly)]`，只允许逻辑服务端阶段调用；追加在冻结 import 表末尾
（2106、2107），旧 import 的编号与编码均未改变。

## 语义

- **作用范围**：只作用于集成服务端（本地开房），不影响独立服务器。独立服务器仍由
  `server.properties` 的 `online-mode` 决定。
- **初始值**：房间以在线配置打开时为 `true`；房主未登录 / 离线档案打开时为 `false`。
- **关闭验证**：`nclr_lan_set_online_mode(false)` 返回 `Some(false)`。之后新的登录不再
  发送加密请求、不再调用 `hasJoined`，直接按离线 UUID 进入游戏；服务器列表 ping、
  客户端登录后的 `online_mode` 标记也同步为 `false`。
- **重新开启**：只有房间打开时带有账号密钥（即初始 `online=true`）才允许切回 `true`。
  离线打开的房没有密钥，`nclr_lan_set_online_mode(true)` 返回 `None` 且不改变状态。
- **在途登录 / 在线玩家**：已经完成验证进入世界的玩家不受影响；已经读到旧设置、
  正在握手中的登录按原设置完成，新设置从下一次登录开始生效。
- **不持久化**：不写入世界存档、`server.properties` 或启动器设置；关闭房间后恢复
  默认行为。
- **线程安全**：开关保存在 `lan::Shared` 的原子变量中，登录线程每次读取最新值，
  无需重开或重启服务器。

> 关闭正版验证后，任何知道地址和端口的人都可能用任意名字进入房间。模组应在界面上
> 明确提示，并仅在房主主动选择时调用。

## 示例

```rust
use mod_api::{Hooks, ServerHost, ServerTickEvent};

struct LanSettingsMod {
    disable_auth: bool,
    applied: bool,
}

impl Hooks for LanSettingsMod {
    fn server_tick(&self, host: &mut dyn ServerHost, _event: &mut ServerTickEvent<'_>) {
        if self.disable_auth && !self.applied {
            if let Some(current) = host.nclr_lan_online_mode() {
                if current {
                    let _ = host.nclr_lan_set_online_mode(false);
                }
                self.applied = true;
            }
        }
    }
}
```

`server_tick` 需要模组的 `horizon-mod.toml` 声明 `side = "both"`，并且必须用包含该
补丁的 NCLR 引擎 / SDK 编译；混合端模组两端版本需一致，否则会在加入阶段被拒绝。

## 测试

补丁在 `lan/conn.rs` 增加了真实 TCP 登录回归测试：

- `switching_lan_online_mode_off_lets_a_tcp_guest_log_in_offline`：在线配置启动的
  服务端切到离线后，TCP 访客直接收到 `LoginFinished` 和离线 UUID，不再收到加密请求。
- `changing_lan_online_mode_requires_the_rooms_key`：离线房间拒绝重新开启正版验证。

在准备好的引擎目录中运行：

```bash
cargo check -p horizon-mod-vocab -p horizon-mod-api
cargo check -p horizon-client --lib --no-default-features
cargo test -p horizon-client --lib --no-default-features switching_lan_online_mode
cargo test -p horizon-client --lib --no-default-features changing_lan_online_mode
```
