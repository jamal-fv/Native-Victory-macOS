# TITLE hold split: build under, do after

Branch: `perf/lock-holds` (from `vibe/console-budget-footprint-639` @ `0d91a216`)  
Commits: `1cf1478a` (sync upload offlock), `4b4c61ee` (HoldSubmit / HoldMirror shrink)

## Quoted baseline (not re-measured)

| source | wall | host / lock_held | gpu |
|---|---:|---:|---:|
| run **441** | — | **221.6** | **151.7** |
| merged run **600** | — | **224.3** | — |

### Run 600 site holds (per-frame totals on `frame lock waits:`)

| site | role | n | wait | hold |
|---|---|---:|---:|---:|
| timer refresh | bg pump | 69 | — | 95.1 |
| `glue.rs:576` | HoldSync names / `probe_jobs` | 17 | — | **47.6** |
| `glue.rs:603` | HoldSubmit | 17 | — | **34.4** |
| `glue.rs:600` | `sync_apply` | 16 | — | **13.8** |
| `glue.rs:1522` | `mirror_ranges` | 2743 | — | **11.5** |
| `glue.rs:591` | `apply_probes` (good shape) | 17 | **88.9** | **2.0** |

## Hold split per site

### `glue.rs:576` HoldSync (names + begin_sync / probe snapshot) — hold 47.6

| under TITLE | after / outside |
|---|---|
| `names_wanted` → `keep_named(segments)` when needed; `probe_jobs` / `sync_jobs` (`begin_sync`: budget, covered, dirty take) | probe **reads** already offlock (`read_probes`); segment snapshot **reused** at submit |

**Invariant kept:** `begin_sync` mutates budget / textures / watch dirty under TITLE. Cannot leave the lock.

**Change:** when `names_wanted`, one segment snapshot is kept for submit (avoids a second Rc clone under HoldSubmit).

### `glue.rs:600` / sync_apply — hold 13.8

| under TITLE | after / outside |
|---|---|
| serial / GPU-ownership checks, hot/blank stamps, `last` / uploads counters, watch `seen` | `replaceRegion` via `PendingUploads::run_offlock` |

**Invariant:** while TITLE is released for uploads, `BLOCK_TITLE_PUMP` makes `Title::pump` a no-op so the timer cannot encode work that samples a texture mid-write. Submit `ORDER` still serializes submissions.

### `glue.rs:603` HoldSubmit — hold 34.4

| under TITLE | before / after |
|---|---|
| `gpu_written`, `ensure_queue`, segment snapshot (or reuse), `submit_synced` → **`pump` / `host.execute`**, `let_named_go` | **before:** take `DREW` (own mutex). **after:** arm change-proportional / sites watches from owned ranges |

**Invariant forced:** `host.execute` (follow + prep + encode) mutates host heaps / residency and must exclude concurrent mirror/record — stays under TITLE. Cannot shrink that core without a larger host redesign.

### `glue.rs:1522` mirror_ranges — hold 11.5 (n=2743)

| under TITLE | outside |
|---|---|
| `copied_while_covered`, `knows` / `resolve`, `placed_view` / `realize`, `host.mirror` | `descriptor::with_view`, `placed_key`, `placed_info` (`mirror_plan`) |

**Invariant:** `host.mirror` / realize need TITLE (heap entry writes). Take-storm batching is the separate `perf/lock-takes` task; this only moves plan work out of the hold.

### `glue.rs:591` apply_probes — already good (hold 2.0, wait 88.9)

Reference shape: snapshot under lock → expensive reads outside → short apply hold.

## Unit tests

- `sync_apply_bookkeep_then_offlock_upload_fills_texture` — bookkeep stamps uploads; offlock write fills texels
- `block_title_pump_skips_encoding` — pump no-ops while blocked
- `mirror_ranges_plans_outside_title_still_one_take` — one TITLE take for a batched range
- existing `lock_batch_tests` still pass

## Build

arm64 release: `target-holds-arm/aarch64-apple-darwin/release/victory` sha16 `aaa70c56b9cc80c8`

## Whole-frame measure (run 820)

Queued under shared `game.lock` via `/tmp/wait-820-lock-holds.sh` (waits for cargo/victory idle, then `lockf`).  
`VICTORY_TRACE_FRAME_TIME=1`, budget 4348, `VICTORY_FRAME_DUMP=f250`, ~330 s.

| leg | n | wall | lock_held / host | gpu | draws | cmds | passes_c | notes |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| quoted 441 | — | — | 221.6 | 151.7 | — | — | — | quote only |
| merged 600 | — | — | 224.3 | — | — | — | — | site table above |
| after (820) | — | — | — | — | — | — | — | pending |

### Site holds after (820 world median) — pending

| site | hold before (600) | hold after | notes |
|---|---:|---:|---|
| sync jobs (~576) | 47.6 | — | |
| sync_apply (~600) | 13.8 | — | expect fall (uploads offlock) |
| HoldSubmit (~603) | 34.4 | — | small fall (DREW/watch/segments); execute core remains |
| mirror_ranges (~1522) | 11.5 | — | plan outside; take count separate |

### Pixel proof — pending

`f250` dump under `$ROOT/runs/820/pixels/f250.ppm` vs a same-index dump from the merged tip when available.

## Status

- **CONFIRMED:** tip quote 441 / 600; hold split implemented; unit tests green; arm64 binary built (`aaa70c56b9cc80c8`); `host.execute` / `begin_sync` named as invariants that force remaining HoldSubmit / HoldSync cores.
- **ASSUMED:** world medians show lower hold at sync_apply and modest drops at submit/mirror; `gpu` / `draws` / `cmds` / `passes` flat; wall/lock_held fall with host.
- **BLOCKED:** whole-frame after numbers + pixel A/B — measure queued as run 820 behind foreign cargo / `game.lock`.
