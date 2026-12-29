use hzr_legacy_runtime::session::{LegacySession, SessionInput};
use hzr_legacy_runtime::software::SoftwareRenderer;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: render_preview <export_dir> <world_dir> <output.png> [seed] [width] [height] [radius] [pitch]");
        std::process::exit(2);
    }
    let export_dir = PathBuf::from(&args[1]);
    let world_dir = PathBuf::from(&args[2]);
    let output = PathBuf::from(&args[3]);
    let seed: i64 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(42);
    let width: u32 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(320);
    let height: u32 = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(180);
    let radius: i32 = args.get(7).and_then(|s| s.parse().ok()).unwrap_or(1);
    let pitch: f32 = args.get(8).and_then(|s| s.parse().ok()).unwrap_or(20.0);
    let mut session = match LegacySession::open(&export_dir, &world_dir, seed) {
        Ok(session) => session,
        Err(error) => {
            eprintln!("open failed: {error}");
            std::process::exit(1);
        }
    };
    session.game.player.pitch = pitch;
    session.step(SessionInput::default());
    let mut renderer = SoftwareRenderer::new(&export_dir);
    let frame = renderer.render_session(&mut session, width, height, radius);
    if let Err(error) = frame.save_png(&output) {
        eprintln!("save failed: {error}");
        std::process::exit(1);
    }
    println!("wrote {} ({}x{})", output.display(), width, height);
}
