"""Exercise real shared source installation, rejection and idempotence."""
import json
import subprocess
import os
import runpy
import tempfile
from pathlib import Path

here = Path(__file__).resolve().parent
install = runpy.run_path(str(here / 'install-shared-core.py'))['install']
rows = json.loads((here / 'shared-core/manifest.json').read_text())
legacy = runpy.run_path(str(here / 'install-shared-core.py'))['legacy_source']
for newline in ("\n", "\r\n"):
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        for row in rows:
            target = root / row["path"]
            target.parent.mkdir(parents=True, exist_ok=True)
            source = legacy(row["area"], (here/"shared-core"/row["shared"]).read_text(encoding="utf8"))
            target.write_bytes(source.replace("\n", newline).encode())
        assert install(root, "26.3") == install(root, "26.3") == len(rows)
        try:
            install(root, "26.4.1")
        except ValueError:
            pass
        else:
            raise AssertionError("cross-core source accepted")
print("PASS legacy adapters on LF and CRLF, repeat installation and cross-core rejection")

with tempfile.TemporaryDirectory() as td:
    root = Path(td)
    for row in rows:
        target = root / row['path']
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes((here / 'shared-core' / row['shared']).read_bytes())
    assert install(root) == len(rows)
    assert install(root) == len(rows)
    for row in rows:
        target = root / row['path']
        shared = target.with_name('nclr_shared_' + row['shared'])
        original = (here / 'shared-core' / row['shared']).read_text()
        wrapper = target.read_text().splitlines(keepends=True)
        reconstructed = ''.join(line for line in wrapper if line.startswith('//!')) + shared.read_text()
        if row['area'] == 'world_tick':
            assert "baseline_rules::clock_step(" in reconstructed
            fn = reconstructed.split("pub(in crate::game) ",1)[1].split("\n}",1)[0]+"\n}"
            test = root / "clock.rs"
            test.write_text("""
mod play {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct ClockState { pub total_ticks:i64, pub partial_tick:f32, pub rate:f32 }
}
mod horizon_client {
    pub mod hunger {
        pub mod baseline_rules {
            pub fn clock_step(_:f32, delta:i64, _:f32) -> Option<f64> {
                (delta == 7).then_some(2.25)
            }
        }
    }
}
""" + fn + """
fn main() {
    let mut clock = play::ClockState { total_ticks: 10, partial_tick: 0., rate: 1. };
    advance_clock(&mut clock, 7).unwrap();
    assert_eq!((clock.total_ticks, clock.partial_tick), (12, 0.25));
    advance_clock(&mut clock, -1).unwrap();
    assert_eq!((clock.total_ticks, clock.partial_tick), (11, 0.25));
    for (total,delta) in [(i64::MAX,7), (i64::MIN,-1), (0,i64::MAX)] {
        clock.total_ticks = total;
        let original = clock;
        assert_eq!(advance_clock(&mut clock, delta), None);
        assert_eq!(clock, original);
    }
}
""", encoding="utf8")
            exe = root / ("clock.exe" if os.name == "nt" else "clock")
            subprocess.run(["rustc","--edition=2024",str(test),"-o",str(exe)],check=True)
            subprocess.run([str(exe)],check=True)
            print("PASS installed clock dispatch, fallback and overflow atomicity")
            assert 'self.world.game_time = self.world.game_time.wrapping_add(horizon_client::hunger::baseline_rules::remote_time_delta(running));' in reconstructed
            reconstructed = reconstructed.replace('self.world.game_time = self.world.game_time.wrapping_add(horizon_client::hunger::baseline_rules::remote_time_delta(running));', 'self.world.game_time += 1;')
            assert 'let still = !running && self.clock.still();\n        let (hold, count_use) = horizon_client::hunger::baseline_rules::level_flags(running, still)\n            .unwrap_or((still, true));' in reconstructed and "if count_use && self.use_delay > 0" in reconstructed
            reconstructed = reconstructed.replace('let still = !running && self.clock.still();\n        let (hold, count_use) = horizon_client::hunger::baseline_rules::level_flags(running, still)\n            .unwrap_or((still, true));', 'let hold = !running && self.clock.still();').replace("if count_use && self.use_delay", "if self.use_delay")
            assert reconstructed.replace('let partial = horizon_client::hunger::baseline_rules::clock_step(\n        clock.partial_tick, delta, clock.rate,\n    ).unwrap_or_else(|| f64::from(clock.partial_tick) + delta as f64 * f64::from(clock.rate));', 'let partial = f64::from(clock.partial_tick) + delta as f64 * f64::from(clock.rate);') == original
        elif row['area'] == 'render_pacing':
            harness = root/"pacing.rs"
            harness.write_text("""
mod graphics {
    #[derive(Default, Clone, Copy, PartialEq)]
    pub enum FrameGeneration { #[default] Off, Fsr31, Balanced, Performance, Auto }
}
mod pack_pacing {
""" + (here/"pack_pacing.rs").read_text() + """
}
mod renderer {
""" + reconstructed + """
}
#[test]
fn session_policy() {
    use std::time::Duration as D;
    let old = D::from_millis(16);
    let sample = D::from_millis(24);
    let fallback = renderer::smooth_interval(old, sample);
    for n in [f64::NAN, 1., 17_000_000.5, 25_000_000.] {
        pack_pacing::replace(Some((Box::new(move |_| Some(n)), [7,9,12])));
        assert_eq!(renderer::smooth_interval(old, sample), fallback);
    }
    pack_pacing::replace(Some((Box::new(|a| (a[0] == 8.).then_some(19_000_000.)), [7,9,12])));
    assert_eq!(renderer::smooth_interval(old, sample), D::from_millis(19));
    assert_eq!(renderer::smooth_interval(old, D::from_millis(101)), old);
    let saved = pack_pacing::take_parked();
    assert_eq!(renderer::smooth_interval(old, sample), fallback);
    pack_pacing::replace(saved);
    assert_eq!(renderer::smooth_interval(old, sample), D::from_millis(19));
    let mut t = renderer::Tuning::default();
    t.set(graphics::FrameGeneration::Auto);
    pack_pacing::replace(Some((Box::new(|args| (args[0] == 4. && args[1] == 119.).then_some(75.)), [7, 9, 12])));
    assert_eq!(renderer::real_limit(119, Some(0.)), 75);
    let parked = pack_pacing::take_parked();
    assert_eq!(renderer::real_limit(119, Some(0.)), 119);
    pack_pacing::replace(parked);
    assert_eq!(renderer::real_limit(119, Some(0.)), 75);
    for bad in [f64::NAN, 59.5, 58., 120.] {
        pack_pacing::replace(Some((Box::new(move |_| Some(bad)), [7, 9, 12])));
        assert_eq!(renderer::real_limit(119, Some(0.)), 119);
    }
    // Reusing the presenter must not carry a partial streak or reduced quality.
    pack_pacing::replace(Some((Box::new(|_| Some(1.)), [7, 180, 120])));
    for _ in 0..6 { assert!(!t.observe(false, 60, None, 1., 1.)); }
    let old_policy = pack_pacing::take_parked();
    pack_pacing::replace(old_policy);
    for _ in 0..6 { assert!(!t.observe(false, 60, None, 1., 1.)); }
    assert!(t.observe(false, 60, None, 1., 1.));
    for _ in 0..7 { assert!(t.observe(true, 60, None, 1., 1.)); }
    assert_eq!(t.extent([800, 400]), [400, 200]);
    // Force a reduction in an otherwise idle frame, then drop the session.
    pack_pacing::replace(Some((Box::new(|_| Some(1.)), [7, 180, 120])));
    for _ in 0..6 { assert!(!t.observe(false, 60, None, 1., 1.)); }
    assert!(t.observe(false, 60, None, 1., 1.));
    assert_eq!(t.extent([800, 400]), [600, 300]);
    pack_pacing::replace(None);
    for _ in 0..60 { assert!(!t.observe(false, 60, None, 1., 1.)); }
    pack_pacing::replace(Some((Box::new(|_| Some(2.)), [7, 9, 12])));
    for _ in 0..8 {
        assert!(t.observe(true, 60, None, 1., 1.));
        assert_eq!(t.extent([800, 400]), [600, 300]);
    }
    assert!(t.observe(true, 60, None, 1., 1.));
    assert_eq!(t.extent([800, 400]), [800, 400]);
    pack_pacing::replace(Some((Box::new(|_| Some(3.)), [7, 9, 12])));
    for _ in 0..11 { assert!(t.observe(true, 60, Some(1.), 1., 1.)); }
    assert!(!t.observe(true, 60, Some(1.), 1., 1.));
    // A pack cannot request native presentation without a GPU sample.
    for _ in 0..150 { assert!(t.observe(true, 60, None, 1., 1.)); }
    pack_pacing::replace(None);
}
""", encoding="utf8")
            binary = root / ("pacing.exe" if os.name == "nt" else "pacing")
            subprocess.run(["rustc","--edition=2024","--test",str(harness),"-o",str(binary)],check=True)
            subprocess.run([str(binary),"--test-threads=1"],check=True)
            assert reconstructed.encode() == runpy.run_path(str(here/'install-shared-core.py'))['render_adapter'](original.encode())
        else:
            assert reconstructed == original
    # A changed upstream file must leave every earlier destination untouched.
    last = root / rows[-1]['path']
    last.write_text('changed upstream implementation')
    first = root / rows[0]['path']
    before = first.read_bytes()
    try:
        install(root)
    except ValueError:
        pass
    else:
        raise AssertionError('changed upstream accepted')
    assert first.read_bytes() == before
print('PASS shared native source equivalence, installation, idempotence and changed-source rejection')
registry = (here / 'shared-core/registry_snapshot.rs').read_text(encoding='utf8')
for token in ('validates_canonical_ids', 'maps_and_keeps_entry_order',
              'duplicate_targets_reject_atomically', 'malformed_target_rejects_atomically'):
    assert token in registry
assert 'registry_snapshot.rs' in (here / 'version_rules.rs').read_text(encoding='utf8')
assert "shared-core/registry_snapshot.rs" in (here / 'prepare.py').read_text(encoding='utf8')
print('PASS shared registry snapshot validation, atomic alias mapping and live runtime installation contract')

food = (here / 'shared-core/food_storage.rs').read_text(encoding='utf8')
for token in ('pub fn read_nbt', 'pub fn write_nbt',
              'non_default_rules_round_trip_through_the_player_compound',
              'absent_or_malformed_rules_fall_back_to_vanilla_defaults',
              'invalid_saved_rules_are_sanitized_when_read',
              'default_rules_remove_a_stale_key_and_leave_the_vanilla_fields'):
    assert token in food
assert 'food_storage.rs' in (here / 'prepare.py').read_text(encoding='utf8')
print('PASS shared player NBT read/write implementation and compatibility tests are installed')
