# RFC: HMOD 客户端网页媒体面板与同步观看

## 背景和现有能力

目标是在 iOS 游戏内由普通玩家主动打开可移动、缩放的网页视频面板，同一 Minecraft 服务器的其他 HMOD 玩家可以自愿加入同步观看，不要求安装服务端插件。不要求未安装 HMOD 的客户端解码视频或渲染面板，也不要求绕过视频网站的授权、播放策略或内容限制。

基于 NCLR V2.5.6（`db705a550a0d0b92df7b04a3f21105262c77c7f8`）及当前 main（`9d4989c8331c7f7187776e622959d95e196cb9a5`）：
- [ABI 1 流媒体接口](media-abi1.md) 的 `audio_open/poll/seek/pause/volume/stop` 仅支持 HTTPS MP3/Ogg Vorbis；HTTP 请求返回字节，不能代替浏览器、媒体解码或视频纹理。
- 现有动态纹理是受限的像素上传接口，并非视频解码器。`ios/NCLRMenuMedia.swift` 的 AVPlayerLayer 是启动器菜单内部实现，未向 HMOD 提供网页视频控制。
- 已有 `ClientHost::send_chat` 与 `Hooks::client_chat_received` 可以用于服务器允许的普通聊天和确认邀请；无需为无服务端插件的场景额外开放任意报文或隐藏消息通道。

核对当前 main 的 `abi/nclr-calls-baseline.json.gz`：基线 2071 个 import、1024 个 export 记录包含 `Host::http_start`、`ClientHost::create_dynamic_texture/update_dynamic_texture/free_dynamic_texture`、`ClientHost::audio_open/audio_poll`、`ClientHost::send_chat` 和 `Hooks::client_chat_received`，未列出 WebView 或网页视频控制入口；基线条数不是另行生成后的实际 dispatch 条数。`ClientHost::clock` 表示游戏世界时间而非媒体单调时钟。

本 RFC 讨论宿主接口和验收约束，**不含运行时实现，不代表抖音网页已经能播放**。名称均为建议，待确认上游可接受的接口划分后再实现。

## 1. 网页面板会话

建议在客户端增加按模组授权的 Web media capability，由宿主实现异步 UI 任务（iOS 可评估 WKWebView），不在 WASM/game tick 内等待网络、加载或网站脚本。

| 建议接口 | 行为 |
| --- | --- |
| `web_media_capabilities()` | 返回宿主支持的功能：网页面板、窗口控制、媒体状态、自主播放/暂停/定位、可选世界媒体表面；不通过 ABI 数字猜测 |
| `web_media_open(request)` | 用户主动操作后打开 HTTPS 网页，返回调用者专属的临时 handle；新域或危险导航由宿主确认 |
| `web_media_set_rect(handle, rect)` | 设置面板逻辑坐标和宽高，按安全区/DPI/横竖屏裁剪，支持个人位置和大小；不移动游戏相机 |
| `web_media_set_visible(handle, visible)` | 显示/折叠面板，保留显式状态；后台暂停由宿主策略管理 |
| `web_media_navigate(handle, url)` | 用户显式触发导航，HTTPS 域策略及重定向重新校验；不可把同看消息当成自动导航指令 |
| `web_media_poll(handle)` | 异步取得加载、就绪、失败、导航、焦点、用户关闭等有限状态；返回已清理的公开视频 ID 或可分享 URL（无会话参数） |
| `web_media_close(handle)` | 释放页面、音频、焦点、纹理和任务；已关闭 handle 重复调用安全失败 |

宿主管理触控命中、拖动、缩放、键鼠焦点、手柄导航及系统键盘。获得面板焦点后游戏不处理同一个点击；失焦、收起、用户关闭、切换世界或禁用模组时释放输入，禁止遗留卡住的按键。用户可以随时关闭面板、禁音；屏幕不因远端邀请强制弹出。

隔离每个模组的网页会话与游戏账户、Keychain、剪贴板和文件，禁止模组读取 cookie、令牌、网页表单或进行任意 JavaScript 注入；由宿主原生导航 UI 与允许的媒体提供方适配器实现有限操作。遵循网站原有登录、地区、内容和自动播放限制。限 HTTPS、公网地址，阻止私有/本地/文件/任意系统 scheme 和重定向越界，不授予摄像头/麦克风和文件权限。限制每模组并发会话、URL 与返回数据长度、操作速率，保证页面崩溃不影响游戏线程。

## 2. 播放器状态与有限控制

