# Arm64 parallel host: per-frame work off the single `TITLE` lock

Date: 2026-11-28  
Branch: `perf/arm-parallel` (from `perf/arm-change-signal` / `parity/final`)  
Prior: `reports/arm-fix.md`, `reports/arm-change-signal.md`, `docs/host-lock-second-pass.md`,
`docs/host-lock-third-pass.md`

## Root cause (established; not re-derived)

A world frame is ~420–520 ms of **host CPU**. `VICTORY_TRACE_FRAME_TIME=1` shows `TITLE`
held ~79 % of the frame on ~1 core, with `lock_wait` an order of magnitude above the frame
(many title threads queue on it). The console uses 8 cores; we use ~1. Change-proportional
work (`VICTORY_CHANGE_PROPORTIONAL`, `reports/arm-change-signal.md`) cuts bound-scaling
reads; what remains still runs on one thread under one lock.

Issue #461's world-frame split (prep ~401 ms/s vs encode+commit ~41 ms/s) confirms the
remaining cost is **preparation under `TITLE`**, not Metal encoding. This design does **not**
start with the submission / encode path.

## Inventory: per-frame host work

| Stage | Where | Today | Independent? | Under `TITLE`? |
|---|---|---|---|---|
| List recording (scalar / topology / viewport / …) | `glue::with_plain_list` | Per-list mutex when `VICTORY_LIST_LOCAL` (default on) | Per-list yes | No (list mutex only) |
| List recording (root table / draw prep / Rc clone) | `glue::with_list` | Global + list | Touches shared `Rc`s | Yes (`hold_list`) |
| Device `Create*View` / `CopyDescriptors` mirrors | `glue::mirror*` | Batched under one take (`VICTORY_MIRROR_BATCH`) | Distinct heaps' entries yes; shared decode cache / resource epoch no | Yes (`hold_mirror`) |
| Texture probe snapshot | `Title::probe_jobs` | CPU metadata copy | Snapshot only | Yes (`hold_sync`) |
| Texture probe reads | `textures::read_probes` | Serial loop, off lock | Per-key yes | No (`sync_probe`) |
| Texture prepare (read / hash / detile) | `textures::prepare` | Up to 6 scoped threads, off lock | Per distinct texture key **yes** | No (`sync_prepare`) |
| Texture upload / bookkeeping | `Title::sync_apply` | Serial apply | Metal upload order + host maps | Yes (`hold_sync`) |
| Descriptor remirror (bound tables) | `NativeHost::remirror_tables` in `prep` | Serial per table under submit | **Distinct heaps' record scans** yes; writes that bump `resources_epoch` (depth twin) force serial exact loop | Yes (`hold_submit` / remirror) |
| Typed promotion / root args / page follow | `NativeHost::prep` | Serial per command | Depends on remirror + shared host | Yes |
| Residency-set reconcile / `commit_set` | `victory-metal` heap | One add/remove per allocation; publish then finish | **No** — must stay single-threaded per heap set | Yes (inside submit) |
| Pass encode (compute / render / blit) | `Metal::submit_passes` | Serial on submitting thread | Distinct passes' *encoding* mostly yes; **commit order** and event waits no | Yes |
| Queue commit / fence signal-wait | queue + `ORDER` mutex | One submission at a time | **No** — title order | Yes + `ORDER` |
| Timer pump / fence copy-back | timer thread | Skips idle takes (`VICTORY_TIMER_IDLE`) | Must observe completions | Yes (`hold_timer`) when needed |

### What is already off the lock

Second pass already moved: plain list updates; texture probe reads (snapshot under lock,
read outside); texture prepare fan-out; byte copies for descriptor copies; idle timer skips.
`prepare` is grandfathered multi-threaded **without** `VICTORY_PARALLEL_HOST` (see below).

### What must stay serial

1. **Submission order** — `ORDER` mutex in `glue::submit`; title `ExecuteCommandLists` order.
2. **Residency-set commit** — `Heap::commit_set` / dense slab reconcile: at most one add or
   remove per allocation, never both; finish only after publish (third pass invariants).
3. **Single Metal queue ordering** — commits, encoded waits/signals, held work pumping.
4. **`sync_apply` host maps** — serial / last-upload / GPU ownership checks reject stale
   prepare results; uploads mutate `Tracked` under the lock.
5. **Any remirror that creates a depth twin** — bumps `resources_epoch` mid-table; the rest
   of that table falls back to the exact per-entry loop (third pass). Cannot run concurrent
   remirrors that share the resource map while a twin may appear.

## New locking discipline (`VICTORY_PARALLEL_HOST=1`)

Default **off**: behaviour matches today's tree (including prepare's existing 6-thread fan-out).

When on, work is scoped by ownership, not by one global mutex:

| Scope | Protects | Parallel across |
|---|---|---|
| Per-list mutex | That list's recorded commands / local state | Other lists (already) |
| Per-heap entry state | Stamps / pending / Metal slab slots of one heap | Other heaps' **CPU classify** of copied record spans |
| Per-texture job | Staging read / hash / detile of one key | Other texture keys (prepare; probes when flag on) |
| Per-queue / `ORDER` | Commit order, residency publish | — (serial) |
| `TITLE` | Shared `Rc` graphs, resource epoch, clean-table marks, upload apply, encode+commit | Shrink holds; never concurrent with a title mutator of the same shared state |

### Ordering rule (preserve second/third pass semantics)

1. Snapshot or copy what a worker needs **under the lock that owns it** (TITLE for host maps /
   heap stamps; list mutex for list state).
