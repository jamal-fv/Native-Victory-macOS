# Mac-native texture path: wrap + GPU detile + dirty-range probes + hash-read skip

Branch: `perf/hash-read` (worktree of `perf/mac-texture-path`) @ `220c575a`  
Base tip before this task: `b23ded9e` / mactex measure run **1013**  
Binary: `target-hashread-arm/aarch64-apple-darwin/release/victory` arm64 sha16 `4a3634ae1d1e95ff`

## Quoted baselines (not re-measured)

| source | wall | host | gpu | sync_probe | probe_reads | sync_prepare | hold_sync | notes |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| run **994** (feed-rate) | ~560 | — | — | **237.9** | **61440** | **93.0** | — | scan+copy bill 331 ms |
| run **1013** quiet | **466.9** | **298.3** | **128.9** | **0.1** | **3** | **95.9** | **124.4** | gpu_idle **331.2** |
| run **600** | **282.5** | **224.3** | **95.5** | — | — | — | — | lock-merge quote |

## Named split (measure)

| counter | what it is |
|---|---|
| **`sync_prepare`** | CPU prepare: read+hash texture bytes to detect change (plus residual non-hash prepare) |
| **`hold_sync`** | TITLE lock sync_apply bookkeep: blit-CB wait + upload bookkeeping |

On 1013 the remaining bill was **sync_prepare ~96 ms** (hash read) + **hold_sync ~124 ms** (blit wait). The dirty-range probe scan was already dead (`sync_probe` 0.1).

## Change

| Commit | Class |
|---|---|
| `2f1f87e6` | Wrap title pages + GPU detile (`VICTORY_GPU_DETILE`) + dirty-range probe skip (`VICTORY_TEXTURE_DIRTY`) |
| `b23ded9e` | `gpu_idle` / `gpu_idle_gaps` meter |
| `f7d43c7a` | Skip prepare hash when dirty ranges prove change / clean |
| `220c575a` | Fold texture blit wait into title command buffers (`MTLSharedEvent`) |

### 1. Wrap, do not copy (`VICTORY_GPU_DETILE`, default on)

Sampled textures that `PoolTable::resolve` to one pool run plan `Layout::runs` in `prepare` and upload via `upload_texture_runs`: Metal wraps the title pages (`newBufferWithBytesNoCopy`) and blits runs into the linear texture.

**Floor (still CPU hash / detile):** DXGI format 115 (host nibble swap); textures that do not resolve to one pool run / foreign memory (gather fallback or full CPU detile); first upload / no dirty-oracle residual.

### 2. Dirty-range probes (`VICTORY_TEXTURE_DIRTY`, default on)

Probe reads run only when the texture's title range overlaps `PoolTable::dirty()` or the write-watch `TextureSkip` oracle is dirty / unarmed. Pool-clean + write-clean ⇒ **no byte read**.

### 3. Hash-read skip (`f7d43c7a`)

The prepare hash existed to *detect* changes. Dirty ranges *are* that detection:

- **dirty** ⇒ content changed ⇒ upload without re-hashing to confirm;
- **clean** ⇒ content unchanged ⇒ do not read or hash at all;
- **must-hash floor** ⇒ DXGI 115, no pool wrap, or no dirty oracle on first/untracked upload.

### 4. Blit wait folded (`220c575a`)

`flush_texture_uploads` commits the blit CB and signals an `MTLSharedEvent`; title submit waits on that event instead of `waitUntilCompleted` on the CPU. Tests still `finish` / await for correctness.

### Tests

| test | result |
|---|---|
| `victory-formats` `runs_match_detile` | ok |
| `gpu_detile_runs_match_cpu_detile` | ok — **byte_diffs 0** |
| `dirty_range_overlap_is_always_noticed` | ok |
| `dirty_proven_range_is_always_uploaded_without_hash` | ok — dirty upload; clean skip; DXGI 115 / no-wrap still hash |

## After (run **1024**)

World filter: `draws≥1500`, `wall<2000`. n=426 (quiet `wall<800`: n=416).  
`ARM EXIT n=1024 rc=70 frame=2944` bin sha16 `4a3634ae1d1e95ff`.

| leg | n | wall | host (`guest_host`) | sync_probe | probe_reads | sync_prepare | hold_sync | gpu | gpu_idle | gpu_span | draws | cmds | passes_c |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| quoted **1013** quiet | 36 | **466.9** | **298.3** | 0.1 | 3 | **95.9** | **124.4** | 128.9 | **331.2** | 452.2 | 4610 | 9379 | 110 |
| quoted **600** | — | **282.5** | **224.3** | — | — | — | — | **95.5** | — | — | — | — | — |
| **1024** all world | 426 | 231.1 | 142.7 | **0.0** | **0** | 35.5 | 29.4 | 103.8 | 122.3 | 223.2 | 4483 | 9084 | 109 |
| **1024** quiet | 416 | **229.8** | **141.8** | **0.0** | **0** | **34.8** | **29.1** | **104.0** | **120.3** | 222.0 | 4483 | 9084 | 109 |

### What moved

| metric | 1013 quiet → 1024 quiet | note |
|---|---|---|
| sync_prepare | 95.9 → **34.8** | hash-read skip (dirty⇒upload / clean⇒untouched) |
| hold_sync | 124.4 → **29.1** | blit wait folded into title CBs |
| host | 298.3 → **141.8** | |
| wall | 466.9 → **229.8** | below 600 quote |
| gpu_idle | 331.2 → **120.3** | idle fraction of span ~0.54 (was ~0.73) |
| probe_reads / sync_probe | already dead | stay **0** |

`gpu` / `draws` / `cmds` / `passes_c` stay in the same world band (104 / 4483 / 9084 / 109 vs 129 / 4610 / 9379 / 110) — not a fidelity regression; scene load variance across runs.

### Pixel proof

- Offline present **320/320** (`victory-metal --replay captures/world-522 --memory`, bin sha16 `29051ccfe5e82554`): `present: checked=320 ok=320`.
- Game frame dump: `dumps/hashread-1024/f250` PPM 1920×1080 sha256 prefix `17a28fec5a507220` (no prior mactex f250 for byte-diff; offline present is the identity bar).

## Verdict

- **CONFIRMED:** named split (`sync_prepare`=hash read, `hold_sync`=blit wait+bookkeep); dirty⇒upload / clean⇒untouched removes the redundant hash read (`sync_prepare` 95.9→34.8); blit wait folded (`hold_sync` 124.4→29.1); quiet host 298.3→141.8, wall 466.9→229.8, gpu_idle 331.2→120.3; probe stays 0; offline present **320/320**; unit tests green; arm64 sha16 `4a3634ae1d1e95ff`; must-hash floor named (DXGI 115 / no pool wrap / no dirty oracle).
- **ASSUMED:** residual `sync_prepare` ~35 ms is non-hash prepare + must-hash floor traffic; residual `hold_sync` ~29 ms is bookkeep without the CPU blit wait.
- **BLOCKED:** none for this task’s bar (hash read + blit wait). Whole-frame vs 600 is already cleared on quiet wall/host.
