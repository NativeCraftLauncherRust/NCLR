# NCLR Mods client integration

## Format and loader evidence for the Registry

- Remote NCLR `main` reviewed at `7171c9e47265fbb3726c5ae6b688c32614a89f48`, with Horizon pinned at `69ab572dbd1bf2f2924a424f791014e09d9d0b50` by `scripts/prepare-horizon.sh`. The engine target is Minecraft `26.3` (`horizon-core/src/version.rs`).
- Horizon `horizon-mod-package/src/manifest.rs` defines `.hmod` as a ZIP with root `horizon-mod.toml`, and root `mod.wasm` when the manifest declares `[wasm]`. The WASM smoke ZIP also carries `Cargo.toml`, `Cargo.lock`, `README.md`, and `src/lib.rs`. Source and permitted resources in a genuine archive are valid. A content-only manifest can omit WASM. The iOS community installer excludes native Rust source bundles that require a separately compiled game.
- The manifest requires `id`, `name`, `version`, `api`, and `capabilities`. `description`, `authors`, `license`, `license_url`, `homepage`, `issues` and `side` are supported. Internal IDs are 1–64 ASCII `a-z0-9_` characters with a reserved-name check, and the loader requires the exact `api = "0.2"` for this pin. `touch_controller`, `threed_backpack`, and `wasm_smoke` retain their literal IDs. The Registry may use its own stable project ID.
- `[wasm]` uses a lowercase 128-character `sha512` for the inner `mod.wasm` and a nonempty `toolchain`. It also supports `linked` (dependency IDs to inner SHA-512) and optional `built_with`. The loader caps the module at 64 MiB and checks the hash, component shape and required exports. The file served by Registry has a separate full-archive SHA-256. iOS uses Wasmtime’s Pulley64 interpreter and its bundled standard library. The manifest’s capabilities are declarations.
- `ios/main_l1.m` is the full launcher. The release wrapper, GitHub Actions, CircleCI, and Codemagic explicitly pass `ios/Info-launcher.plist`, which already declares `nclr`. Direct `ios/build.sh` uses `ios/Info.plist` by default. Both plists now register the scheme, and `NCLRSceneDelegate` handles cold and warm links. The original file importer remains in `NCLRModsController` and `NCLRStore`. `horizon_ios_run(..., Documents)` reads packages from `Documents/horizon-mods` and switches from `Documents/horizon-mods.txt`.


## Build configuration

Set `NCLR_REGISTRY_PUBLIC_KEY` to the Registry team's raw, 32-byte Ed25519 public key encoded as unpadded base64url. The build puts it in `NCLRCommunityRegistryPublicKey` in the signed app bundle. The Registry keeps the signing key independently. A build with an absent or malformed public key cannot read or install community releases.

The default source is `https://raw.githubusercontent.com/NativeCraftLauncherRust/NCLR-ModRegistry/index/index/root.json`, independent of the website. An operator can set `NCLR_REGISTRY_ROOT_URL` to a trusted HTTPS mirror of the Registry root and `NCLR_REGISTRY_MIN_REVISION` to a known published revision to protect first use from older snapshots. GitHub Actions reads these names as repository variables. Local and other CI builds pass them in the environment.

## Client behavior

- The Mods page opens a searchable native browser with categories, a compatibility filter, project details, release selection, local versions and newer stable versions. A website link opens `nclr://mods/<projectId>?version=<version>`, where the version is optional. A link can select a project and scroll to a version. Downloading and installing always require confirmation in the launcher.
- Rust verifies the detached signature over the decoded root payload. It checks exact descriptor paths, hashes and sizes, then activates the plain JSON catalog and revocations together. The private checkpoint remembers the highest accepted revision and its signed payload digest. At startup the client verifies the cached documents again. A failed refresh preserves browsing from the last verified snapshot. Installation requires a successful refresh before downloading and again before changing the installed package.
- Compatibility checks use the compiled Minecraft target and Horizon manifest API, the release platform and client side, and the presence of a bundled WASM standard library. The community installer also applies active dependency and conflict rules and validates with Horizon’s package reader. Runtime linking, execution and behavior are verified by the engine at game launch.
- Downloads use the release and same-hash mirrors in the signed catalog. The client streams them to private staging, bounds transfer size and duration, and checks the full SHA-256 again while preparing the final file. It checks ZIP paths, entry types, expansion size, native manifest metadata and the WASM member before atomically writing `Documents/horizon-mods/<internalId>.hmod`. Updates require the old canonical file to match a previously signed release. The Mods page controls enablement and warns about installed revoked releases.
- Root rollback protection persists across ordinary relaunches. A reinstall or app-container restore can remove the recent local checkpoint. A minimum revision set by the build supplies a floor for first use.

## Verification

Prepare a workspace in the client clone and run the host suite. The fixture and cross-Registry tests are opt-in. The fixture must point to a locally built `wasm_smoke.hmod`. To exercise the Registry producer, set `NCLR_COMMUNITY_TEST_INDEX` to a locally generated test-index directory with its temporary public key in `public-key.txt`.

```sh
HORIZON_DIR="$PWD/.local/horizon" bash scripts/prepare-horizon.sh
cargo test --manifest-path .local/horizon/Cargo.toml --profile fast -p hzr-community --lib
cargo test --manifest-path .local/horizon/Cargo.toml --profile fast -p hzr-community --lib real_wasm_smoke_fixture -- --ignored
CLANG_MODULE_CACHE_PATH="$PWD/.local/clang-cache" bash scripts/check-launcher-source.sh --compile
```

The host tests and source compilation do not exercise iOS navigation or engine startup on a device. The production public key and signed index are needed for a live end-to-end acceptance run.