2. Run independent CPU work **without** TITLE (or, for remirror classify of distinct heaps,
   on scoped workers that each own a disjoint copied span — no shared `RefCell`).
3. Re-acquire TITLE to **apply** results; reject if serial / generation / ownership moved
   (same rule as texture probes and `sync_apply`).
4. Never apply a worker result that observed a resource epoch older than the apply-time epoch
   when the work could have created a twin (fallback: serial exact remirror for that table).
5. Fail toward today's serial path when a structure cannot be split (shared decode-cache
   mutation, twin creation, single residency set, queue order).

### Title thread vs concurrent reader

A title thread that mutates shared host state (`Create*View`, map/unmap, release, list reset
with Rc drop) still takes TITLE (or the ordered global-plus-list path). Workers started under
a TITLE hold must not touch `RefCell` / non-`Sync` host fields; they only see plain copies.
A reader that runs after unlock (prepare, probes) already races with title stores into staging
/ descriptors; dirtiness and stamp checks remain the correctness boundary (change-proportional
+ existing remirror rules). Parallelism does not widen that race: it only fans out work that
was already defined as independent units.

## Correctness per moved piece

### A. Texture prepare / detile (distinct keys) — ship first

**Claim:** jobs for distinct texture keys share no mutable host state during `Job::read`.

**Argument:** `prepare` already builds `Job` under TITLE (pools `Arc`, staging range, last hash)
and runs `Job::read` off lock. Workers only mutate thread-local scratch and push into a mutex
result vec; results are sorted by index so apply order matches serial. `sync_apply` still
rejects stale serials under TITLE.

**Flag:** when `VICTORY_PARALLEL_HOST=1`, worker count is `VICTORY_PARALLEL_HOST_WORKERS` if set,
else `min(available_parallelism, job_count)` (at least 1). When the flag is **off**, keep the
historical `SYNC_THREADS = 6` path unchanged (grandfather; not a silent serialisation).

**Fallback:** one worker if `jobs.len() <= 1` or workers resolve to 1.

### B. Texture probe reads (distinct keys) — ship first

**Claim:** each `ProbeJob` reads its own staging range; samples are independent.

**Argument:** second pass already snapshots under TITLE and reads outside. Serial loop today;
under the flag, fan-out with the same worker helper; apply still under TITLE with
`ProbeJob::current` rejection.

**Fallback:** serial loop when flag off or ≤1 job.

### C. Descriptor remirror classify (distinct heaps) — ship first (CPU), apply serial

**Claim:** given immutable copies of each heap's bound record span and stamp words, deciding
which indices need a mirror write does not require shared mutable host state.

**Argument:** third-pass quick path already separates "read + classify" from "mirror write".
A pure function over `(records, stamps, dirty-page oracle, pool/resource gens)` yields the
same changed-index set as a serial scan. Distinct heaps → disjoint spans → parallel classify.
**Apply** (quick mirror / general mirror / twin) stays under TITLE, in table order, so epoch
bumps and residency rules are unchanged.

**Fallback:** if any classify result says "needs exact path" (pending twin / non-quick kind that
may register resources), that table's apply runs the existing serial `remirror_tables` body;
do not force parallel apply.

**Not shipped in the first commits:** parallel Metal entry writes across heaps (still serial
apply). Offline model still counts heap-classify work as parallelisable wall time.

### D. Metal pass encoding — deferred

#461 measured encode+commit ~10 % of prep. Parallel encoders / `MTLParallelRenderCommandEncoder`
need residency and event ordering settled first. **Serial for a real reason:** queue commit
order and residency-set publish. Revisit after A–C cut `hold_submit`.

### E. Residency / submit — never parallelised here

Documented above; forcing them would regress third-pass dense ownership tests.

## Prototype shape

1. **Design** — this file.
2. **`parallel_host` module** — `enabled()`, `workers()`, scoped `map_collect` over indexed
   work (std threads only). Pure heap-classify + modelled frame wall-time tests.
3. **Wire** prepare + probe reads when the flag is on; remirror uses parallel classify of
   distinct heaps then serial apply when the flag is on and ≥2 heaps.
4. **Docs** — `VICTORY_PARALLEL_HOST` / `_WORKERS` in `docs/native-host.md`.

## Offline measurement (no game)

Modelled frame: N texture jobs + M heap classify jobs, CPU-bound checksum work proportional to
each job's size. Assert:

- serial result bytes/indices == parallel result for every worker count;
- wall time with 4 workers < wall time with 1 worker (release, `--ignored` print; unit test
  uses enough work to be stable on CI).

No game bytes; counts and timings only.

Measured on this tree (`cargo test -p victory-gpu --lib native::parallel_host::tests::parallel_host_offline_measurement -- --ignored --nocapture`):

| workers | wall | speedup vs 1 |
|---:|---:|---:|
| 1 | 8.05 ms | 1.00× |
| 2 | 4.20 ms | 1.91× |
| 4 | 1.99 ms | 4.05× |
| 8 | 1.26 ms | 6.41× |

## Switches

| Switch | Default | Meaning |
|---|---|---|
| `VICTORY_PARALLEL_HOST` | off | Enable parallel probe reads, parallel remirror classify, and prepare worker sizing below |
| `VICTORY_PARALLEL_HOST_WORKERS=<n>` | `available_parallelism` when flag on | Cap worker threads (minimum 1) |

When the flag is off, prepare keeps `SYNC_THREADS = 6` as today.
