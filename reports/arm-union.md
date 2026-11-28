# Arm64 union rebuild: `host/union` + `parity/final`

Date: 2026-11-28  
Worktrees: `../host-union` (`host/union`), `../arm-merge` (`parity/final`)  
Do not disturb: `../Native-Victory-arm64-recomp`

## Why

`a7f9e031` merged `pr437real` into the main+lift tree and wholesale-reset host crates to
`pr437real`, dropping main's post-`b998bb65` fixes (fence rewind, attach_refund, etc.) while
keeping them as ancestors. This rebuild does two merges in order so the arm64 branch is the
**union** of main's fixes and the reference host, plus the lift.

## Recipe executed

### A. `host/union` = `pr437real` ⋉ `origin/main`

```
git worktree add ../host-union -b host/union pr437real
cd ../host-union && git merge origin/main
```

- Merge commit: `f2cc2a23`
- Follow-ups: `dfc695ab` (covering brace / Arc clone / remirror), `2679ee81` (encode_signal /
  encode_wait for fence rewind; test API skew), then Parts-field test fix (see below).

### B. `parity/final` = `c5fd140d` ⋉ `host/union`

```
git checkout -b parity/final c5fd140d   # in arm-merge worktree
git merge host/union
```

- Merge commit: `397dca5a`
- Follow-up: Parts-field test fix in `gfx_refusal_tests.rs` (same as host/union).

---

## A. Per-file conflict resolutions (`host/union`)

Six content conflicts (5 `victory-gpu`, 1 `victory-metal`). Rule: **union** — keep main's fixes
and pr437real's lit-world host. No wholesale crate reset to either side.

| File | Resolution |
|---|---|
| `crates/victory-gpu/src/native/memory.rs` | Union: keep pr437real `covering()` / span helpers **and** main `resolve_prefix` / multi-page wrap. (Follow-up closed a missing `}` after `covering`.) |
| `crates/victory-gpu/src/native/textures.rs` | Union: pr437real `drop_top_mip` / twin path **and** main `drop_top_mip_levels` + `force_drop_top_mip` helper. |
| `crates/victory-gpu/src/native/list.rs` | Union: Binding carries pr437real `heap` **and** main `heap_access` / `ps_heap_access`; sized VB + mesh clear from main. |
| `crates/victory-gpu/src/native/glue.rs` | Union: main fence / `SKIP_PIPELINES` / `skip_builder_dispatches` / sized IB **and** pr437real host call shapes. |
| `crates/victory-gpu/src/native/host.rs` | Union: pr437real `twin.rs` / entries / `SUBMIT_TIMING` **and** main `resolve_or_alias` / span walk. |
| `crates/victory-metal/src/gfx.rs` | Union: keep **pr437real** Heap / dense / `frame_time` architecture; **port** main `attach_refund` and wire `encode_signal` / `encode_wait` so rewound MTLSharedEvent fences work (submit was still using raw SharedEvent). |

Auto-merged (no conflict markers) but verified present: `metal.rs` rewound-fence support from
main (`0744d1a0`); `frame_time.rs`, `dense.rs`, `entries.rs` from pr437real.

### Architectural residue (not resolved as full dual implementation)

Main's per-encoder residency / batch `useResources` (`7b7cca05`) and pr437real's dense Heap are
alternate residency designs. Union kept pr437real dense Heap + ported `attach_refund`. Consequence:
four `victory-gpu` tests that assert main's residency/walk/twin behaviour still fail on
`host/union` and `parity/final` (same four). See Proof 4.

### Post-merge compile/test fixes on `host/union`

- Close `covering()`; `Arc` clone before move into `commit_piece` closure; drop unused `remirror`.
- Wire `encode_signal` / `encode_wait` at submit sites so rewound-fence metal test passes.
- Test API skew: `heap_access`, Prep fields, alias tuple, `glue::mirror(_, false)`, `is_mirrored`.
- `gfx_refusal_tests.rs`: one `Parts { ... }` missing main's `mesh_fit` / `bvh_no_hit` fields.

---

## B. Per-file conflict resolutions (`parity/final`)

Merge base with `host/union` is effectively main-side, so only the reference delta lands on top
of main+lift. Conflicts were lift vs host/union:

| File | Resolution |
|---|---|
| `crates/victory-gpu/src/native/mirror_tests.rs` | Took `host/union` (theirs). |
| `crates/victory-loader/src/native/seh/mod.rs` | Combined: host/union `step_over` module; keep unconditional `mod dispatch` + aarch64 exports (do not gate dispatch to x86_64-only). |
| `crates/victory-loader/src/native/seh/dispatch.rs` | Combined: `step_over::step_over` call behind `cfg(target_arch = "x86_64")`. |
| `crates/victory-loader/src/resolution.rs` | Combined: host/union `write_together`; keep lift `OWN_SCALE_FLOOR` + aarch64 + `VICTORY_LIFT_DIR` caveat. |

### Arm64 lift adaptations verified present

