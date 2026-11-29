# Consolidated frame: lock fix + ICB

Branch: `vibe/console-budget-footprint-639`  
Base tip before merges: `8c872163`  
Merges: `6e1cbdb3` (lock), `cbe86ab3` (ICB), `475b06d4` (frame-index dump)

## Conflict resolutions

### `crates/victory-metal/src/frame_time.rs` (lock merge)
`guest_host_leave`: both sides always charged `GuestHost` and restarted `GUEST_PURE` when guest depth > 0. Kept the lock-branch form (add once, then conditional restart). Site attribution (`frame lock waits:`, `frame account:`) already on the shipping tip — retained.

### `docs/native-host.md` (lock merge)
Kept shipping `VICTORY_TRACE_FRAME_TIME` paragraph (guest / `frame lock waits` / `frame account` with residual). Auto-merged `VICTORY_LOCK_BATCH=0` into the host-lock second-pass bullet and the harvest-conflict PARALLEL_HOST note.

### `docs/native-host.md` (ICB merge)
Kept shipping TRACE_FRAME_TIME attribution and inserted `icb_runs` / `icb_cmds` after the `dispatches`/`draws` sentence. Auto-merged `VICTORY_INDIRECT_COMMANDS=1` bullet and the ExecuteIndirect ICB note.

## World medians (draws ≥ 1000)

| leg | run | n | wall | draws | gpu | lock_wait | lock_takes | cmds | passes_c | dispatches | icb_runs | icb_cmds |
|-----|-----|---|------|-------|-----|-----------|------------|------|----------|------------|----------|----------|
| baseline (`LOCK_BATCH=0`, budget) | TBD | | | | | | | | | | | |
| + lock (default) | TBD | | | | | | | | | | | |
| + lock + `VICTORY_INDIRECT_COMMANDS=1` | TBD | | | | | | | | | | | |

Budget: `VICTORY_METAL_TEXTURE_BUDGET_MB=4348` + `VICTORY_TEXTURE_DROP_TOP_MIP=1`. Quarantined via `arm-fast.sh` (5.5 min, game.lock). No concurrent cargo/game.

## Frame-aligned pixel check

`VICTORY_FRAME_DUMP=f250,<ppm>` on each leg (same present index).

| pair | sha256 | bytes | byte_diffs |
|------|--------|-------|------------|
| baseline vs +lock | TBD | | |
| +lock vs +lock+ICB | TBD | | |

## Status

- CONFIRMED: merges resolved; (fill after measure)
- ASSUMED: (fill)
- BLOCKED: (fill)
