# Prewarm / residency / DumpTargets tradeoff (36 GiB Mac)

**Date:** 2026-11-26  
**Worktree:** `upstream/Native-Victory-arm64-recomp`  
**Mode:** OFFLINE ONLY — no process touch. Evidence: code + `docs/*` + `runs/one-90s.log` + JetsamEvent ~11.7 GiB.

---

## 1. Recommended survive+speed env (36 GiB)

| Knob | Recommend | Why |
| --- | --- | --- |
| `VICTORY_PREWARM_THREADS` | **3** | Code default (`pipeline.rs` 132–136, clamp 1–8). Docs still say “six threads” historically; comment warns **unbounded queue + 6 threads jetsams** mid-intro (~frame 512). Survive used **2** → queue starved. |
| `VICTORY_PREWARM_QUEUE` | **128** | Code default (137–141). Survive **QUEUE=64** → `shader prewarm queue full; bind will translate dropped=8192` (`one-90s.log` ~23:34:49–57). Overflow forces bind-thread translate → FPS death. Keep bounded (not unbounded). |
| `VICTORY_DSTORAGE_WORKERS` | **4** | Survive value. Code: uncapped `available_parallelism` can jetsam mid-Present; **2 starves boot** (no Present in 60s); default cap **6** (`dstorage.rs` 542–551). 4 is the measured middle. |
| `VICTORY_METAL_RESIDENCY_SETS` | **0** when free RAM tight; else **unset** | Unset on 36 GiB → `mode="a set per heap"` (`metal.rs` `residency_mode`, ≥32 GiB). `one-90s.log`: `heap_set_mb` **1694→~9357**. JetsamEvent `rpages≈713770` ≈ **11.7 GiB**. `=0` trades kernel `useResource` CPU for RAM (docs: world sets ~17–18 GB). Prefer `=0` until free ≳12 GiB sustained; then unset for world FPS. |
| Keep | `series-s`, `PREFETCH=2`, `PRESENT_DRAW_TARGET=force`, `PRESENT_PLANE=0` | Survive recipe that reached Present + frame ≥1792. |

**Do not** pair THREADS=2 + QUEUE=64 (survive lived but dropped ≥8192). Prefer **3/128 + DS=4 + RESIDENCY=0** as the jetsam-safe default on this Mac.

---

## 2. DumpTargets vs TRACE_TARGETS (why PPMs empty)

**Yes — native DumpTargets requires `VICTORY_TRACE_TARGETS=1`.**

- `glue::present` only calls `trace_present` → `dump_targets` inside `if tracing_targets()` (`glue.rs` 663–665, 514).
- `trace_bump` always fills `TRACE` (341–343), but without TRACE the map is `take()`n for Present redirect and **never** handed to dump → empty `ppm-one-90s` (`score-one-90s-jetsam-survive.md`).
- Docs/skill: dumps need TRACE (`native-host.md` ~625; `debug-graphics/SKILL.md` line 15).

**Minimal PPM env (no heavy TRACE spam alternatives exist today):**

```bash
VICTORY_TRACE_TARGETS=1
VICTORY_DUMP_TARGETS=<dir>,<secs>[,<every>]
# plus survive knobs above; omit TRACE_PRESENT / TRACE_CONTENT unless needed
```

Cost: per-present `frame targets` info log. Dump itself is one-shot (or every N s). No lighter switch until code decouples dump from TRACE.

---

## 3. Top 3 offline code deltas (no edits here)

1. **Decouple `DUMP_TARGETS` from `TRACE_TARGETS`** — call `dump_targets(&stats)` from `present` even when TRACE logging is off (stats already always bumped). Unblocks PPM proves without TRACE spam.
2. **Wire common-case `CopyTextureRegion` → Metal blit** — macOS path is unconditional `dropped_op` today (`list.rs`); intro has `texture_copies=0` but past-intro needs tex→tex (`arm64-black-copytexture-gap.md`).
3. **macOS present `dispatched`** — `queue.rs` 716–720 hardcodes `dispatched=0`; `drawn` uses encoded delta from `glue::draw_counts`. Wire real dispatch count (or stop logging the dead field) so FPS/RCA lines stop lying.

---

## Note (present log)

`one-90s.log` confirms `dispatched=0` on every `frame presented` line while `drawn` tracks encoded draws — macOS hardcode, not zero GPU work.

## Landed (offline)
- `glue::present`: `dump_targets` runs without `TRACE_TARGETS`.
- `queue.rs` macOS Present: `dispatched` from `glue::dispatch_encoded`.
- Env: PREWARM 3/128 + DS=4 + `METAL_RESIDENCY_SETS=0`, no KEYS (`runs/victory-manual.env`).
- Live 49819 died host fault @frame~6038 (`XPC_ERROR_CONNECTION_INTERRUPTED` then `fault at host`).
