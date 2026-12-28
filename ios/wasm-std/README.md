# WASM standard library members

The full launcher packages this directory as `NCLR.app/horizon-wasm-std/`.
`manifest.json` records the exact member names, sizes, SHA-256 values, compiler,
SDK and build policy. The loader sorts candidates by path, validates their bytes,
deduplicates identical members and tries each candidate against a complete Mod
dependency group. Compatibility is established by symbols, function types and
API subscriptions during loading.

## Current members

| File | Bytes | Provenance and compatibility |
|---|---:|---|
| `horizon-wasm-std-1.99.1.wasm` | 652,958 | Rebuilt for Horizon `87f37a793e5d08fbce702adf80f12c1f943157de` with Rust 1.99.1 (`58cf8f9c35b355199727627d07ae34a4e2846d67`) and the NCLR iOS layer. Passes linking in `nclr-wasm-verify`. |
| `horizon-wasm-std-69ab572-legacy.wasm` | 652,933 | Historical pre-87f37a std (core hash `Cs1SJTbsAhpUU`), byte-identical to `fixtures/wasm-std-legacy.wasm`, sha256 `123d39c44516ea2fed47f9a8099b5a96e35a675cf802a7e9aa4d149cb781296b`. Exact compiler/SDK provenance was not recorded (`null` in the manifest). It predates `horizon_group_words`; the loader accepts it only for the old numeric-ID profiles (`7170628247135325645` and NCLR `1390890841654478048` or `16269536459122350404`). It lets real 69ab572 mods (e.g. Keystrokes 3.0.1, Twilight Forest) link with their own std. |
| `horizon-wasm-std-1.99.1_legacy-darwin.wasm` | 652,157 | Historical pre-87f37a macOS std with core hash `CsiancVaMSlX`, built with Rust 1.99.1 aarch64-apple-darwin and the 69ab572 SDK. It predates `horizon_group_words` and is accepted only for the old numeric-ID profiles. It lets old Mac-built mods (e.g. AppleSkin, JEI) link; only the current 87f37a std has the current core hash. |
| `horizon-wasm-std-1.99.1_legacy-linux.wasm` | 652,159 | ABI 1 Preview 1 (69ab572), Rust 1.99.1 on x86_64 Linux. Shares the Darwin core hash but exports different alloc symbols. Restricted to the same historical numeric-ID profiles. |

The former single-file `horizon-wasm-std.wasm` is still not shipped under that
name. Its bytes are now shipped as the second, named directory member above so
the production candidate loop can reach the frozen 69ab572 legacy std. The
current loader refuses an unversioned std (no `horizon_group_words`) for any
other layout; only the exact sha256 of the three historical members above is
accepted, and only when the mod layout is an old numeric-ID profile. The same
bytes remain at `fixtures/wasm-std-legacy.wasm` for the fallback regression tests
in `scripts/test-wasm-std.py`.

The loader selects a numeric SDK by parsing WebAssembly exports and calls from
the generated Guest methods. It also checks the standard library, ABI and
layout before enabling numeric dispatch. Module hashes still protect package
integrity. The loader does not use package names, versions or hashes to choose
an SDK. Current modules keep the named CALLS checks.

The intermediate SDK translates generated IDs to Frozen69ab wire IDs inside
the guest. For example, its item_key stub uses 1231 and sends 1205. The later
media SDK sends 1232. The food-rules SDK adds 1468–1471 to the media profile
and uses layout `16269536459122350404`. Each numeric SDK predates the flat
generator field of DimensionSettings. Unknown dispatch tables are refused.

Run `scripts/check-mod-compat.py --verifier PATH` for the registration tests.
Add `--community-dir DIR` to also verify local standalone community packages
one at a time. Packages without mod.wasm are skipped.

## Adding a member

1. Use the intended Mod compiler, SDK and build policy to run
   `cargo horizon-mod wasm-std /path/to/new-member.wasm`.
2. Add the file under a distinct name. Record its size and SHA-256, full
   `rustc -vV` output, SDK revision, relevant generator digest and build policy
   in `manifest.json`. Preserve existing compatibility members.
3. Run `python3 scripts/wasm-std.py ios/wasm-std` and
   `bash scripts/verify-wasm-std.sh --check-launcher ios/wasm-std` from the repo
   root. Pass additional representative `.hmod` packages to the Rust verifier
   when introducing a new compatibility family.
4. Build with `scripts/build-launcher.sh` or `ios/build.sh`. The build validates
   source resources before deleting previous outputs. It checks the final IPA
   inventory and hashes, then loads the smoke package with the production loader
   using the iOS Pulley64 backend. Only a passing archive receives the requested
   output filename and its accompanying identity manifest.

`WASM_STD_DIR` defaults to this directory. An explicitly empty, missing or invalid
directory fails the build. `WASM_STD=/path/to/legacy.wasm` additionally packages
the historical single-file location. Installed older bundles containing only
that single file remain readable by the loader.

The standalone legacy launcher built by `ios/build-launcher.sh` has no game
engine. The shared engine IPA validation applies to the full launcher entries.

## Diagnostics and regression checks

The game writes discovery paths, file errors, hashes and candidate selection to
`Documents/nclr-wasm-std-diagnostics.txt`. Load and initialization refusals are
written to `Documents/nclr-wasm-refusals.txt` for the Mods page.

After building the host verifier, run `python3 scripts/test-wasm-std.py`.
Use `--ipa /path/to/NCLR.ipa` to include final archive deletion and corruption
cases. These checks exercise production linking and initialization on the host.
Actual device startup, Mod controls and gameplay require device acceptance.

## Reproducing the Linux ABI 1 member

Use the [ABI 1 Preview 1 SDK](https://github.com/NativeCraftLauncherRust/NCLR/releases/tag/sdk-abi1-preview.1)
(ZIP SHA-256 `547c29dede90bdf8dea2a89485c8c0cca8d5f9892bcbc29bd3fb398f40c023aa`)
on x86_64-unknown-linux-gnu. From its extracted root:

```sh
export RUSTUP_TOOLCHAIN=1.99.1
rustup component add rust-src
rustup target add wasm32-unknown-unknown
cargo build --manifest-path sdk-tree/Cargo.toml -p cargo-horizon-mod --profile fast --locked
tool="$PWD/sdk-tree/target/fast/cargo-horizon-mod"
cd sdk-tree/docs/modding/examples/wasm-hello
"$tool" build --wasm
"$tool" wasm-std linux.wasm
sha256sum linux.wasm
```

Compare the digest to the Linux entry in the inventory. From the NCLR root,
use `python3 scripts/test-wasm-std.py --verifier /path/to/nclr-wasm-verify --linux-guest /path/to/hello_wasm.hmod`
to test registration with this member alone. The default run checks the
unmodified library and rejects a byte-distinct copy with the same exports.
