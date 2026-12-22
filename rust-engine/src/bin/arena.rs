use pg_engine::arena::{ArenaConfig, run_arena};

fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let fast_bid = raw_args.iter().any(|a| a == "--fastbid");
    let args: Vec<String> = raw_args.into_iter().filter(|a| a != "--fastbid").collect();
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
        variant: "recharged".to_string(),
        fast_bid,
        deck: "standard".to_string(),
        num_seeds,
        seat_rotated: true,
        bots,
        custom_weights: None,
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
