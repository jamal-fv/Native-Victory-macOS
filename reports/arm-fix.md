# Arm64 `parity/final` fix: union residue + two bricks

Date: 2026-11-28  
Branch: `parity/final` @ arm-merge worktree  
Do not disturb: `../Native-Victory-arm64-recomp`, `../wt-437`

## Part A — four red `victory-gpu` tests

### 1. `copied_wraps_follow_remaps_and_gaps_with_one_comparison_walk` (walk 1 vs 2)

**Verdict: update_test** (main's instrumentation is correct)

Union kept main's generation-tagged `title_alias` / `memory.signature` (docs/native-host.md)
and pr437real's asserts that expected a second `alias_signature` SIGNATURES bump on remapped
wrap validation. After a remap, only the comparison walk bumps `SIGNATURES` (actual 1);
remirror still runs (3 writes). Assert retargeted to `walks() == 1`.

One-walk coalescing of copied wraps is intact; the failure was counter skew, not broken follow.

### 2. `copies_of_a_wrapped_view_are_followed_with_one_walk` (walk 2 vs 3)

**Verdict: update_test** (same root cause)

Same instrumentation skew. Main's own test expects `walks() == 2` after remap; pr437real
expected `3 + reaches_out` because wrap validation went through `alias_signature`. Assert
retargeted to `2`. Functional remirror / GPU result unchanged.

### 3. `encoder_residency_scopes_bounded_passes_and_batches_bindless_passes` (259 vs 0)

**Verdict: implement_main** on dense Heap

Real invariant from #382 (`7b7cca05`): with residency sets off, a pass whose shaders never
touch the resource heap must name **0** heap resources. Dense Heap only replaced entry
ownership; it does not justify naming every allocation.

Ported `use_heaps_encoder` / `emit_scoped_ranges` / `STAGE_BIT_*` onto `gfx.rs`, adapted for
`heap.dense` (+ maps fallback). `bind_root_*` only sets heap buffers; residency naming is
encoder-scoped. Residency-set path / `attach_refund` / fence rewind left alone.

### 4. `multi_mip_array_and_placed_depth_twins_preserve_all_subresources_and_remirror_immediately` (mip 1)

**Verdict: implement_main** into `twin.rs`

Real invariant from #436: depth twins must cover full mip × slice set. pr437real's `twin.rs`
shortcut created mip0/slice0-only planes; AGX OOB on `mipmapLevel` ≥ 1 caused the mismatch.

- `Twin::new` / `Twin::copy`: full `desc.mips` × layers; per-subresource routes
- `CopyDepthPlane`: `mip` / `slice` fields; Metal blit encodes them
- `twin_plane`: Texture2D (4) and Texture2DArray (5), any mip; mirror uses view mip/slice range

Do **not** silence the test to accept mip0-only.

---

## Part B — cherry-picks

### `perf/gate-batch` (`../wt-gate`)

| Commit | Result |
|---|---|
| `b1f18aca` metal: one gate dispatch per ExecuteIndirect | Conflict in `gfx.rs` only: kept HEAD `use_heaps_encoder`, applied batched gate loop on top. Follow-up: dropped unused `named` Vec (bind_root no longer takes it after residency port). |
| `5ebd66c6` test: measure / prove batched == one-per-record | Clean |
| `20273c12` docs: `reports/gate-batch.md` | Clean |

Flag: `VICTORY_GATE_BATCH` (default on; `=0` restores one-per-record).

### `arch/change-proportional` (`../wt-arch`)

| Commit | Result |
|---|---|
| `06dc12ec` reports: design | Clean |
| `c1bf33d3` platform: dirty pages on write watch | Clean |
| `c5c2c1ab` gpu: remirror dirty descriptor pages | Clean (auto-merged host/glue/mod) |

Flag: `VICTORY_CHANGE_PROPORTIONAL` (default off; any value enables).

Reference `gfx.rs` dense / `frame_time` kept throughout.

---

## Prove

Commands (PATH with Homebrew + rustc 1.98.1 aarch64):

```
cargo build --release -p victory -j 6
cargo test -p victory-gpu -p victory-metal -p victory-platform -p victory-hle -- --test-threads=4
grep -c rewound crates/victory-metal/src/metal.rs
ls crates/victory-metal/src/frame_time.rs crates/victory-metal/src/dense.rs
```

### Greps / files (confirmed before full suite)

```
rewound count: 3
crates/victory-metal/src/dense.rs
crates/victory-metal/src/frame_time.rs
```

`VICTORY_GATE_BATCH` wired in `metal.rs` + `docs/native-host.md`.  
`VICTORY_CHANGE_PROPORTIONAL` wired in `change_proportional.rs` + host remirror + docs.  
`reports/gate-batch.md`, `reports/change-proportional.md` present.

### Build

```
$ cargo build --release -p victory -j 6
Finished `release` profile [optimized + debuginfo] target(s) in 58.77s
(exit 0)
```

First attempt after gate-batch cherry-pick failed with `E0282` on unused `named: Vec<_>` in
`encode_compute` (bind_root no longer takes that list after the residency port). Fixed and
rebuilt green.

### Tests

```
$ cargo test -p victory-gpu -p victory-metal -p victory-platform -p victory-hle -- --test-threads=4
```

| Suite | Result |
|---|---|
| victory-gpu lib | ok. **597** passed; 0 failed; 14 ignored |
| victory-hle | ok. **301** passed; 0 failed; 1 ignored (+ filtered bins) |
| victory-metal lib | ok. **71** passed; 0 failed; 1 ignored |
| victory-metal integration (render/resources/mesh/…) | all ok (incl. gate-batch equivalence tests) |
| victory-platform | all ok |

Gate-batch test compile needed `heap_access: Default::default()` on two new `Dispatch`
initializers in `tests/resources.rs` (field from #382; absent on the pr437real-based brick).

Game was **not** run.

---

## Commits on `parity/final` (this work)

1. `55aaab3e` parity/final: resolve four victory-gpu union residue tests
2. gate-batch trio (`b1f18aca` / `5ebd66c6` / `20273c12`) with gfx conflict resolution
3. change-proportional trio (`06dc12ec` / `c1bf33d3` / `c5c2c1ab`)
4. follow-ups: unused `named` Vec; `heap_access` on gate-batch Dispatch constructors
5. this report

## Uncertainties

1. `can_write` for scoped residency is inferred at emit time from texture `ShaderWrite` (not stored on dense entries as on main). Matches the residency test; long-run hazard ordering under dense not re-proven with a game run.
2. Gate-batch default is **on** (`VICTORY_GATE_BATCH` unset → batch); change-proportional default is **off**. Matches the source branches.
3. Co-authored-By trailers from source cherry-picks were stripped where they appeared (project hard rule).
