# Power Grid AI

The earlier Node/Python/PPO/ONNX prototype that lived under `ai/` has been superseded and removed.

## Current Production AI

The current production Power Grid AI is the Rust engine + neural value/policy + MCTS bot:

-   **Source:** [`rust-engine/`](../rust-engine/) (developed on branch `moon/rust-engine`)
-   **BGS deployment:** `bgs-bot-powergrid` using image `cr.hf.co/boardgamers/powergrid:latest` (configured in `coyo-infra`)

### Private Hugging Face Repositories

Weights, datasets, evaluation reports, and source bundles are hosted in private Hugging Face repositories:

-   **Model repo:** https://huggingface.co/boardgamers/powergrid-rust-ai-v1
-   **Dataset repo** (V3 weights, datasets & source bundle): https://huggingface.co/datasets/boardgamers/powergrid-rust-ai-v1

## Built-in Fallback AI

The built-in TypeScript fallback heuristic (`moveAI`) still lives in [`engine/src/engine.ts`](../engine/src/engine.ts) and [`engine/wrapper.ts`](../engine/wrapper.ts).
