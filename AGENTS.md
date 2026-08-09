@RTK.md

# The Usual — Agent Guide

A pixel-art village-life simulation about a newcomer household trying to get
through the day, keep a home in order, and become somebody whose presence
matters in a slightly timeless British village. The player queues, promotes,
forces, and cancels ordinary orders for their household — using the same
planning, conducts, smart objects, and capability arbitration as every
autonomous NPC.

## Tech stack

| Layer | Technology |
|---|---|
| Simulation core | Rust, `crates/village_sim` — deterministic 250ms fixed tick; `bevy_ecs`/`bevy_app` only, headless |
| Client | Bevy, `crates/village_game` — presentation, input, UI, audio; interpolates between sim snapshots |
| Game data | RON under `assets/content/` (scenarios, people, maps, objects, conducts, plans); fs-loaded natively, embedded on wasm — a test keeps the copies in step |
| Client media | `assets/client/` (sprites, fonts, audio) via Bevy's asset server; provenance in `assets/client/PROVENANCE.md` |
| Architecture model | PASM — YAML spec under `pasm/spec/`, tool pinned from vellum |
| Shared crates | `vellum-save` (the `Progress` half — versioned, self-hashed, migrating saves) and `vellum-digest` (the content fingerprint), pinned by rev. `keyed_draw` stays local: it is a stateless mixer, not a stream RNG. The spec'd scenario harness builds on vellum-corpus when that work happens |
| CI | fleet-ci caller (`.github/workflows/ci.yml`) → pasm gates, clippy `-D warnings`, tests, Trunk build, Pages deploy |

## Module map

`village_sim`: `time` (tick + TimeOfDay), `ids`, `content` (RON assets +
loading + validation), `world` (runtime state: residents, claims, queues),
`command` (PlayerCommand + rejections), `events` (WorldEvent ledger +
perceptions), `draw` (keyed_draw), `sim` (Simulation + snapshots + the
engine). `village_game`: `driver` (SimulationDriver + tick/interpolation +
content plumbing), `scene` (spawning + layout + UI components), `camera`,
`orders` (selection + command submission + feedback), `ui` (cards, feeds,
clock, audio).

## Project rules

- The deterministic simulation belongs in `village_sim`; presentation,
  input, UI, and audio belong in `village_game`. Bevy's engine never reaches
  the simulation.
- The client reads read-only snapshots (`CottageSnapshot`, perceptions,
  intentions) and submits typed `PlayerCommand`s the sim validates and can
  reject. Selection, camera, and floor focus are presentation-only and never
  feed back.
- Player-facing prose belongs in authored content, never in simulation logic.
- The tone rules are spec entities (`pasm/spec/setting/setting-guide.yaml`):
  analogue late-twentieth-century, social-realist farce, local lore as
  sourced belief — read them before writing any content.
- Read and update `pasm/spec/` before or alongside every structural change;
  record accepted choices in `pasm/spec/core/decisions.yaml`.

## PASM — keep it up to date

1. Model first, then build — spec entities before Rust for a new system.
2. Record decisions in `pasm/spec/core/decisions.yaml` as you make them.
3. `uv run pasm validate pasm/spec` after any model change; fix before commit.
4. `uv run pasm scan pasm/spec --json` gates CI — keep implementation
   mappings current.
5. Never leave dead spec — removing a system updates its declarations.

## Common commands

```bash
# CI gates — run all of these before calling work done
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
uv run pasm validate pasm/spec

# Run the game
cargo run -p village_game

# Web build
trunk serve                        # http://localhost:8080
trunk build --release              # CI ships this with --public-url /the-usual/
```

## Vellum — the shared foundation

This repo pins vellum by rev in **three** places, and a bump moves all of them
together: `pyproject.toml` (pasm), the `uses:` line of
`.github/workflows/ci.yml` (fleet-ci), and `[workspace.dependencies]` in
`Cargo.toml` (`vellum-save`, `vellum-digest`). A vellum bump PR aligns the
three and touches nothing else. Local override etiquette: vellum
`docs/handbook/local-dev.md` — never committed active.

## AI-origin decisions

A decision you (an agent) make while working is marked in the spec:
`origin: ai` on the entity you originated, or a literal `[ai] ` prefix on the
rationale bullet you wrote. Unmarked decisions are the human's. AI-origin
items may be revised without asking when evidence warrants — say so in the
commit. Never alter an unmarked decision without asking, and never remove a
marker: ratification is the human deleting it after reviewing

```bash
uv run pasm review pasm/spec
```
