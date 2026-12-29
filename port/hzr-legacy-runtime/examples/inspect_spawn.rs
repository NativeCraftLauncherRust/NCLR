use hzr_legacy_runtime::session::LegacySession;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let export = std::path::PathBuf::from(&args[1]);
    let world = std::path::PathBuf::from(&args[2]);
    let seed: i64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(42);
    let mut s = LegacySession::open(&export, &world, seed).unwrap();
    println!("player pos {:?} yaw {} pitch {}", s.game.player.pos, s.game.player.yaw, s.game.player.pitch);
    let px = s.game.player.pos[0].floor() as i32;
    let pz = s.game.player.pos[2].floor() as i32;
    let py = s.game.player.pos[1].floor() as i32;
    for dy in -3..4 {
        let mut top = Vec::new();
        for dz in -2..=2 {
            for dx in -2..=2 {
                let name = s.block_name_at(px+dx, py+dy, pz+dz);
                if name != "air" { top.push(format!("({dx},{dy},{dz})={}", name)); }
            }
        }
        println!("y+{dy}: {}", top.join(" "));
    }
    for (x,z) in [(px, pz)] {
        for y in (py-6..py+8).rev() {
            let b = s.block_name_at(x,y,z);
            let st = s.state_at(x,y,z);
            println!("y={} {} meta={}", y, b, st.meta());
        }
    }
}
