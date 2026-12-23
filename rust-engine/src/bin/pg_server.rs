//! Stateless, hardened BGS HTTP server for Power Grid:
//!   - `GET  /health`
//!   - `POST /move?level=beginner|casual|strong|expert` (and `/api/bgs/move`)
//!       Request:  `{ "state": <GameState>, "player": <seat> }`
//!       Response: `{ "lines": [ <Move[]>, ... ] }` (complete saveable Power Grid turns)
//!   - `POST /api/bgs/analyze` (BGS Post-Game AI Review, JSON or SSE `text/event-stream`)
//!       Request:  `{ "gameId", "boardgame", "version", "state", "players", "seats" }`
//!       Response: BGS `aiReviewPayloadSchema` (timeline + decisions + candidates with exact `logIndex`)
//!
//! Runs statelessly with zero outbound internet access, zero DB credentials, non-root,
//! read-only rootfs, and ~200-400 KiB private `.pgvn` neural weights loaded at startup.

use pg_engine::bot::{Bot, EngineHeuristicBot, ValueTableBot};
use pg_engine::live_state::{from_live_state_json, plan_bot_lines};
use pg_engine::mcts::{MctsBot, PolicyV3Bot};
use pg_engine::nn::{NeuralEvaluator, PGValueNet};
use pg_engine::nn_v3::PGNetV3;
use pg_engine::review::{AnalyzeRequest, analyze_game};
use pg_engine::search::SearchBot;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_REQUEST_BYTES: usize = 8 * 1024 * 1024;
const MAX_REVIEW_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone)]
struct ServerCtx {
    nn_eval: Option<Arc<NeuralEvaluator>>,
    v3_net: Option<Arc<PGNetV3>>,
    model_version: String,
}

#[derive(Deserialize)]
struct MoveRequest {
    state: Value,
    player: u8,
}

fn select_bot(
    level: &str,
    nn_eval: Option<&Arc<NeuralEvaluator>>,
    v3_net: Option<&Arc<PGNetV3>>,
) -> Arc<dyn Bot> {
    match level.to_ascii_lowercase().as_str() {
        "beginner" | "easy" | "1" => Arc::new(EngineHeuristicBot),
        "casual" | "medium" | "2" => Arc::new(ValueTableBot::default()),
        "strong" | "3" => {
            if let Some(net) = v3_net {
                Arc::new(PolicyV3Bot::new("strong", net.clone()))
            } else {
                Arc::new(SearchBot::strong())
            }
        }
        // "expert" / "4" / legacy "replica1" / "replica2" / "default" / "germany" -> best Neural Expert!
        _ => {
            if let Some(net) = v3_net {
                Arc::new(MctsBot::new("expert", net.clone(), 3, 48))
            } else if let Some(ev) = nn_eval {
                Arc::new(SearchBot::with_evaluator("expert", ev.clone(), 4, 1, 12))
            } else {
                Arc::new(SearchBot::expert())
            }
        }
    }
}

fn parse_query(target: &str) -> (&str, HashMap<String, String>) {
    let mut map = HashMap::new();
    let Some((path, qs)) = target.split_once('?') else {
        return (target, map);
    };
    for pair in qs.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(k.to_string(), v.to_string());
        }
    }
    (path, map)
}

