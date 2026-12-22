//! Zero-dependency local HTTP server for the Power Grid AI Visual Workbench.
//! Serves `workbench/index.html` and JSON APIs for:
//!   - `GET  /api/meta`      — 28 maps, bot profiles, default weights, BGS corpus index
//!   - `POST /api/arena`     — multi-threaded seat-rotated tournament + round curves
//!   - `POST /api/record`    — play & record one full bot game with value timelines
//!   - `GET  /api/bgs/<id>`  — replay a real BGS human finished game with value timeline & top candidates

use pg_engine::arena::{
    ArenaConfig, RecordedFrame, RecordedGame, format_move_label, make_bot_with_nn,
    record_single_game, run_arena,
};
use pg_engine::available_moves::available_moves;
use pg_engine::bot::{ValueTableBot, ValueWeights, eval_player};
use pg_engine::json_bridge::{parse_move_json, parse_options_from_saved_state};
use pg_engine::nn::{NeuralEvaluator, PGValueNet};
use pg_engine::setup::setup;
use pg_engine::static_data::static_data;
use pg_engine::step::{apply_move, scores};
use pg_engine::types::{DeckMode, MapId, Phase, Variant};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, OnceLock};

static NN_WEIGHTS_PATH: OnceLock<Option<String>> = OnceLock::new();
static NN_EVAL: OnceLock<Option<Arc<NeuralEvaluator>>> = OnceLock::new();

fn active_nn_path() -> Option<String> {
    NN_WEIGHTS_PATH.get().cloned().flatten()
}

fn active_nn_eval() -> Option<Arc<NeuralEvaluator>> {
    NN_EVAL.get().cloned().flatten()
}

