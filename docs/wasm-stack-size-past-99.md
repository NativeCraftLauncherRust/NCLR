# 堆叠上限超过 99（`item_stack_max_stack_size` 扩展）

堆叠模组在「单格超过 99」时唯一缺失的接口能力：`item_stack_max_stack_size` 原先只允许
把最大堆叠数改到 `1..=99`，即使 `modify_default_components` 已能把物品默认
`minecraft:max_stack_size` 提到更高，菜单合并/放入仍会被压回 99。本 PR 叠在 #96
（`item_stack_max_stack_size` 改为双端）之上，放开这个上限。

## 接口扩展

- 不新增 hook / host import / Wire 类型，仍使用 `item_stack_max_stack_size` 这个现有
  双端 hook。
- 监听器返回的 `max_stack` 不再被夹到 99，而是夹到
  `1..=10_000_000`（`horizon_client_core::MAX_STACK_COUNT`），客户端菜单与集成/LAN
  服务端权威菜单一致。
- `max_stack` 的初始值取物品栈自身或物品默认的最大堆叠数（原版 1–99；模组通过
  `modify_default_components` 或组件设置的值可以更高）。
- `menu_slot_rules` 的槽位上限同步为 `1..=10_000_000`（NCLR 引擎的
  `CONTAINER_MAX` 已是 `MAX_STACK_COUNT`，本次只更新文档描述）。

## 引擎端配套

为了让「单格超过 99」实际可用而不只是 UI 合并显示，本补丁补齐以下仍写死 99 的路径：

- `horizon-client::menu::item_max_stack`：hook 结果上限从 99 改为 `MAX_STACK_COUNT`。
- `horizon-items::ItemStack::own_max_stack_size`：栈自带 `max_stack_size` 组件的上限
  从 99 改为 `MAX_STACK_COUNT`。
- `horizon-client::creative::creative_stack_limit`：创造模式复制堆叠按同一上限。
- `horizon-client::lan::guest`：容器同步保留 `max_stack_size` 大于 99 的组件补丁。
- `horizon-client::game::modding::native_give_stack`：`item_to_snbt` 允许写出
  1..=`MAX_STACK_COUNT` 的数量。
- `horizon-client::save`：容器快速编码路径按同一数量范围判断。

存档/读档的计数上限、物品模板计数、LAN 包计数、`item_from_snbt` 读取等已经在
NCLR 引擎基线补丁里按 `MAX_STACK_COUNT` 放行，本补丁补上菜单与组件侧剩余的限制。

## 示例

```rust
use mod_api::prelude::*;

#[mod_api::horizon_mod]
impl Hooks for StackingMod {
    fn item_stack_max_stack_size(
        &self,
        _context: &dyn LoopContext,
        event: &mut ItemStackMaxStackSizeEvent<'_>,
    ) {
        // 例如把全部物品提到单格 5000；也可以按 event.stack 的 item 分别设置。
        event.max_stack = 5000;
    }
}
```

也可以继续用已有的 `modify_default_components` 在数据加载时写入
`minecraft:max_stack_size`，两者都会在双端菜单操作中生效。

## 范围说明

- 本 PR 只解决「单格堆叠数超过 99」；跨耐久 / 跨 NBT 的自动合并策略不在本 PR 内。
- 原版数据包 / 配方 / 交易的价格与配方结果数量仍按原版 `1..=99` 编解码，不受影响；
  这里的上限只作用于运行时物品栈的最大堆叠数。

## 验证

在准备好的引擎目录中运行：

```bash
cargo check -p horizon-mod-wasm --lib
cargo check -p horizon-client --lib --no-default-features
python3 /path/to/check-media-abi.py .
```

单测：

```bash
cargo test -p horizon-items --lib a_stacks_own_max_stack_size_keeps_a_mods_size_past_99 --no-default-features
cargo test -p horizon-client-lib --lib --no-default-features item_max_stack_accepts_a_modded_size_past_99
```

依赖顺序：本 PR 叠加在 #96（`feat/tweakeroo-creative-flat-apis`）之上；后者合并后
本 PR 的 diff 只包含本补丁的改动。