fn send_json(stream: &mut TcpStream, status: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn send_error(stream: &mut TcpStream, status: &str, message: &str) {
    let body = serde_json::to_vec(&serde_json::json!({ "error": message })).unwrap();
    send_json(stream, status, &body);
}

fn send_sse_event(stream: &mut TcpStream, event: &str, data_json: &str) -> bool {
    let frame = format!("event: {event}\ndata: {data_json}\n\n");
    stream.write_all(frame.as_bytes()).is_ok() && stream.flush().is_ok()
}

fn handle_client(mut stream: TcpStream, ctx: Arc<ServerCtx>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).is_err() || req_line.is_empty() {
        return;
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let (path, query) = parse_query(parts[1]);

    let mut content_length = 0usize;
    let mut accept = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line == "\r\n" || line == "\n" || line.is_empty()
        {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("content-length:") {
            content_length = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = lower.strip_prefix("accept:") {
            accept = v.trim().to_string();
        }
    }

    if content_length > MAX_REQUEST_BYTES {
        send_error(
            &mut stream,
            "413 Payload Too Large",
            "Request body exceeds 8 MiB limit",
        );
        return;
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body).is_err() {
        return;
    }

    match (method, path) {
        ("GET", "/health") => {
            let payload = serde_json::to_vec(&serde_json::json!({
                "ok": true,
                "service": "pg-rust-server",
                "levels": ["beginner", "casual", "strong", "expert"],
                "nnLoaded": ctx.v3_net.is_some() || ctx.nn_eval.is_some(),
                "v3Loaded": ctx.v3_net.is_some(),
                "modelVersion": ctx.model_version,
            }))
            .unwrap();
            send_json(&mut stream, "200 OK", &payload);
        }
        ("GET", "/ready") => {
            let payload = serde_json::to_vec(&serde_json::json!({
                "ready": true,
                "nnLoaded": ctx.v3_net.is_some() || ctx.nn_eval.is_some(),
                "v3Loaded": ctx.v3_net.is_some(),
                "modelVersion": ctx.model_version,
            }))
            .unwrap();
            send_json(&mut stream, "200 OK", &payload);
        }
        ("POST", "/move") | ("POST", "/api/bgs/move") => {
            let req: MoveRequest = match serde_json::from_slice(&body) {
                Ok(r) => r,
                Err(e) => {
                    send_error(
                        &mut stream,
                        "400 Bad Request",
                        &format!("Invalid move request: {e}"),
                    );
                    return;
                }
            };
            let level = query
                .get("level")
                .or_else(|| query.get("bot"))
                .or_else(|| query.get("role"))
                .map(|s| s.as_str())
                .unwrap_or("expert");
            let mut rng = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x1234_5678);

            let g = match from_live_state_json(&req.state, req.player, &mut rng) {
                Ok(g) => g,
                Err(e) => {
                    send_error(&mut stream, "422 Unprocessable Entity", &e);
                    return;
                }
            };
            if !g.current_players.contains(&req.player) {
                send_error(
                    &mut stream,
                    "422 Unprocessable Entity",
                    "Requested player is not a current player",
                );
                return;
            }

            let bot = select_bot(level, ctx.nn_eval.as_ref(), ctx.v3_net.as_ref());
            let lines = plan_bot_lines(&g, req.player, bot.as_ref(), &mut rng);
            let resp = serde_json::to_vec(&serde_json::json!({ "lines": lines })).unwrap();
            send_json(&mut stream, "200 OK", &resp);
        }
        ("POST", "/api/bgs/analyze") => {
            let req: AnalyzeRequest = match serde_json::from_slice(&body) {
                Ok(r) => r,
                Err(e) => {
                    send_error(
                        &mut stream,
                        "400 Bad Request",
                        &format!("Invalid analyze request: {e}"),
                    );
                    return;
                }
            };
            let wants_sse = accept.contains("text/event-stream");
            if wants_sse {
                let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
                if stream.write_all(header.as_bytes()).is_err() || stream.flush().is_err() {
                    return;
                }
                let result = analyze_game(
                    &req,
                    ctx.nn_eval.clone(),
                    ctx.v3_net.clone(),
                    &ctx.model_version,
                    |done, total, phase| {
                        let msg =
                            serde_json::json!({ "done": done, "total": total, "phase": phase })
                                .to_string();
                        let _ = send_sse_event(&mut stream, "progress", &msg);
                    },
                );
                match result {
                    Ok(payload) => {
                        let json = serde_json::to_string(&payload).unwrap();
                        if json.len() > MAX_REVIEW_RESPONSE_BYTES {
                            let err = serde_json::json!({ "error": "Review response exceeds 4 MiB limit" }).to_string();
                            let _ = send_sse_event(&mut stream, "error", &err);
                        } else {
                            let _ = send_sse_event(&mut stream, "result", &json);
                        }
                    }
                    Err(e) => {
                        let err = serde_json::json!({ "error": e }).to_string();
                        let _ = send_sse_event(&mut stream, "error", &err);
                    }
                }
            } else {
                match analyze_game(
                    &req,
                    ctx.nn_eval.clone(),
                    ctx.v3_net.clone(),
                    &ctx.model_version,
                    |_, _, _| {},
                ) {
                    Ok(payload) => {
                        let json = serde_json::to_vec(&payload).unwrap();
                        if json.len() > MAX_REVIEW_RESPONSE_BYTES {
                            send_error(
                                &mut stream,
                                "422 Unprocessable Entity",
                                "Review response exceeds 4 MiB limit",
                            );
                        } else {
                            send_json(&mut stream, "200 OK", &json);
                        }
                    }
                    Err(e) => send_error(&mut stream, "422 Unprocessable Entity", &e),
                }
            }
        }
        _ => send_error(&mut stream, "404 Not Found", "Unknown endpoint"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = args
        .iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .or_else(|| std::env::var("PORT").ok().and_then(|s| s.parse().ok()))
        .unwrap_or(8080);

    let bind_host = std::env::var("BIND_HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let model_path = args
        .iter()
        .position(|a| a == "--nn")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .or_else(|| std::env::var("PG_MODEL_PATH").ok())
        .filter(|s| !s.is_empty());
    let v3_model_path = args
        .iter()
        .position(|a| a == "--v3")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .or_else(|| std::env::var("PG_V3_MODEL_PATH").ok())
        .filter(|s| !s.is_empty());
    let model_version = args
        .iter()
        .position(|a| a == "--version")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .or_else(|| std::env::var("PG_MODEL_VERSION").ok())
        .unwrap_or_else(|| "v3".to_string());

    let nn_eval = model_path.as_ref().map(|p| {
        let net = PGValueNet::load_file(p).expect("load PGVN weights at startup");
        println!("Loaded private PGVN model from {p} (version={model_version})");
        Arc::new(NeuralEvaluator::with_vt_blend(net, 0.15))
    });
    let v3_net = v3_model_path.as_ref().map(|p| {
        let net = PGNetV3::load_file(p).expect("load PGV3 weights at startup");
        println!(
            "Loaded private PGV3 DeepSets Value+Policy model from {p} (version={model_version})"
        );
        Arc::new(net)
    });

    let ctx = Arc::new(ServerCtx {
        nn_eval,
        v3_net,
        model_version,
    });
    let addr = format!("{bind_host}:{port}");
    let listener = TcpListener::bind(&addr).expect("bind pg_server port");
    println!("pg-rust-server listening on http://{addr}");

    for stream in listener.incoming().flatten() {
        let ctx = ctx.clone();
        std::thread::spawn(move || handle_client(stream, ctx));
    }
}