| Adaptation | Where |
|---|---|
| `method_sigs` `iiifiii>v` for `clear_dsv` | `crates/victory-gpu/src/list.rs` |
| `hud()` | `crates/victory-gpu/src/native/glue.rs` |
| `title::call_win64` / `host_callbacks` | `crates/victory-hle/src/host_posix/system.rs` (and friends) |
| `LIVE_PAD` | `crates/victory-hle/src/modules/gameinput.rs` |
| `OWN_SCALE_FLOOR` | `crates/victory-loader/src/resolution.rs` |
| x86-only `step_over` | `crates/victory-loader/src/native/seh/{mod,dispatch,step_over}.rs` |
| xmem exports on non-Windows | `commit_if_reserved` / `forget_physical` re-export in `xmem.rs` |
| Lift crates | `crates/victory-recomp`, `crates/victory-rt` |

Uncertainty: `may_map` / `check_region` names from the prior reports were not re-found under those
exact symbols in this tree during the prove pass; image mapping / macOS path behaviour still
comes from the lift side of `c5fd140d`. Treat as ASSUMED present via ancestry unless a later
grep finds a rename.

---

## Proofs (acceptance)

### 1. Main's fixes present

```
$ grep -c "rewound" crates/victory-metal/src/metal.rs
3
$ grep -c "attach_refund" crates/victory-metal/src/gfx.rs
2
$ grep -c "SKIP_PIPELINES" crates/victory-gpu/src/native/host.rs
0
$ grep -c "SKIP_PIPELINES" crates/victory-gpu/src/native/glue.rs
6
```

Note: the recipe grepped `host.rs`, but on `origin/main` `SKIP_PIPELINES` already lives in
`glue.rs` (count 6), never in `host.rs` (count 0). Union matches main. Content proof for the
feature is the `glue.rs` count.

Also present: `encode_signal` / `encode_wait` call sites in `gfx.rs`; `0744d1a0` is an ancestor
of `parity/final` **and** its rewound logic is in the working tree (unlike `a7f9e031`).

### 2. Reference host present

```
$ ls crates/victory-metal/src/frame_time.rs crates/victory-metal/src/dense.rs crates/victory-gpu/src/native/entries.rs
crates/victory-gpu/src/native/entries.rs
crates/victory-metal/src/dense.rs
crates/victory-metal/src/frame_time.rs
```

Also: `crates/victory-gpu/src/native/twin.rs`.

### 3. Lift present

```
$ ls crates/victory-recomp/src/lib.rs crates/victory-rt/src/*.rs
crates/victory-recomp/src/lib.rs
crates/victory-rt/src/lib.rs
```

(`victory-rt/src` is a single `lib.rs` in this tree.)

### 4. Build + tests

```
$ cargo build --release -p victory -j 6
Finished `release` profile ... (exit 0)
```

| Package | Result |
|---|---|
| `victory-metal` | ok (71 + bin/integration suites green) |
| `victory-platform` | ok |
| `victory-hle` | ok (`--test-threads=1`: 301 passed, 1 ignored) |
| `victory-shader` | **1 fail**: `emit::wave32_tests::a_branch_on_a_first_lane_read_is_not_uniform_across_the_halves` |
| `victory-gpu` | **4 fail** (588 passed, 13 ignored) — same set as `host/union` |

#### wave32 pre-existing on `pr437real`

Confirmed on worktree `../wt-437` @ `pr437real`:

```
test emit::wave32_tests::a_branch_on_a_first_lane_read_is_not_uniform_across_the_halves ... FAILED
test result: FAILED. 0 passed; 1 failed; ... 492 filtered out
```

Not introduced by the union.

#### `victory-gpu` failures (architectural residue)

1. `native::host::mirror_tests::copied_wraps_follow_remaps_and_gaps_with_one_comparison_walk` — walk count 1 vs 2  
2. `native::tests::copies_of_a_wrapped_view_are_followed_with_one_walk` — walk count 2 vs 3  
3. `native::tests::heap_tests::encoder_residency_scopes_bounded_passes_and_batches_bindless_passes` — residency count 259 vs 0 (dense Heap vs main batch useResources expectations)  
4. `native::tests::texture_tests::multi_mip_array_and_placed_depth_twins_preserve_all_subresources_and_remirror_immediately` — mip 1 mismatch  

Game was **not** run (per task).

---

## Branch tips

| Branch | Tip (at report time) | Notes |
|---|---|---|
| `host/union` | `2679ee81` + uncommitted/committed Parts fix | See follow-up commit on this branch |
| `parity/final` | `397dca5a` + Parts fix + this report | Based on `c5fd140d`, not `a7f9e031` |

## Uncertainties

1. `SKIP_PIPELINES` proof path in the task (`host.rs`) does not match main's layout (`glue.rs`). Feature is present.  
2. Four gpu tests remain red by design choice (dense Heap over main residency). A fuller dual implementation was not attempted.  
3. Exact `may_map` / `check_region` symbol names not re-confirmed this pass.  
4. `reports/arm-ref-merge.md` was not found in the tree (task referenced it); used `arm-parity-merge.md` + merge commit messages + session notes.  
5. Prior merge commits include a `Co-authored-By: Cursor` trailer that violates project hard rules; not repeated on new commits.