const INDEX_HTML: &str = include_str!("../../workbench/index.html");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordRequest {
    map: String,
    num_players: usize,
    variant: String,
    fast_bid: bool,
    deck: String,
    seed: String,
    bots: Vec<String>,
    custom_weights: Option<ValueWeights>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CandidatePreview {
    label: String,
    score: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BgsReviewResponse {
    game: RecordedGame,
    /// Sampled key decision evaluations (move index -> top 5 ValueTableBot candidates)
    decisions: Vec<BgsDecision>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BgsDecision {
    frame_index: usize,
    round: u16,
    phase: String,
    seat: u8,
    played: String,
    best: String,
    loss: f64,
    candidates: Vec<CandidatePreview>,
}

fn replay_bgs_game_for_workbench(id: &str) -> Result<BgsReviewResponse, String> {
    if !id.chars().all(|c| c.is_ascii_alphanumeric()) || id.is_empty() || id.len() > 40 {
        return Err("invalid game id".into());
    }
    let path = format!("rust-engine/corpus/games/{id}.json");
    let raw_str = fs::read_to_string(&path).map_err(|_| "game not found in local corpus")?;
    let raw: Value = serde_json::from_str(&raw_str).map_err(|e| e.to_string())?;
    let data = &raw["data"];
    let meta = &raw["meta"];

    let num_players = data["players"].as_array().ok_or("missing players")?.len();
    let seed = data["seed"].as_str().ok_or("missing seed")?;
    let opts = parse_options_from_saved_state(data);
    let mut g = setup(num_players, opts, seed);

    let weights = ValueWeights::default();
    let analyzer = ValueTableBot::with_weights("analyzer", weights);

    let player_names: Vec<String> = data["players"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, p)| {
            p["name"]
                .as_str()
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("Seat {i}"))
        })
        .collect();

    let nn = active_nn_eval();
    let snapshot = |g: &pg_engine::state::GameState,
                    step_index: usize,
                    actor: Option<u8>,
                    move_label: String|
     -> RecordedFrame {
        // When a PGVN neural model is loaded, display calibrated win probability (0..100%)!
        let values: Vec<f64> = if let Some(ref ev) = nn {
            let preds = ev.net.predict_all_seats(g);
            (0..g.num_players())
                .map(|i| ((preds[i].win_prob as f64) * 1000.0).round() / 10.0)
                .collect()
        } else {
            (0..g.num_players())
                .map(|i| (eval_player(g, i, &weights) * 10.0).round() / 10.0)
                .collect()
        };
        RecordedFrame {
            step_index,
            round: g.round,
            step: g.step,
            phase: g.phase.as_str().to_string(),
            actor,
            move_label,
            cities: g.players.iter().map(|p| p.cities_count).collect(),
            money: g.players.iter().map(|p| p.money).collect(),
            plants: g
                .players
                .iter()
                .map(|p| {
                    p.power_plants
                        .iter()
                        .map(|pp| pp.printed_number())
                        .collect()
                })
                .collect(),
            fuel: g
                .players
                .iter()
                .map(|p| [p.coal_left, p.oil_left, p.garbage_left, p.uranium_left])
                .collect(),
            values,
            actual_market: g.actual_market.iter().map(|p| p.printed_number()).collect(),
            future_market: g.future_market.iter().map(|p| p.printed_number()).collect(),
            resource_markets: [
                g.coal_market,
                g.oil_market,
                g.garbage_market,
                g.uranium_market,
            ],
        }
    };

    let mut frames = Vec::with_capacity(600);
    let mut decisions = Vec::new();
    frames.push(snapshot(&g, 0, None, "Game Start".into()));

    let log = data["log"].as_array().ok_or("missing log")?;
    let mut step_idx = 0usize;
    for item in log {
        if item["type"].as_str() != Some("move") {
            continue;
        }
        let pid = item["player"].as_u64().unwrap() as u8;
        let mv_json = &item["move"];
        if mv_json["name"].as_str() == Some("ReopenPowering") {
            continue;
        }
        let mv = parse_move_json(&g, mv_json)?;
        let label = format_move_label(&g, &mv);

        // Evaluate key non-forced decisions (Auction nomination, Building, Bureaucracy) for AI Review preview!
        if matches!(g.phase, Phase::Auction | Phase::Building | Phase::Resources) {
            let legal = available_moves(&g, pid);
            if legal.len() > 1 && g.chosen_power_plant.is_none() {
                let ranked = analyzer.rank_candidates(&g, pid);
                if let Some((best_mv, best_score)) = ranked.first() {
                    let played_score = ranked
                        .iter()
                        .find(|(m, _)| m == &mv)
                        .map(|(_, s)| *s)
                        .unwrap_or(*best_score);
                    let loss = (best_score - played_score).max(0.0);
                    if loss >= 4.0 {
                        decisions.push(BgsDecision {
                            frame_index: step_idx,
                            round: g.round,
                            phase: g.phase.as_str().to_string(),
                            seat: pid,
                            played: label.clone(),
                            best: format_move_label(&g, best_mv),
                            loss: (loss * 10.0).round() / 10.0,
                            candidates: ranked
                                .iter()
                                .take(5)
                                .map(|(m, s)| CandidatePreview {
                                    label: format_move_label(&g, m),
                                    score: (*s * 10.0).round() / 10.0,
                                })
                                .collect(),
                        });
                    }
                }
            }
        }

        apply_move(&mut g, mv, pid);
        step_idx += 1;
        frames.push(snapshot(&g, step_idx, Some(pid), label));
    }

    // Sort biggest deviations first, keep top 40 for crisp UI
    decisions.sort_by(|a, b| {
        b.loss
            .partial_cmp(&a.loss)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    decisions.truncate(40);

    let game = RecordedGame {
        map: meta["map"].as_str().unwrap_or(g.map_id.name()).to_string(),
        variant: g.variant.as_str().to_string(),
        fast_bid: g.options.fast_bid,
        num_players,
        seed: seed.to_string(),
        bot_names: player_names,
        scores: scores(&g),
        final_money: g.players.iter().map(|p| p.money).collect(),
        final_cities: g.players.iter().map(|p| p.cities_count).collect(),
        ended: g.phase == Phase::GameEnd,
        frames,
    };

    Ok(BgsReviewResponse { game, decisions })
}

fn send_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_client(mut stream: TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() || request_line.is_empty() {
        return;
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let path = parts[1];

    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line == "\r\n" || line == "\n" || line.is_empty()
        {
            break;
        }
        if let Some(val) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            content_length = val.trim().parse().unwrap_or(0);
        }
    }

    let mut body_bytes = vec![0u8; content_length.min(2 * 1024 * 1024)];
    if content_length > 0 && reader.read_exact(&mut body_bytes).is_err() {
        return;
    }

    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            send_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                INDEX_HTML.as_bytes(),
            );
        }
        ("GET", "/api/meta") => {
            let sd = static_data();
            let mut maps = sd.standard_map_order.clone();
            maps.extend(sd.custom_map_order.clone());

            let corpus_games: Value = if Path::new("rust-engine/corpus/manifest.json").exists() {
                fs::read_to_string("rust-engine/corpus/manifest.json")
                    .ok()
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                    .map(|v| v["games"].clone())
                    .unwrap_or(Value::Array(vec![]))
            } else {
                Value::Array(vec![])
            };

            let mut bots_list = vec![
                "random",
                "engine",
                "value",
                "lookahead",
                "strong",
                "expert",
                "custom",
                "custom_strong",
            ];
            if active_nn_eval().is_some() {
                bots_list.insert(5, "nn_strong");
                bots_list.insert(6, "nn_expert");
            }
            let payload = serde_json::json!({
                "engineVersion": sd.engine_version,
                "maps": maps,
                "bots": bots_list,
                "nnLoaded": active_nn_eval().is_some(),
                "defaultWeights": ValueWeights::default(),
                "corpusGames": corpus_games,
            });
            let json = serde_json::to_vec(&payload).unwrap();
            send_response(&mut stream, "200 OK", "application/json", &json);
        }
        ("POST", "/api/arena") => match serde_json::from_slice::<ArenaConfig>(&body_bytes) {
            Ok(mut cfg) => {
                cfg.num_seeds = cfg.num_seeds.clamp(1, 200);
                if cfg.nn_weights_path.is_none() {
                    cfg.nn_weights_path = active_nn_path();
                }
                let report = run_arena(&cfg);
                let json = serde_json::to_vec(&report).unwrap();
                send_response(&mut stream, "200 OK", "application/json", &json);
            }
            Err(e) => {
                let err =
                    serde_json::to_vec(&serde_json::json!({ "error": e.to_string() })).unwrap();
                send_response(&mut stream, "400 Bad Request", "application/json", &err);
            }
        },
        ("POST", "/api/record") => match serde_json::from_slice::<RecordRequest>(&body_bytes) {
            Ok(req) => {
                let map_id = MapId::from_name(&req.map).unwrap_or(MapId::Germany);
                let variant = Variant::from_str(&req.variant);
                let deck = DeckMode::from_str(&req.deck).unwrap_or(DeckMode::Standard);
                let nn_ev = active_nn_eval();
                let bots: Vec<_> = req
                    .bots
                    .iter()
                    .map(|s| make_bot_with_nn(s, req.custom_weights, nn_ev.clone()))
                    .collect();
                let weights = req.custom_weights.unwrap_or_default();
                let rec = record_single_game(
                    map_id,
                    req.num_players,
                    variant,
                    req.fast_bid,
                    deck,
                    &req.seed,
                    &bots,
                    &weights,
                );
                let json = serde_json::to_vec(&rec).unwrap();
                send_response(&mut stream, "200 OK", "application/json", &json);
            }
            Err(e) => {
                let err =
                    serde_json::to_vec(&serde_json::json!({ "error": e.to_string() })).unwrap();
                send_response(&mut stream, "400 Bad Request", "application/json", &err);
            }
        },
        ("GET", p) if p.starts_with("/api/bgs/") => {
            let id = &p["/api/bgs/".len()..];
            match replay_bgs_game_for_workbench(id) {
                Ok(res) => {
                    let json = serde_json::to_vec(&res).unwrap();
                    send_response(&mut stream, "200 OK", "application/json", &json);
                }
                Err(e) => {
                    let err = serde_json::to_vec(&serde_json::json!({ "error": e })).unwrap();
                    send_response(&mut stream, "404 Not Found", "application/json", &err);
                }
            }
        }
        _ => {
            send_response(&mut stream, "404 Not Found", "text/plain", b"Not found");
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = args
        .iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(8787);
    let nn_arg = args
        .iter()
        .position(|a| a == "--nn")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .or_else(|| {
            for cand in [
                "rust-engine/runs/value_gen5.pgvn",
                "rust-engine/runs/value_gen4.pgvn",
                "rust-engine/runs/value_gen3.pgvn",
                "rust-engine/runs/value_gen2.pgvn",
                "rust-engine/runs/value_gen1.pgvn",
                "rust-engine/runs/value_gen0.pgvn",
            ] {
                if Path::new(cand).exists() {
                    return Some(cand.to_string());
                }
            }
            None
        });
    let loaded_nn = nn_arg
        .as_ref()
        .and_then(|p| match PGValueNet::load_file(p) {
            Ok(net) => {
                println!("Loaded NeuralEvaluator from {p}");
                Some(Arc::new(NeuralEvaluator::new(net)))
            }
            Err(e) => {
                eprintln!("Warning: could not load NN {p}: {e}");
                None
            }
        });
    let _ = NN_WEIGHTS_PATH.set(if loaded_nn.is_some() { nn_arg } else { None });
    let _ = NN_EVAL.set(loaded_nn);

    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).expect("bind workbench port");
    println!("Power Grid AI Workbench listening at http://{addr}/");
    for stream in listener.incoming().flatten() {
        std::thread::spawn(move || handle_client(stream));
    }
}
