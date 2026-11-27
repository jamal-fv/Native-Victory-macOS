# Black PPM root cause: Shared `getBytes` without GPU wait

## Proof (offline, no title run)

ObjC / Metal on Apple Silicon Shared storage:

1. Clear RT to red, `commit`, **no** `waitUntilCompleted`, immediate `getBytes` → **nz=0** (black).
2. Same after `waitUntilCompleted` → solid red.
3. 4K×50 trials without wait: **1/50** fully black before wait (race under load).

253 had `DEBUG_PS_RED`+`VS_TRI`, `encoded==recorded`, dump at ~46s → PPM nz=0. Dump path called `read_texture` → `getBytes` with **no** flight wait. Dump also runs **before** `PresentX` queues.

## Fix

`victory_metal::gfx::wait_gpu` polls FLIGHTS empty; `read_texture` calls it before `getBytes`.
Unit: `read_texture_sees_gpu_clear_after_wait`.

Dump log now includes `nonzero` / `redish` counts.

## Not this bug

Eye-black with **real** shaders (green=0 after present probe wait) is content/binding (docs: remirror + root layout). Sync fix makes DEBUG/PPM trustworthy again; do not relaunch prove until next intentional binary promote.
