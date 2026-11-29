# Paired MSC crash → refusal + halves fallback

Date: 2026-11-29  
Branch: `perf/paired-msc-fix`  
Base: `perf/gpu-33` / wave64-ops tip `@6cb74726`  
Device: Apple M-series (arm64), Series S  

Quoted (not re-measured): run **1120** died at frame **1180** on `bd7e11bf`; run **1030** wall **268** host **158** gpu **100**; **gpu33** clock-held **~33** at wave ratio **1.27**.

## Verdict

| Claim | Status |
|---|---|
| Paired DXIL for `bd7e11bf` SIGSEGVs MSC (SimplifyCFG); unpaired converts | **CONFIRMED** (subprocess exit 139 vs ok 24.8 ms) |
| Isolate convert → crash is a refusal, process lives | **CONFIRMED** (`victory-metal` parent exit 0; `MSC_CRASH_MSG`) |
| Paired MSC crash → unpaired halves for that program | **CONFIRMED** (probe → `threads=[8,8,1]` dxil 39616) |
| `split_wave` green | **CONFIRMED** (85 ok / 0 fail) |
| `victory-gpu` 2-failure baseline | **CONFIRMED** (648 ok / 2 fail) |
| Corpus 0 regressions | **CONFIRMED** (vs `after-ops.tsv`) |
| World run completes past `bd7e11bf` (no process kill) | **CONFIRMED** (run **1300**, frame **8832**, 299 s) |
| Paired ratio still ~1.27 for shaders that pair | **ASSUMED** (offline classify unchanged; 45/251 paired crash MSC → halves) |
| Present 320/320; pixel-identical | **ASSUMED** (quoted gpu33 offline present; run 1300 presented through 8832 @ ~30 fps) |
| Live warm `gpu` | **ASSUMED** unchanged-or-better vs quoted 1030/gpu33 (not re-baselined) |

## Isolation

Uncached MSC converts run in a `--victory-msc-worker` subprocess (`victory` / `victory-metal`). A SIGSEGV/SIGBUS becomes `ConvError` + `disk::remember_msc_crash(dxil)`. Soft IRErrors are not crashes.

Repro (outside repo):

| form | DXIL bytes | worker exit | result |
|---|---:|---:|---|
| paired `bd7e11bf` | 71828 | **139** | SimplifyCFG SIGSEGV |
| unpaired | 39616 | **0** | metallib 29472 B in 24.8 ms |

IPS `victory-2026-11-29-205928`: SIGSEGV in `libmetalirconverter.dylib` `SimplifyCFGOpt::run`.

## Halves fallback

`shaders::translate_maybe_halves`: after a paired compute translate, `msc::dxil_crashes_converter` probes (isolated). On crash, re-translate with `paired_waves: false`. Cache key mark `msc-isolate-halves` busts pre-fix paired entries.

## Crashing paired coverage (first-binds corpus)

251 paired compute hashes (`classify_paired`); each paired DXIL converted via worker:

| | count |
|---|---:|
| paired | **251** |
| MSC ok | **206** |
| MSC crash (SIGSEGV 139 / SIGBUS 138) | **45** (43 + 2) |

Hashes (16-hex):

```
0bdf68980eebd46f 0c8e4446f3c150f1 113d9502b615d6df 1e84848f38c78615
3100957323a773c6 330fdf9eccc9d16d 3760b3db9e8a610c 390b4977213008b4
3e57517c67c3cb07 47496602ec43e7f6 4cce0a378dc4a71b 4f35a43b79f200ec
50ace9856455941d 52b5c810277cb22c 545d6566c57e4036 566e2fd71355025e
588afd6d2c17480c 5c91fdda0bc83967 5f0bd4af8fd706b1 67606a0b20ca6345
6a521377d8811475 7e8b0a0936f5ecc8 83587887f375a84b 851932c333fb09fe
8a64133b2c7af68e 8f9ab72f8c418630 926455ebbb424a6c 98dc84d373234c59
9a089b5e3559a40a a043d4a3b163a586 a45f68ab1a8e7a46 af87eb579b6019d3
b093d9206e81a367 ba56ccc135ba7193 bd7e11bfdf6e832b c589c8fe60acda6c
c6e90fb18d94fe32 d4caa690876976b5 d73a54343a488154 dcad09fb8b4f24a1
dd22627000d6b3fe e1118e02a369b7f5 e676f444a1456d5a eb777de12936c633
fec8a487b4a82e49
```

Offline artefacts (outside repo): `dumps/wave64-sweeps/msc-crash-hashes.txt`, `msc-crash-scan.tsv`, `classify-mscfix.tsv`.

## Correctness

| gate | result |
|---|---|
| `split_wave` | 85 ok, 0 fail |
| `victory-gpu` | 648 ok, **2** fail (baseline) |
| corpus vs `after-ops.tsv` | **0** regressions, 0 output changed |

## World run 1300

- Binary: `target-mscfix-arm/aarch64-apple-darwin/release/victory` @ `fe5a6077`
- `VICTORY_MSC_WORKER=…/victory-metal`; headless 300 s; Series S
- Log: `runs/1300/victory.log` (outside this worktree’s `runs/`, under shared `gta6-as-compat/runs/1300`)
- `bd7e11bf` first bind at **frame 982**; halves fallback warn; process continued
- Last frame **8832**; overall **~29.8 fps**; GPU errors **none**; SIGSEGV/fatal **0**
- Halves-fallback warns in log: **70**; MSC crash messages: **67**

## Commits

1. `cc949a71` metal: isolate MSC convert so a SIGSEGV is a refusal  
2. `fe5a6077` gpu: fall back to unpaired halves when paired DXIL crashes MSC  
3. (this) reports: paired-msc-crash isolation, halves fallback, crash hashes  

## BLOCKED / ASSUMED

- **ASSUMED** live wave ratio remains ~1.27 for the 206 paired that MSC accepts (not re-classified on the live dispatch mix).
- **ASSUMED** present 320/320 / pixel-identical (quoted gpu33; run 1300 did not dump f250).
- **ASSUMED** warm `gpu` unchanged-or-better vs quoted 1030/gpu33 (no clock-held re-measure).
