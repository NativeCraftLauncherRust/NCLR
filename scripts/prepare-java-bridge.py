#!/usr/bin/env python3
"""Prepare the pinned Horizon Java Bridge in an existing Horizon development tree."""

import argparse
import filecmp
import os
import shutil
import subprocess
import tarfile
import tempfile
from io import BytesIO
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
UPSTREAM = "https://github.com/iaxivers/horizon-java-bridge.git"
REVISION = "99e8ba80497e0515909af4601a4b078020034d2c"
VENDOR = ROOT / "vendor/horizon-java-bridge"
CRATE = Path("crates/horizon-jvm")
MEMBER = '    "crates/horizon-jvm",\n'
# The engine's own files this port adds, and the bridge files it carries beyond
# the pinned upstream and the overlay patch.
ENGINE_FILES = (
    (Path("crates/horizon-client/src/java_server_tick.rs"), "java_server_tick.rs"),
    (Path("crates/horizon-client/src/game/native_hooks/java_server_tick.rs"),
     "hook_java_server_tick.rs"),
)
EXTRA_JAVA_FILES = (
    (Path("java/platform/dev/horizonlab/platform/HorizonImageOps.java"),
     "HorizonImageOps.java"),
    (Path("java/platform/dev/horizonlab/platform/PngImage.java"),
     "PngImage.java"),
)
JAVA_EDITS = (
    (Path("java/platform/dev/horizonlab/platform/HorizonGraphics.java"),
     "        JsonObject o = op(\"blit\");\n"
     "        o.addProperty(\"texture\", texture.toString());",
     "        JsonObject o = op(\"blit\");\n"
     "        if (modsOnly && drawnByModNow()) {\n"
     "            String image = HorizonImageOps.add(texture.toString(), u / texW, (u + uw) / texW,\n"
     "                    v / texH, (v + vh) / texH, imagesSent, ops);\n"
     "            if (image != null) o.addProperty(\"image\", image);\n"
     "        }\n"
     "        o.addProperty(\"texture\", texture.toString());"),
    (Path("java/platform/dev/horizonlab/platform/HorizonGraphics.java"),
     "            JsonObject o = op(\"blit\");\n"
     "            o.addProperty(\"texture\", texture);\n"
     "            o.addProperty(\"x0\", x0);",
     "            JsonObject o = op(\"blit\");\n"
     "            if (modsOnly && drawnByModNow()) {\n"
     "                String image = HorizonImageOps.add(texture, u0, u1, v0, v1, imagesSent, ops);\n"
     "                if (image != null) o.addProperty(\"image\", image);\n"
     "            }\n"
     "            o.addProperty(\"texture\", texture);\n"
     "            o.addProperty(\"x0\", x0);"),
    (Path("java/platform/dev/horizonlab/platform/HorizonClient.java"),
     "    public static void input(String uuid, String json) {",
     "    /** The UUID of the player whose client runs now (a bind input's player), or null. */\n"
     "    public static String mainPlayer() {\n"
     "        var player = minecraft == null ? null : serverPlayer(minecraft.player);\n"
     "        if (player == null && minecraft != null) {\n"
     "            var all = HorizonServer.players();\n"
     "            if (all.size() == 1) player = all.get(0);\n"
     "        }\n"
     "        return player == null ? null : player.getUUID().toString();\n"
     "    }\n\n"
     "    public static void input(String uuid, String json) {"),
    (Path("java/platform/dev/horizonlab/platform/HorizonClient.java"),
     "            java.awt.image.BufferedImage image = javax.imageio.ImageIO.read(in);\n"
     "            int cell = image.getWidth() / 16;",
     "            PngImage image = PngImage.read(in);\n"
     "            int cell = image.width / 16;"),
    (Path("java/platform/dev/horizonlab/platform/HorizonClient.java"),
     "if ((image.getRGB(cx + x, cy + y) >>> 24) != 0) {",
     "if ((image.argb(cx + x, cy + y) >>> 24) != 0) {"),
    (Path("java/platform/dev/horizonlab/platform/HorizonTextures.java"),
     "                    var image = javax.imageio.ImageIO.read(in);\n"
     "                    if (image != null) {\n"
     "                        width = image.getWidth();\n"
     "                        height = image.getHeight();\n"
     "                    }",
     "                    var image = PngImage.read(in);\n"
     "                    width = image.width;\n"
     "                    height = image.height;"),
    (Path("java/platform/dev/horizonlab/platform/HorizonTextures.java"),
     "            var image = javax.imageio.ImageIO.read(in);\n"
     "            if (image == null) return null;\n"
     "            int w = image.getWidth(), h = image.getHeight();",
     "            var image = PngImage.read(in);\n"
     "            int w = image.width, h = image.height;"),
    (Path("java/platform/dev/horizonlab/platform/HorizonTextures.java"),
     "                    int argb = image.getRGB(x, y);",
     "                    int argb = image.argb(x, y);"),
    (Path("java/platform/dev/horizonlab/platform/HorizonSprites.java"),
     "                    var image = javax.imageio.ImageIO.read(in);\n"
     "                    if (image != null) {\n"
     "                        width = image.getWidth();\n"
     "                        height = image.getHeight();\n"
     "                    }",
     "                    var image = PngImage.read(in);\n"
     "                    width = image.width;\n"
     "                    height = image.height;"),
    (Path("java/platform/dev/horizonlab/platform/HorizonEntityRender.java"),
     "        java.awt.image.BufferedImage image = null;\n"
     "        try (var in = loader.getResourceAsStream(file)) {\n"
     "            if (in != null) image = javax.imageio.ImageIO.read(in);\n"
     "        }",
     "        PngImage image = null;\n"
     "        try (var in = loader.getResourceAsStream(file)) {\n"
     "            if (in != null) image = PngImage.read(in);\n"
     "        }"),
    (Path("java/platform/dev/horizonlab/platform/HorizonEntityRender.java"),
     "                    image = javax.imageio.ImageIO.read(in);",
     "                    image = PngImage.read(in);"),
    (Path("java/platform/dev/horizonlab/platform/HorizonEntityRender.java"),
     "        if (image == null) return null;\n"
     "        int w = image.getWidth(), h = image.getHeight();",
     "        if (image == null) return null;\n"
     "        int w = image.width, h = image.height;"),
    (Path("java/platform/dev/horizonlab/platform/HorizonEntityRender.java"),
     "                int argb = image.getRGB(x, y);",
     "                int argb = image.argb(x, y);"),
)
ENGINE_EDITS = (
    (Path("crates/horizon-client/src/client_lib.rs"),
     "pub mod join_seq;", "pub mod java_server_tick;\npub mod join_seq;"),
    (Path("crates/horizon-client/src/game/world/levels.rs"),
     "            self.native_lifecycle_server_tick_end(paused);\n        }\n        Ok(())",
     "            self.native_lifecycle_server_tick_end(paused);\n        }\n"
     "        self.java_server_tick(server, running.is_some());\n        Ok(())"),
    (Path("crates/horizon-client/src/game.rs"),
     "    world_root: PathBuf,\n    carrier_retention_snapshot",
     "    world_root: PathBuf,\n"
     "    /// Server ticks handed to the Java mod bridge, when one is installed.\n"
     "    java_tick: i64,\n    java_chat: Vec<(String, String)>,\n"
     "    java_block_breaks: Vec<horizon_client::java_server_tick::JavaBlockBreak>,\n"
     "    java_world_revision: i64,\n"
     "    java_hud_frame: Option<String>,\n"
     "    java_hud_images: std::collections::BTreeMap<String, (u32, u32, Vec<u8>)>,\n"
     "    carrier_retention_snapshot"),
    (Path("crates/horizon-client/src/game.rs"),
     "        world_root: PathBuf::new(),",
     "        world_root: PathBuf::new(),\n        java_tick: 0,\n        java_chat: Vec::new(),\n"
     "        java_block_breaks: Vec::new(),\n        java_world_revision: 0,\n"
     "        java_hud_frame: None,\n        java_hud_images: std::collections::BTreeMap::new(),"),
    (Path("crates/horizon-client/src/game/network/lan/mod.rs"),
     "        let conn = g.conn;\n        self.detect_rate_spam(conn, false);",
     "        let conn = g.conn;\n        self.java_player_chatted(sender, text);\n"
     "        self.detect_rate_spam(conn, false);"),
    (Path("crates/horizon-client/src/game.rs"),
     "        let broken = state;\n        let facts = self.res.facts().get(state).clone();",
     "        use horizon_client::java_server_tick::JavaBreakResult;\n"
     "        let (java_break, java_request) = self.java_before_player_break(pos, state);\n"
     "        match java_break {\n"
     "            JavaBreakResult::Cancel => return Ok(false),\n"
     "            JavaBreakResult::Handled => return Ok(self.world.block(pos[0], pos[1], pos[2]) != state),\n"
     "            _ if java_request.is_some() && self.world.block(pos[0], pos[1], pos[2]) != state => return Ok(false),\n"
     "            _ => {}\n"
     "        }\n"
     "        let broken = state;\n        let facts = self.res.facts().get(state).clone();"),
    (Path("crates/horizon-client/src/game.rs"),
     "        self.pending.clear(pos);\n        self.process_level_events()?;\n        Ok(removed)",
     "        self.pending.clear(pos);\n        self.process_level_events()?;\n"
     "        if removed && let Some(request) = java_request {\n"
     "            self.java_player_broke_block(request, state, matches!(java_break, JavaBreakResult::ContinueWithCallback));\n"
     "        }\n"
     "        Ok(removed)"),
    (Path("crates/horizon-client/src/game.rs"),
     "        // Vanilla's confirmation replaces the dialog as the screen.",
     "        self.draw_java_hud(&mut batch);\n"
     "        // Vanilla's confirmation replaces the dialog as the screen."),
    (Path("crates/horizon-client-render/src/hud/pictures.rs"),
     "impl HudRenderer {",
     "impl HudBatch {\n"
     "    pub fn picture_rgba(\n"
     "        &mut self,\n"
     "        atlas: &HudAtlas,\n"
     "        name: &str,\n"
     "        width: u32,\n"
     "        height: u32,\n"
     "        pixels: &[u8],\n"
     "        x: f32,\n"
     "        y: f32,\n"
     "        w: f32,\n"
     "        h: f32,\n"
     "        uv: [f32; 4],\n"
     "        tint: u32,\n"
     "    ) {\n"
     "        if width == 0\n"
     "            || height == 0\n"
     "            || pixels.len() != width as usize * height as usize * 4\n"
     "        {\n"
     "            return;\n"
     "        }\n"
     "        let picture = {\n"
     "            let mut cache = atlas\n"
     "                .pictures\n"
     "                .lock()\n"
     "                .unwrap_or_else(|error| error.into_inner());\n"
     "            let existing = cache\n"
     "                .entries\n"
     "                .get(name)\n"
     "                .and_then(|entry| entry.as_ref())\n"
     "                .and_then(|weak| weak.upgrade());\n"
     "            if let Some(picture) = existing {\n"
     "                picture\n"
     "            } else {\n"
     "                static NEXT: AtomicU64 = AtomicU64::new(1);\n"
     "                let picture = Arc::new(Picture {\n"
     "                    id: NEXT.fetch_add(1, Ordering::Relaxed),\n"
     "                    width,\n"
     "                    height,\n"
     "                    pixels: pixels.to_vec(),\n"
     "                    flags: TextureFlags::default(),\n"
     "                });\n"
     "                cache.entries.insert(name.into(), Some(Arc::downgrade(&picture)));\n"
     "                picture\n"
     "            }\n"
     "        };\n"
     "        let start = self.vertices.len();\n"
     "        self.rect_uv(\n"
     "            x,\n"
     "            y,\n"
     "            w,\n"
     "            h,\n"
     "            Rect {\n"
     "                u0: uv[0],\n"
     "                v0: uv[2],\n"
     "                u1: uv[1],\n"
     "                v1: uv[3],\n"
     "                w: width,\n"
     "                h: height,\n"
     "            },\n"
     "            tint,\n"
     "        );\n"
     "        self.blend_since(start, Blend::Picture(picture.id));\n"
     "        if !self.pictures.iter().any(|known| known.id == picture.id) {\n"
     "            self.pictures.push(picture);\n"
     "        }\n"
     "    }\n"
     "}\n\n"
     "impl HudRenderer {"),
    (Path("crates/horizon-client/src/game.rs"),
     "    carrier_retention_snapshot: Vec<(u128, u32)>,\n",
     "    carrier_retention_snapshot: Vec<(u128, u32)>,\n"
     "    /// The local player's open Java mod screen (their UUID): its input is theirs now.\n"
     "    java_screen: Option<String>,\n"
     "    /// Where that screen's mouse is, in its GUI pixels.\n"
     "    java_screen_cursor: (f32, f32),\n"
     "    /// Whether a press on that screen is held (a drag reads the moves).\n"
     "    java_screen_down: bool,\n"
     ""),
    (Path("crates/horizon-client/src/game.rs"),
     "        java_hud_images: std::collections::BTreeMap::new(),\n"
     "            carrier_retention_snapshot: Vec::new(),",
     "        java_hud_images: std::collections::BTreeMap::new(),\n"
     "        java_screen: None,\n"
     "        java_screen_cursor: (-1.0, -1.0),\n"
     "        java_screen_down: false,\n"
     "            carrier_retention_snapshot: Vec::new(),"),
    (Path("crates/horizon-client/src/game.rs"),
     "    fn handle_window_event_inner(&mut self, event_loop: &dyn EventLoopCtl, mut event: WindowEvent) {\n"
     "        let pressed = match &event {",
     "    fn handle_window_event_inner(&mut self, event_loop: &dyn EventLoopCtl, mut event: WindowEvent) {\n"
     "        // An open Java mod screen takes the input a window's screen would.\n"
     "        if self.java_screen_event(&event) {\n"
     "            return;\n"
     "        }\n"
     "        // A mod's key binding hears a key while playing (its screen would have taken it).\n"
     "        self.java_bound_key_event(&event);\n"
     "        let pressed = match &event {"),
    (Path("crates/horizon-client/src/game/interface/pointer_capture.rs"),
     "    pub(super) fn gui_takes_touch(&self) -> bool {\n"
     "        self.screen != Screen::Playing",
     "    pub(super) fn gui_takes_touch(&self) -> bool {\n"
     "        self.screen != Screen::Playing\n"
     "            // A mod's screen is a GUI too: fingers click it, the touch controls stay away.\n"
     "            || self.java_screen.is_some()"),
    (Path("crates/horizon-client/src/game.rs"),
     "    java_screen_down: bool,\n",
     "    java_screen_down: bool,\n"
     "    /// The scancodes the mods' key bindings use, read once from the bridge.\n"
     "    java_bound_keys: Option<Vec<i32>>,\n"
     "    /// The player whose client runs now: a bind input goes to them.\n"
     "    java_local_uuid: Option<String>,\n"),
    (Path("crates/horizon-client/src/game.rs"),
     "            carrier_retention_snapshot: Vec::new(),\n",
     "            carrier_retention_snapshot: Vec::new(),\n"
     "        java_bound_keys: None,\n"
     "        java_local_uuid: None,\n"),
)
BRIDGE_FILES = (Path("src/server_protocol.rs"),)
def git(directory, *args, capture=False):
    return subprocess.run(
        ["git", "-C", directory, *args], check=True,
        stdout=subprocess.PIPE if capture else None,
    ).stdout


