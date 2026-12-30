# Tool-aware mob shearing (ABI 1 additive extension)

The existing `MobRef::shear(host)` uses a newly created, plain vanilla shears stack. It remains unchanged for existing guests. Ports of helpers such as Touhou Little Maid instead need the actual held/enchanted item passed to shearing parts and tool-dependent loot tables.

`mob.shear_with_tool(host, &tool)` checks the normal `shears_harvest` ability after validating the supplied stack against the registry, and runs the same native shearing as a dispenser. Entity parts receive the exact stack and components; the call refuses invalid tools, unshearable or stale mobs. It neither owns nor mutates the maid's equipment: the caller must consume durability on successful return. It is server-only. This does not claim full Forge compatibility.

ABI 1 retains all old dispatch numbers and appends host import 2115 (`BackendMut::mob_shear_with_tool`). No existing callback or codec changes.

The native entity-part shearing regression exercises a custom pig that refuses plain shears and accepts a tool with damage 7 and Fortune II, checks invalid tools and the actual returned loot, and asserts the caller's stack is untouched. The integration fixture requires `HORIZON_TEST_RESOURCES` like the existing daily shearing test.

## V2.3.0 integration (upstream `b769c6f`)

The tool-aware overlay follows the official `nclr-named-abi` overlay. Recomputed the actual generated host SHA without weakening the guard; all 2,115 previous imports and 1,052 exports are byte-equivalent in the contract, with only import 2115 appended. The existing media/voice ABI checks and reverse patch verification passed. The normally ignored host-generator regression was explicitly run and passed, with the original guard restored. On Windows Rust 1.99.1, `cargo check -p horizon-mod-api -p horizon-mod-vocab -p horizon-mod-wasm -p horizon-client --tests --locked --offline` completed successfully (8m51s); the actual game shearing fixture was not executed because its native game resources are unavailable.