网页本身不保证提供可控媒体。仅在合法、受支持的播放器适配器或可直接播放的授权 HTTPS 视频源上启用媒体能力；例如抖音开放平台[官方 IFrame 接口](https://developer.open-douyin.com/docs/resource/zh-CN/dop/develop/openapi/video-management/douyin/iframe-player/get-iframe-by-video) 已提供嵌入方式，但尚需验证其进度控制和 iOS 播放行为。不要对任意第三方页面注入脚本；如果提供方不支持定位或自动播放，返回 Unsupported 或 NeedsUserGesture，由用户自己操作。

| 建议接口 | 行为 |
| --- | --- |
| `web_media_status(handle)` | 播放器 capability flags、公开视频标识、缓冲/播放/暂停/结束/错误、当前位置与可选总时长（毫秒），不可用字段为 None |
| `web_media_control(handle, action)` | `Play`、`Pause`、`Seek(position_ms)` 等有限、异步的指令；返回 Accepted/Unsupported/NeedsUserGesture/InvalidHandle/Denied 等 |
| `web_media_set_volume(handle, volume)` | 本地音量和静音；不改变游戏全局音量或其他玩家的设置 |
| `web_media_monotonic_ms()` | 如现有单调时钟接口不足，返回本会话单调毫秒计时供本地漂移估计，禁止用帧数伪装媒体时钟 |

可选世界位置支持：若需要将授权视频投射到世界内指定位置、方向和尺寸，请评估宿主媒体表面作为受限只读纹理（由宿主任意帧释放，宿主限帧、裁剪、无 GPU 读回）。面板与世界表面分离；普通网页不能直接作为不受限的全景 3D 纹理。世界表面不存在时明确 Unsupported，第一阶段仅保证屏幕面板。

## 3. 无服务端插件的同步观看

客户端模组复用原版正常聊天，不要求新增自定义网络协议。房主主动发布公开的观看邀请，参与者手动接受，之后按房间标识、播放项、单调递增版本、房主状态和媒体位置同步；优先采用现有服务器消息认证、允许发送的字符和节流规则，尊重过滤及禁言。不得把聊天 payload 当成执行任意命令或打开 URL 的授权。禁止隐藏、欺骗或绕过服务器过滤；无可信发件标识、聊天被禁止或改写时显示“此服务器不支持可靠同步”，保留单机播放。

仅接受已加入房间且经用户确认的房主发送的有效状态；新加入同步当前媒体状态，迟到、重放或乱序的更新按序号丢弃。房主离开/更换连接、用户退出房间/切换服务器后清理状态。每位观看者独立取得授权播放内容，房主不转发网页内容或账户会话。已有 `send_chat`、`client_chat_received` 足够时不增加网络 ABI；需要确认现有 hook 是否提供经过服务器验证的发件标识、过滤状态和签名时间戳，缺失时拒绝自动同步而非绕过。

## 4. ABI 与验收

沿用 `docs/nclr-private-api-guide.md`、`scripts/check-media-abi.py` 的兼容要求：新增调用/回调仅追加，已有 import 编号、参数布局、旧标准库、legacy adapters 与旧 guest 保持原样；更新生成器、基线及针对新能力缺失宿主的测试。异步任务绑定模组/世界代次；断线、崩溃、停用与 handle 过期不得泄漏会话。非 iOS 平台提供明确 Unsupported 或适配实现。

| 场景 | 预期 |
| --- | --- |
| 旧 HMOD、旧宿主、新 HMOD | 旧调用与布局不变；缺少媒体能力时明确不可用，不发生 WASM trap |
| 横竖屏、触控/键鼠/手柄、折叠 | 位置与尺寸正确，输入仅被当前焦点消费，关闭后游戏恢复 |
| 公开授权短片、暂停与 seek | 支持时使用真实播放器状态；拒绝自动播放时提示用户，不伪造进度 |
| 页面重定向、本地/文件 URL、跨模组 handle | 按权限拒绝；不能读其他模组或游戏的隐私数据 |
| 两人/迟到加入、重复状态、断线重连 | 主动加入；顺序一致；旧会话状态不可控制新房间 |
| 无签名、聊天被禁用、伪造或过滤消息 | 不自动打开媒体，不绕过服务器治理 |
| 退游戏、失焦、暂停、资源不足 | 释放输入、网络和媒体资源，避免游戏阻塞；实测 iPhone/iPad 音视频与帧时间 |

请先确认宿主 Web media capability 与媒体适配器设计，再分阶段实现并进行真实 iOS 设备验收。本文不提交生成 ABI 或运行时代码，也未执行运行时测试。