def same_tree(left, right):
    names = {path.relative_to(left) for path in left.rglob("*")}
    if names != {path.relative_to(right) for path in right.rglob("*")}:
        return False
    for name in names:
        source, destination = left / name, right / name
        if destination.is_symlink() or source.is_dir() != destination.is_dir():
            return False
        if source.is_file() and not filecmp.cmp(source, destination, shallow=False):
            return False
    return True


def prepare(workspace, upstream):
    manifest = workspace / "Cargo.toml"
    java = workspace / "crates/horizon-prepare/src/java.rs"
    if not (workspace / "crates/horizon-ios/Cargo.toml").is_file():
        raise ValueError("Prepare the NCLR Horizon tree first")
    manifest_text = manifest.read_text()
    if MEMBER not in manifest_text:
        if not manifest_text.startswith("[workspace]\n") or "members = [\n" not in manifest_text:
            raise ValueError("Unsupported Horizon workspace manifest")
        manifest_text = manifest_text.replace("members = [\n", "members = [\n" + MEMBER, 1)
    java_text = java.read_text()
    for function in ("real_path", "without_verbatim"):
        private = f"\nfn {function}("
        public = f"\npub fn {function}("
        if public in java_text:
            continue
        if java_text.count(private) != 1:
            raise ValueError(f"Unsupported Horizon path helper: {function}")
        java_text = java_text.replace(private, public)

    with tempfile.TemporaryDirectory(prefix="nclr-java-bridge-", dir=workspace.parent) as temporary:
        stage = Path(temporary)
        if upstream is None:
            upstream = stage / "upstream"
            upstream.mkdir()
            git(upstream, "init", "-q")
            git(upstream, "fetch", "--depth", "1", UPSTREAM, REVISION)
        archive = git(upstream, "archive", REVISION, str(CRATE), capture=True)
        with tarfile.open(fileobj=BytesIO(archive), mode="r:") as source:
            source.extractall(stage, filter="data")
        git(stage, "init", "-q")
        git(stage, "apply", str(VENDOR / "ios.patch"))
        compiler = stage / CRATE / "java/nclr/NCLRPlatformCompiler.java"
        compiler.parent.mkdir()
        shutil.copyfile(ROOT / "scripts/java-runtime/NCLRPlatformCompiler.java", compiler)
        shutil.copyfile(VENDOR / "LICENSE", stage / CRATE / "LICENSE")
        # The host check that the release's smoke mod loads in Fabric.
        shutil.copyfile(VENDOR / "smoke_mod.rs", stage / CRATE / "tests/smoke_mod.rs")
        # The bridge's side of the game's server tick: beyond the pinned upstream.
        for relative in BRIDGE_FILES:
            shutil.copyfile(VENDOR / relative.name, stage / CRATE / relative)
        for relative, name in EXTRA_JAVA_FILES:
            destination = stage / CRATE / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(VENDOR / "engine" / name, destination)
        for relative, before, after in JAVA_EDITS:
            apply_edit(stage / CRATE / relative, before, after, relative)

        target = workspace / CRATE
        if target.is_symlink() or (target.exists() and not same_tree(stage / CRATE, target)):
            raise ValueError(f"{target} has changes or uses a different port. Prepare a new tree.")
        if not target.exists():
            os.rename(stage / CRATE, target)
        if java.read_text() != java_text:
            java.write_text(java_text)
        if manifest.read_text() != manifest_text:
            manifest.write_text(manifest_text)

    # The engine's side of that tick.
    # The hook module and its call site have different file names in the tree.
    for relative, name in ENGINE_FILES:
        destination = workspace / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(VENDOR / "engine" / name, destination)
    for relative, before, after in ENGINE_EDITS:
        apply_edit(workspace / relative, before, after, relative)


def apply_edit(path, before, after, relative):
    """Make one named edit in an engine or bridge file, once."""
    text = path.read_text()
    if after in text:
        return
    if text.count(before) != 1:
        raise ValueError(f"{relative}: this tree does not have the place {before!r} once")
    path.write_text(text.replace(before, after, 1))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("workspace", type=Path, help="prepared NCLR Horizon tree")
    parser.add_argument("--upstream", type=Path, help="local Git repository holding the pinned ref")
    args = parser.parse_args()
    try:
        prepare(args.workspace.resolve(), args.upstream.resolve() if args.upstream else None)
    except (OSError, subprocess.CalledProcessError, tarfile.TarError, ValueError) as error:
        parser.exit(1, f"Java Bridge preparation failed: {error}\n")
    print(f"Prepared Horizon Java Bridge {REVISION} in {args.workspace}")


if __name__ == "__main__":
    main()
