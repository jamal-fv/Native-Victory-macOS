# Visuals landed — image model + shader refusals

Branch `fix/visuals-landed` from `vibe/console-budget-footprint-639` (`c634b25b`).
Lands `fix/shader-refusals` and `perf/mac-image-model` (cherry-picked; both classes kept).

## Merge

| Commit | Class |
|---|---|
| `2f360a69` | image dword 5 from getDimensions |
| `bcd0cb38` | image dwords 6–7 as 0 (no host DCC) |
| `082d2e72` | spilled lane-mask joins numbered (#574) |
| `2311a894` | metal: load shader libraries from memory (#650) |
| `df94139e` | image dword 0 = host `gpuAddress` of wrapped backing |
| `737e8838` | load image host address only when the program reads it |
| `0eba7058` | `Layout::runs` notes + mac-image-model report |
| `f2793951` / `923b34d6` | render-refusals-2 reports |

Binary: `target-vland-arm/aarch64-apple-darwin/release/victory` arm64 sha `83dd28358bede811…`.

## Tests

Shipping tip already fails 4 tests (`a_merge_of_another_mask…`, `a_branch_on_a_first_lane…`,
`the_mapping_list_is_read_again…`, `revived_covered_placed…`). Same four fail after the landing —
not introduced here.

Class tests green: `image_descriptor_dwords_5_to_7_read_as_data`,
`a_mask_spilled_to_a_vgpr_lane_and_read_back_at_a_join_has_a_number`,
`a_join_of_two_compares_is_no_spilled_mask`,
`image_gpu_address_fills_view_address_dword_0`.

## Corpus (refused-299, 6141 containers, `-j 4`)

Sweeps outside the repo: `rca/shader-refusals-sweeps/visuals-landed/{before,after}.tsv`.

| | before (shipping tip) | after (landed) |
|---|---:|---:|
| ok | 4669 | **4708** |
| refused | 1472 | 1433 |
| image dwords N–N | 208 | **0** |
| image base address dword 0 | 1 | **0** |
| program input | 209 | **0** |

`tools/corpus/compare.sh before.tsv after.tsv`:

| | |
|---|---|
| Newly translated | **39** (compute 3, pixel 36) |
| REGRESSIONS | **0** |
| Other reason now | 420 (compute; mostly → buffer dword 1 / other-width / ALU) |
| Output changed | 4199 (compute 724, pixel 3179, vertex 296) |

Newly translated breakdown:

| n | was |
|--:|---|
| 20 | lane mask … not written by a scalar ALU |
| 11 | image dwords N to N |
| 6 | lane mask … shifted on the host's lanes |
| 2 | lane mask … a program input |

Output changed: already-ok programs that rebuild image descriptors / spill masks emit different
DXIL once dword 0 is the host `gpuAddress`, dwords 5–7 are host values, and spilled mask joins
are numbered — fingerprint churn, not a behaviour regression (same pattern as #448 in the texvis
harvest).

## World measure

Quoted shipping baseline (not re-measured): world `no_pipeline` ~180/frame cumulative
(`no_pipeline=782,871` at frame 4288); wall 336 ms, gpu 151 ms. Overlap2 clean depth-1:
wall 314.1.

After run: `next-000572.log` (900 s, frame 5120, budget 4348 + drop-top-mip, sha `83dd28358bede811`).

| | at frame 4288 | world window np/f (3008–end) |
|---|---:|---:|
| Quoted baseline | no_pipeline=782,871 (~182.6/f cum) | — |
| After 572 | no_pipeline=728,699 (~169.9/f cum) | ~480.6/f |
| Shipping tip 544 (same tip family, no these classes) | — | ~479.0/f (3008–3328) |

Matched window vs shipping tip `next-000544` (frames 3008–3328, df=320):

| | ship 544 | after 572 | delta |
|---|---:|---:|---:|
| no_pipeline / frame | 479.01 | 479.58 | **+0.6** (flat) |
| encoded / frame | 4406.76 | 4417.44 | **+10.7** |
| drop / frame | 111.87 | 111.56 | **−0.3** |

`run-summary.sh --compare next-000544 next-000572` (unique reason+shader):

| before | after | change | reason |
|------:|------:|-------:|---|
| 52 | 0 | **−52 gone** | image dwords N to N |
| 52 | 0 | **−52 gone** | program input |
| 1 | 0 | **−1 gone** | image base address dword N |
| 19 | 95 | **+76** | buffer dword 1 (address high / stride / swizzle) |

**CONFIRMED:** named classes cleared (52+52+1). **CONFIRMED:** ~**11 encoded draws/frame**
come back on the matched window. **CONFIRMED:** `no_pipeline` rate stays ~479/frame — mass
moves to buffer dword 1, so those draws still lack a host pipeline until the next wall falls.

## Pixel proof

`VICTORY_FRAME_DUMP=f2800` → `dumps/visuals-landed/after-f2800.ppm`
(sha `5f89c8380b4ceb33`, 1920×1080, mean_rgb 46.22, nonzero 93.1%).

Dump log: `frames=2800`, pipelines=1348, refused list has **no** image-dwords / program-input
lines (those classes gone); remaining refusals are buffer dword 1, other-width, lane-mask joins,
mesh half mismatch, etc.

Cross-run compare to shipping overlap `epoch-depth1-f2800.ppm` (not same pose; 93% pixels differ):

| signal | count | frac |
|---|---:|---:|
| baseline lit → dark (corruption) | 2163 | **0.10%** |
| baseline dark → lit (addition) | 34382 | **1.66%** |

**ASSUMED** (cross-run pose): recovered draws do not corrupt the lit baseline (0.10% darkening is
noise vs 1.66% new lit). Pose-aligned shipping dump attempted as `next-000580` with
`target-consol-ship` (sha `d7cab59675276b6b`); run reached frame 4018 but emitted no `frame dump`
line (`f2800` unsupported or present-counter mismatch on that binary) — **BLOCKED** on
pose-aligned A/B.

## GPU cost with / without recovered draws

| | wall_med | gpu_med | draws_med |
|---|---:|---:|---:|
| Quoted shipping (without) | 336 | 151 | — |
| Shipping tip 544 (without these classes) | 359.1 | 167.6 | 4364 |
| After 572 (with) | **325.9** | **140.7** | 4226 |

~11 extra encoded draws/frame did **not** push GPU up; gpu_med is flat-to-down vs the quoted
151 and vs tip 544. **CONFIRMED cheap** at this recovery size (headroom / noise), not expensive.

## Remaining ~180 / bindless GPU-VA

World `no_pipeline` rate is still ~479/frame after the landing. The cleared classes mostly advance
to **buffer dword 1** (host still has no title-style buffer GPU VA in `descriptor_data`). That is
the same design decision as image dword 0 was — how the host hands a title VA to a shader.

**Verdict: wait for GPU cost to fall first.** GPU is already the wall (~141 ms, the 4.6×). Chasing
the remaining bindless VA now would recover more draws/dispatches into a frame that is already
GPU-bound; the ~11/frame we just got were cheap only because so few fully translated. The next
wall (379 corpus computes on buffer dword 1) is large enough to matter.

## Verdict

- **CONFIRMED** — both classes merged; corpus **0 regressions**; +39 newly translated; world
  named refusals −52/−52/−1; ~**11 encoded draws/frame** recovered; GPU with landing
  wall 325.9 / gpu 140.7 vs quoted without 336 / 151 (recovered draws cheap).
- **ASSUMED** — pixel dump adds lit content without corrupting baseline lit pixels (cross-run
  pose; 0.10% darkening vs 1.66% new lit).
- **BLOCKED** — pose-aligned shipping `before-f2800` A/B: `next-000580` ran to frame 4018 on
  `target-consol-ship` but wrote no frame dump. Remaining ~479 no_pipeline/frame need a title
  GPU-VA design; defer until GPU ms falls.
