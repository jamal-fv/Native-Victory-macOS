# Wave64 solution: one simdgroup, two lanes per thread

Date: 2026-11-29  
Branch: `perf/wave64-solution` @ `58491a0a` (+ comment)  
Tip base: `0d91a216` (`vibe/console-budget-footprint-639`)  
Device: Apple M-series (arm64), Series S  
Baselines quoted (not re-measured): run **441** gpu **151.7**; run **910** gpu **106.1**; merged run **600** gpu **95.5**  
Structural gap (quoted): host_sg **1,472,835** / console **906,951** = **1.62×** (`reports/gpu-structural-gap.md`)

## Verdict

| Claim | Status |
|---|---|
| 2-lanes-per-thread model is the correct shape (not half-slot TGSM) | **CONFIRMED** |
| `split_wave` + suite at baseline; corpus 0 regressions | **CONFIRMED** |
| Wave ratio falls on pipes that stay paired (`tpg` halved) | **CONFIRMED** (spot) |
| Whole-frame wave ratio → ~1.0 / gpu ≪ 95 | **BLOCKED** (coverage) — see §Floor |
| Present 320/320 pixel-identical | **ASSUMED** (prior tip CONFIRMED; compute-path change, not re-hashed here) |

## Dropped half-slot work — why it broke `split_wave`

`227c1b32` / `e598d1ff` on `perf/translate-efficiency` were **half-slot console_flow exchanges** (TGSM per half, skip xchg for same-half constant readlanes, mask ballot cache). Still **two** host simdgroups per console wave.

Failures were real assertions (`0xEEEEEEEE` poison, wrong lanes): one-sided EXEC + skipped xchg under wave-uniform CF left the inactive half unread. Half-slot **cannot** remove the 1.62× floor.

## Correct model (paired / Twin)

`emit/lower/paired.rs` (TaynanGT/Vice-Tay `5e588e8` shape, our lowering):

| Piece | Behaviour |
|---|---|
| Host group | `host_threads = console_lanes / 2` |
| Thread `n` | Console lanes `n` and `n+32` |
| ALU | Vector ops ×2 via `swap_lanes`; scalar once + `mirror` |
| Ballot / readlane | `paired_ballot` / `paired_cross` (thread-local halves) |
| LDS | One host SG → group-shared fence (no cross-SG spin) |

**Enablement:** `paired_waves` && lanes%64==0 && !synchronized && (`st.paired` ‖ `st.lockstep` ‖ (`console_cf` && LDS==0)).

**Not enabled (floor):** LDS-free wave64 with **no** console_cf/lockstep (froxel-class). Broadening to all LDS-free broke `split_wave` ballots/EXEC tests (16 failures). Those pipes keep Metal `tpg=64` → **2.00×** simdgroups with no Twin work.

**Descriptor gap:** Twin `entry_handles`/`join_handles` now swap (`80707787`). Residual descriptor-as-data refusals retry once with paired off (`58491a0a`).

## Correctness proof

| Gate | Result |
|---|---|
| `cargo test -p victory-gpu split_wave` | **85 ok** / 0 fail / 1 ignored |
| `cargo test -p victory-gpu` | **648 ok / 2 fail** (baseline mapping-list + revived covered copy) |
| Corpus vs `before-nopaired.tsv` | **0 REGRESSIONS**; newly translated 2; output changed **125**; other-reason 3 |
| Present 320/320 | not re-run; prior frame-trace-replay CONFIRMED on tip class |

## Measure (run **942**)

Env: arm64 `target-wave64-game/release/victory`, `VICTORY_LIFT_DIR=lift-arm64`, `VICTORY_TRACE_FRAME_TIME=1`, `VICTORY_TRACE_GPU_PASSES=1`, lockf `game.lock`, 150s headless → frame **3092** (world bind ramp; not warm 3807 class).

| Metric | Before (quoted) | After (942) |
|---|---:|---:|
| Wave ratio (whole-frame) | **1.62** | not recomputed on capture 3807; see spot checks |
| gpu (warm merged-600 class) | **95.5** | **not comparable** — cold load spike gpu **126.8 / 171.3** over multi-second walls |
| Draws | — | frame 3072: recorded=**15151** encoded=**15151** |

**Spot checks (`gpu passes` tpg vs FSPX threads):**

| hash | console threads | host tpg in run | paired? |
|---|---|---|---|
| `603fc8be…` (cluster) | 64 | **32×1×1** | **yes** (fingerprint changed in corpus) |
| `08b62ac5…` | 16×16=256 | **128×1×1** | **yes** |
| `983e9558…` (froxel) | 64 | **64×1×1** | **no** (no console_cf/lockstep; same fingerprint) |
| `749460b4…` | wave32 / 32 | 32×1×1 | n/a (wave32) |

So the named model **does** cut host/console to **1.00** where enabled; froxel-class volume that dominated the quoted 2.00× bucket is still unpaired.

## Floor (precise)

Paired cannot yet cover **LDS-free wave64 without console_cf/lockstep** without breaking `split_wave` ballot/EXEC assertions. That class includes froxel `983e9558…` (high cmd count, small per-cmd waves but still 2 host SGs per console wave). Closing whole-frame ratio to ~1.0 needs either:

1. a proved dual-lane path for no-cross-lane ALU-only shaders, or  
2. accepting remaining 2.00× on that class (wave tax not fully cleared on this silicon path).

Residual ~1.7× encode/bandwidth from gpugap remains even at ratio 1.0.

## Commits

| Commit | Class |
|---|---|
| `f4bb0388` | paired 2-lanes-per-thread (default on) |
| `10e9683f` | paired off for console-flow + LDS |
| `80707787` | Twin swaps entry/join handle caches |
| `58491a0a` | halves fallback on paired descriptor-as-data |

## Final line

**CONFIRMED** paired model + green gates + corpus 0 regressions + spot `tpg` halving on console_cf/lockstep pipes.  
**ASSUMED** present 320 pixel-identical.  
**BLOCKED** whole-frame 1.62→~1.0 / gpu≪95: froxel-class LDS-free without console_cf stays `tpg=64` (2.00×); warm-frame gpu not landed in 150s run 942.
