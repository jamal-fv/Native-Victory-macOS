# Prove card — CopyTextureRegion → Metal blit (intentional #2)

**Date:** 2026-11-26  
**Worktree:** `upstream/Native-Victory-arm64-recomp`  
**Binary:** `CARGO_TARGET_DIR=target-copytex` → `target-copytex/release/victory`  
**Mode:** OFFLINE — built only; do not launch.

## Change

Common-case macOS `CopyTextureRegion` no longer always `dropped_op`. Gate → `glue::copy_texture` → `Cmd::TextureCopy` → `BlitOp::TextureCopy` → Metal `copyFromTexture_toTexture`.

**Accepts (success path):** both `kind==0` (subresource), subresource index 0, dest origin `(0,0,0)`, null or full box, distinct realized 2D textures, same host WxHxformat, no depth/stencil.

**Still drops:** footprint / buffer↔tex, partial boxes, non-zero xyz/subresource, arrays/3D, depth, format convert, `CopyResource` texture path.

## Success metric (next prove)

In `native draws so far` past frame ~3000 (keys / world):

1. **`texture_blits > 0`** — copies encoded onto the host list (new field), **or**
2. **`texture_copies` (dropped) down** vs baseline `keys-234352.log` (`texture_copies=67` all drops).

Prefer (1): successful common-case copies must not bump `DROPPED_KINDS[3]`.

## Build

```text
CARGO_TARGET_DIR=target-copytex cargo build --release -p victory
→ OK (2026-11-26)
```

## Files

- `crates/victory-backend/src/resources.rs` — `BlitOp::TextureCopy`, `Format::is_depth`
- `crates/victory-metal/src/gfx.rs` — encode `copyFromTexture_toTexture`
- `crates/victory-gpu/src/native/{list,host,glue}.rs` — Cmd / prep / group / glue
- `crates/victory-gpu/src/list.rs` — macOS gate

## Explicit non-goals this card

- No game launch.
- No unit blit test in this turn.
