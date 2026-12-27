"""Install reviewed common native implementations in either prepared engine tree."""
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent / 'shared-core'


TREND = b"""let decision = crate::pack_pacing::decision(active, self.level, budget, gpu.is_some(), work, frame);
        // A concurrent swap must not apply the incoming policy to an old streak.
        if crate::pack_pacing::revision() != self.revision {
            return active;
        }
        let trend = match decision.map(|d| d.0) {
            Some(0) => Trend::Hold,
            Some(1) => Trend::Reduce,
            Some(2) => Trend::Improve,
            Some(3) => Trend::Native,
            _ => if !active {"""


def render_adapter(body):
    original = b"    (hz as f32 / (1.0 + ratio)).floor() as u32"
    if body.count(original) != 1:
        raise ValueError("unexpected real frame limit")
    body = body.replace(original, b"""    crate::pack_pacing::real_limit(hz, ratio)
        .unwrap_or_else(|| (hz as f32 / (1.0 + ratio)).floor() as u32)""")
    guard = b"    if sample > Duration::from_millis(100) {"
    if body.count(guard) != 1:
        raise ValueError("unexpected frame stall guard")
    body = body.replace(guard, b"""    if let Some(dt) = crate::pack_pacing::raw_interval(previous, sample) {
        return dt;
    }
""" + guard)
    smooth = b"    previous.mul_f32(0.8) + sample.mul_f32(0.2)"
    if body.count(smooth) != 1:
        raise ValueError("unexpected frame interval smoother")
    body = body.replace(smooth, b"""    crate::pack_pacing::interval(previous, sample)
        .unwrap_or_else(|| previous.mul_f32(0.8) + sample.mul_f32(0.2))""")
    body = body.replace(b"    streak: u32,", b"    streak: u32,\n    revision: u64,")
    body = body.replace(b"        if self.mode != Mode::Auto || hz == 0 {", b"""        let revision = crate::pack_pacing::revision();
        if self.revision != revision {
            self.revision = revision;
            self.streak = 0;
            self.trend = Trend::Hold;
            if self.mode == Mode::Auto {
                self.level = 1;
            }
        }
        if self.mode != Mode::Auto || hz == 0 {""")
    for frames in (30, 180, 120):
        guard = f"self.streak >= {frames} =>".encode()
        if body.count(guard) != 1:
            raise ValueError("unexpected frame trend guard")
        body = body.replace(guard, f"self.streak >= decision.map_or({frames}, |d| d.1) =>".encode())
    return body.replace(b"let trend = if !active {", TREND).replace(
        b"        };\n        if self.trend != trend", b"        }\n        };\n        if self.trend != trend")


def legacy_source(area, source):
    # Keep 26.3's negative-zero clamp, FoodWorld ABI, chat and view settings.
    if area == "world_simulation":
        source = source[:source.index("/// `java.lang.Math.clamp`")] + source[source.index("fn clamp("):]
        source = source.replace("    min(max(v, lo), hi)", "    if v < lo { lo } else { min(v, hi) }")
        return source.replace("can_heal_naturally", "is_hurt").replace("heal_naturally", "heal")
    if area == "network_state_machine":
        return source[:source.index("        // The widget's receiving filter")] + source[source.index("        let polled = self.poll_remote_events"):]
    if area == "world_tick":
        return source.replace("self.settings.terrain_view()", "self.settings.render_distance")
    return source


def install(root, core="26.4.1"):
    if core not in ("26.3", "26.4.1"):
        raise ValueError("unsupported shared core")
    root = Path(root)
    plan = []
    for row in json.loads((HERE / 'manifest.json').read_text(encoding='utf8')):
        target = root / row['path']
        shared = target.with_name('nclr_shared_' + row['shared'])
        data = (HERE / row['shared']).read_bytes().replace(b'\r\n', b'\n')
        # Original source equality is a review gate. Never overwrite a newer
        # upstream implementation or quietly leave a partial shared install.
        if hashlib.sha256(data).hexdigest() != row['sha256']:
            raise ValueError('shared source changed without review: ' + row['area'])
        expected = row
        if core == "26.3" and "legacy" in row:
            data = legacy_source(row["area"], data.decode()).encode()
            expected = row["legacy"]
            if hashlib.sha256(data).hexdigest() != expected["sha256"]:
                raise ValueError("legacy source digest mismatch: " + row["area"])
        wrapper = ('// Shared implementation installed by NCLR.\n'
                   'include!("' + shared.name + '");\n').encode()
        lines = data.decode().splitlines(keepends=True)
        docs = []
        while lines and lines[0].startswith('//!'):
            docs.append(lines.pop(0))
        wrapper = ''.join(docs).encode() + wrapper
        body = ''.join(lines).encode()
        if row["area"] == "render_pacing":
            body = render_adapter(body)
        if row["area"] == "world_tick":
            body = body.replace(b'let partial = f64::from(clock.partial_tick) + delta as f64 * f64::from(clock.rate);', b'let partial = horizon_client::hunger::baseline_rules::clock_step(\n        clock.partial_tick, delta, clock.rate,\n    ).unwrap_or_else(|| f64::from(clock.partial_tick) + delta as f64 * f64::from(clock.rate));')
            body = body.replace(b'let hold = !running && self.clock.still();', b'let still = !running && self.clock.still();\n        let (hold, count_use) = horizon_client::hunger::baseline_rules::level_flags(running, still)\n            .unwrap_or((still, true));')
            body = body.replace(b'if self.use_delay > 0', b'if count_use && self.use_delay > 0')
            body = body.replace(b'self.world.game_time += 1;', b'self.world.game_time = self.world.game_time.wrapping_add(horizon_client::hunger::baseline_rules::remote_time_delta(running));')
        current = target.read_bytes().replace(b'\r\n', b'\n')
        if current != wrapper and hashlib.sha256(current).hexdigest() != expected['sha256']:
            raise ValueError('review changed native implementation: ' + row['path'])
        if hashlib.sha256(body).hexdigest() != expected['content_sha256']:
            raise ValueError('shared content digest mismatch: ' + row['area'])
        if shared.exists() and shared.read_bytes().replace(b'\r\n', b'\n') != body and not (
                row["area"] in ("world_tick", "render_pacing") and current == wrapper and (
                    shared.read_bytes().replace(b'\r\n', b'\n') == data or
                    hashlib.sha256(shared.read_bytes().replace(b'\r\n', b'\n')).hexdigest() in (expected.get("previous_sha256"), expected.get("prior_limit_sha256"), expected.get("prior_interval_sha256"), expected.get("prior_session_sha256")))):
            raise ValueError('conflicting shared implementation: ' + str(shared))
        plan.append((target, shared, wrapper, body))
    for target, shared, wrapper, data in plan:
        shared.write_bytes(data)
        target.write_bytes(wrapper)
    return len(plan)


if __name__ == '__main__':
    import sys
    print('Installed', install(Path(sys.argv[1])), 'shared native implementations')
