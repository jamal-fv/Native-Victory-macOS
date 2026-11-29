# Mac-native texture path: wrap + GPU detile + dirty-range probes

Branch: `perf/mac-texture-path` @ `b23ded9e`  
Base: `perf/encode-replay` @ `e341c9cf`  
Binary: `target-mactex-arm/aarch64-apple-darwin/release/victory` arm64 sha16 `c3a18e1d159062af`

## Quoted baselines (not re-measured)

| source | wall | host | gpu | sync_probe | probe_reads | sync_prepare | notes |
|---|---:|---:|---:|---:|---:|---:|---|
| run **994** (feed-rate) | ~560 | — | — | **237.9** | **61440** | **93.0** | scan+copy bill 331 ms |
| run **600** | **282.5** | **224.3** | **95.5** | — | — | — | lock-merge quote |
| feed-rate **994** idle | 538.5 | 178.4 | 107.2 | — | — | — | gpu_idle **421.4** (frac ~0.80) |

## Change

| Commit | Class |
|---|---|
| `2f1f87e6` | Wrap title pages + GPU detile (`VICTORY_GPU_DETILE`) + dirty-range probe skip (`VICTORY_TEXTURE_DIRTY`) |
| `b23ded9e` | `gpu_idle` / `gpu_idle_gaps` meter (for feed-rate comparison) |

### 1. Wrap, do not copy (`VICTORY_GPU_DETILE`, default on)

Sampled textures that `PoolTable::resolve` to one pool run plan `Layout::runs` in `prepare` and upload via `upload_texture_runs`: Metal wraps the title pages (`newBufferWithBytesNoCopy`) and blits runs into the linear texture. One blit CB wait per `sync_apply_bookkeep` (`flush_texture_uploads`).

**Floor (still CPU):** DXGI format 115 (host nibble swap); textures that do not resolve to one pool run / foreign memory (gather fallback or full CPU detile).

### 2. Dirty-range probes (`VICTORY_TEXTURE_DIRTY`, default on)

Probe reads run only when:

- the texture's title range overlaps `PoolTable::dirty()` (map/unmap/release ranges from `be5b5bd3`), or
- the write-watch `TextureSkip` oracle is active and the staging pages are dirty / unarmed.

Pool-clean + write-clean (or no write oracle) ⇒ **no byte read**. Scanner + unloaded still feed `watch.dirty` for prepare. Rule is exact ranges, not a heuristic.

### Tests

| test | result |
|---|---|
| `victory-formats` `runs_match_detile` | ok |
| `gpu_detile_runs_match_cpu_detile` | ok — **byte_diffs 0** |
| `dirty_range_overlap_is_always_noticed` | ok — overlap / Full / write-dirty always probe; clean skip |

## After (run **1013**)

World filter: `draws≥1500`, `wall<2000`. n=54 (quiet `wall<800`: n=36). Harness did not print `ARM EXIT` (process tree ended before return; no new DiagnosticReports).

| leg | n | wall | host (`guest_host`) | sync_probe | probe_reads | sync_prepare | hold_sync | gpu | gpu_idle | gpu_span | draws | cmds | passes_c |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| quoted 994 scan | — | ~560 | — | **237.9** | **61440** | **93.0** | — | — | ~421 | — | — | — | — |
| quoted 600 | — | **282.5** | **224.3** | — | — | — | — | **95.5** | — | — | — | — | — |
| **1013** all | 54 | 515.0 | 375.5 | **0.1** | **4** | 108.5 | 167.7 | 126.3 | 402.5 | 517.2 | 4600 | 9365 | 110 |
| **1013** quiet | 36 | 466.9 | 298.3 | **0.1** | **3** | 95.9 | 124.4 | 128.9 | 331.2 | 452.2 | 4610 | 9379 | 110 |

`probe_reads==0` on 18/54 world frames; p95=4096 (dirty Full / write-watch bursts).

### What moved

- **probe_reads** 61440 → **4** (median); **sync_probe** 237.9 → **0.1** — dirty-range rule.
- Offline present **320/320** (world-522 `--memory`).

### What did not

- **sync_prepare** stays ~96–108 ms: prepare still CPU-reads+hashes dirty textures before GPU detile; GPU path removes linear staging/detile, not the change-hash read.
- **hold_sync** ~124–168 ms includes the one blit-CB wait per apply.
- **gpu_idle** / **wall** do not fall to the 600 quote (idle still ~0.73 of span on quiet); host prep-before-commit floor from feed-rate remains.
- Game frame dump not taken this session (no `VICTORY_FRAME_DUMP`); pixel proof is offline present.

## Verdict

- **CONFIRMED:** dirty-range probe skip cuts `probe_reads`/`sync_probe` by large factors (61440→4, 237.9→0.1) with the named rule; GPU detile byte-identical to CPU (`byte_diffs 0`); offline present 320/320; unit tests green; arm64 build `c3a18e1d159062af`; floor named (DXGI 115 / no pool resolve).
- **ASSUMED:** quiet-box host/wall would track further once prepare skips the hash read on dirty-proven GPU wraps and blit waits fold into title CBs.
- **BLOCKED:** whole-frame host/wall/gpu_idle prize vs 600 — sync_prepare+hold_sync still dominate; run 1013 ended without harness `ARM EXIT` (no crash report); game pixel dump not captured.
