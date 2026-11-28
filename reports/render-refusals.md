# Render refusals: harvest of open shader PRs

Branch `fix/textures-visuals` (base `vibe/console-budget-footprint-639`). Goal: recover dropped world draws
that leave the scene nearly black (next-000376.log: 5386 draws, 355 dropped from refused programs).

Corpus: `rca/refused-299` (6,141 containers). Sweeps outside the repo under
`rca/shader-refusals-sweeps/texvis-harvest/`. Bar: **no regressions**.

## World ranking (next-000376.log, refused shader lines)

| Draws | Refusal class | Upstream | This harvest |
|------:|---|---|---|
| 52 | lane mask … read as data: a program input | #574 (claimed, no PR) | **BLOCKED** — see below |
| 52 | image descriptor dwords 5–7 | #540 / PR #648 | not harvested here |
| 42 | lane-mask join … at a join of several edges | #434 → PR #466 | harvested |
| 20 | buffer dword 1 (address / stride / swizzle) | PR #387 | harvested |
| 19 | lane-mask join … on the host's lanes | #444 → PR #448 | harvested |
| 11 | lane-mask join … value the translation could not make | (partial #466) | partial |
| 9 | a lane mask read as data | — | — |
| 9 | lane mask … written by a scalar … other width | — | — |
| 6 | view address … buffer's stride or swizzle | PR #387 | harvested |
| 5 | view address … buffer's record count or format | PR #387 | harvested |
| 4 | mesh / half user mismatch | — | — |

## Commits

1. `19788eed` — harvest #466 (per-lane mask joins)
2. `6ab837a1` — harvest #448 (host-wave lane-mask joins + EXEC-masked skip reads)
3. `5ffe6ca5` — harvest #387 (buffer descriptor stride / record count / type)

Conflict notes (kept our tree's structure):

- **#466:** kept HEAD's `fill_numeric_masks` drain loop; added PR's `idom` for `dominates_join`.
- **#448:** kept #466 helpers (`restored_mask`, …); merged `host_uniform_join` / `host_number` into the same loop.
- **#387:** kept HEAD's opaque-key texture gate in `address_words`; `classify()` quick-mirror path now
  writes `buffer_words` (same dword 2/3 layout); mirror tests updated.

## Sweep results (refused-299)

### PR #466 vs pre-harvest baseline

- Newly translated: **16** (compute 8, pixel 2, vertex 6)
- Regressions: **0**
- Output changed: **0**
- Other reason now: 2 (still refused, different lane-mask-join message)
- Classes that stop being dropped (among the 16): join-of-several-edges (4), "could not make" (6),
  host's-lanes (6 vertex)

### PR #448 vs after #466

- Newly translated: **1** (compute `288d43370f94f9e2`, was join-of-several-edges)
- Regressions: **0**
- Output changed: **1790** (compute 10, pixel 1758, vertex 22) — confirmed on a single pixel re-sweep;
  #448 widens scalar-flag / BFE / EXEC-skip recognition so already-ok programs emit different DXIL.
- Other reason now: 0

### PR #387 vs after #448

- Newly translated: **53** (compute 1, vertex 52) — all were
  `a view address field the table gives as 0: a buffer's record count or format`
- Regressions: **0**
- Output changed: **6** (compute; unused dword 2–3 loads, as in the upstream PR)
- Other reason now: 38 (record-count / stride refusals that now hit a later refusal:
  20 → lane mask read as data, 15 → narrower swizzle/#407 message, 3 → other descriptor reads)

### Full harvest vs baseline

- Newly translated: **70** (compute 10, pixel 2, vertex 58)
- Regressions: **0**
- Output changed: 1789 (dominated by #448's fingerprint churn)

## Draws recovered (ranked)

From the world ranking, classes covered by this harvest (ASSUMED until a post-harvest world run):

| Rank | Draws | Class | PR | Status |
|-----:|------:|---|---|---|
| 1 | 42 | lane-mask join … several edges | #466 | recoverable |
| 2 | 20 | buffer dword 1 | #387 | recoverable (host words; some still refuse as dword-1 data) |
| 3 | 19 | lane-mask join … host's lanes | #448 | recoverable |
| 4 | 6 | buffer stride / swizzle (view address) | #387 | recoverable |
| 5 | 5 | buffer record count (view address) | #387 | recoverable |

**ASSUMED recovered: 42 + 19 + 20 + 6 + 5 = 92 of 355 dropped draws** (~26%).

Still dark without: **52** program-input (#574) + **52** image dwords 5–7 (#540/#648) = 104 draws,
plus smaller classes (11+9+9+4…).

## #574 — BLOCKED

Issue #574 is assigned/claimed; there is no translation PR. The open write-up says the message
"a program input" is wrong (spilled mask join), and that **accepting those joins does not newly
translate** until image dwords 5–7 (#540) and buffer dword 1 land: of 209 such containers, 176 then
refuse at image dwords 5–7 and 15 at buffer dword 1. Corpus baseline still has **209** "program input"
refusals; this harvest does not change that count. No free sub-case to take without #540/#648.

## Verify commands

```bash
tools/corpus/compare.sh \
  <outside>/texvis-harvest/baseline-pre-harvest.tsv \
  <outside>/texvis-harvest/after-466.tsv
# likewise after-448.tsv, after-387.tsv
```

Unit tests run for each harvest's new cases (arm64 release, no `--target`).
