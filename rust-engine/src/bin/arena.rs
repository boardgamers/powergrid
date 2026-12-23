use pg_engine::arena::{ArenaConfig, run_arena};

fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let fast_bid = raw_args.iter().any(|a| a == "--fastbid");
    let mut nn_weights_path: Option<String> = None;
    let mut v3_weights_path: Option<String> = None;
    let mut variant = "recharged".to_string();
    let mut deck = "standard".to_string();
    let mut args: Vec<String> = Vec::new();
    let mut i = 0;
    while i < raw_args.len() {
        if raw_args[i] == "--fastbid" {
            i += 1;
        } else if raw_args[i] == "--nn" && i + 1 < raw_args.len() {
            nn_weights_path = Some(raw_args[i + 1].clone());
            i += 2;
        } else if raw_args[i] == "--v3" && i + 1 < raw_args.len() {
            v3_weights_path = Some(raw_args[i + 1].clone());
            i += 2;
        } else if raw_args[i] == "--variant" && i + 1 < raw_args.len() {
            variant = raw_args[i + 1].clone();
            i += 2;
        } else if raw_args[i] == "--deck" && i + 1 < raw_args.len() {
            deck = raw_args[i + 1].clone();
            i += 2;
        } else {
            args.push(raw_args[i].clone());
            i += 1;
        }
    }
    let map = args.first().cloned().unwrap_or_else(|| "all28".to_string());
    let num_seeds: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(56);
    let bots: Vec<String> = if args.len() > 2 {
        args[2..].to_vec()
    } else {
        vec![
            "value".to_string(),
            "engine".to_string(),
            "engine".to_string(),
            "engine".to_string(),
        ]
    };

    let cfg = ArenaConfig {
        map,
        num_players: bots.len(),
        variant,
        fast_bid,
        deck,
        num_seeds,
        seat_rotated: true,
        bots,
        custom_weights: None,
        nn_weights_path,
        v3_weights_path,
    };

    let report = run_arena(&cfg);
    println!(
        "Arena [{} | {}p | {} | fastBid={}]: {}/{} ended ({} moves) in {:.2}s ({:.1} games/sec)",
        report.map,
        report.num_players,
        report.variant,
        report.fast_bid,
        report.ended_games,
        report.total_games,
        report.total_moves,
        report.elapsed_secs,
        report.games_per_sec
    );
    println!(
        "{:<4} {:<20} {:>8} {:>8} {:>9} {:>8} {:>8} {:>10}",
        "Slot", "Bot", "WinRate", "AvgRank", "Powered", "Cities", "Money", "BuildStall"
    );
    for b in &report.bots {
        println!(
            "{:<4} {:<20} {:>7.1}% {:>8.2} {:>9.2} {:>8.2} {:>8.1} {:>9.1}%",
            b.slot,
            b.name,
            b.win_rate * 100.0,
            b.mean_rank,
            b.mean_powered,
            b.mean_cities,
            b.mean_money,
            b.building_stall_rate * 100.0,
        );
    }
}
