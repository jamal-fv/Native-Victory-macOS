/* Offline litmus + microbench for the lift store hook (reports/arm-store-hook.md). */
#include "rt.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

enum { PAGE = 16384, DIRTY_CAP = 64 };

static u64 dirty_pages[DIRTY_CAP];
static unsigned dirty_n;
static unsigned dirty_overflow;

static void on_dirty(u64 page) {
  for (unsigned i = 0; i < dirty_n; i++) if (dirty_pages[i] == page) return;
  if (dirty_n >= DIRTY_CAP) { dirty_overflow++; return; }
  dirty_pages[dirty_n++] = page;
}

static void clear_dirty(void) { dirty_n = 0; dirty_overflow = 0; }

static int page_dirty(u64 page) {
  for (unsigned i = 0; i < dirty_n; i++) if (dirty_pages[i] == page) return 1;
  return 0;
}

static double ns_now(void) {
  struct timespec ts;
  clock_gettime(CLOCK_MONOTONIC, &ts);
  return (double)ts.tv_sec * 1e9 + (double)ts.tv_nsec;
}

static int litmus(void) {
  u8 *mem = aligned_alloc(PAGE, 4 * PAGE);
  if (!mem) return 1;
  memset(mem, 0, 4 * PAGE);
  u64 starts[1] = { (u64)(uintptr_t)(mem + PAGE) };
  u64 ends[1] = { (u64)(uintptr_t)(mem + 2 * PAGE) };
  clear_dirty();
  rt_store_hook_install(on_dirty);
  if (!rt_store_hook_arm(starts, ends, 1, PAGE)) { free(mem); return 2; }

  /* Outside: must stay clean. */
  sst64(mem + 8, 1);
  if (dirty_n != 0) { fprintf(stderr, "outside dirtied\n"); free(mem); return 3; }

  /* Scalar shared stores. */
  sst8(mem + PAGE + 1, 0x11);
  sst16(mem + PAGE + 2, 0x2222);
  sst32(mem + PAGE + 4, 0x33333333);
  sst64(mem + PAGE + 8, 0x4444444444444444ull);
  if (!page_dirty((u64)(uintptr_t)(mem + PAGE) & ~(u64)(PAGE - 1))) {
    fprintf(stderr, "scalar miss\n"); free(mem); return 4;
  }
  unsigned after_scalar = dirty_n;

  /* SIMD 16-byte (aligned). */
  X128 v; memset(&v, 0x55, sizeof v);
  sst128(mem + PAGE + 64, v);
  if (dirty_n != after_scalar) { fprintf(stderr, "aligned simd re-dirtied\n"); free(mem); return 5; }

  /* Unaligned 16-byte straddling two watched pages. */
  clear_dirty();
  u64 starts2[1] = { (u64)(uintptr_t)(mem + PAGE) };
  u64 ends2[1] = { (u64)(uintptr_t)(mem + 3 * PAGE) };
  rt_store_hook_arm(starts2, ends2, 1, PAGE);
  u8 *straddle = mem + 2 * PAGE - 8;
  sst128(straddle, v);
  u64 p0 = ((u64)(uintptr_t)straddle) & ~(u64)(PAGE - 1);
  u64 p1 = p0 + PAGE;
  if (!page_dirty(p0) || !page_dirty(p1)) {
    fprintf(stderr, "straddle miss dirty=%u\n", dirty_n); free(mem); return 6;
  }

  /* Masked store lane into the watched range. */
  clear_dirty();
  rt_store_hook_arm(starts, ends, 1, PAGE);
  X128 m, mv;
  memset(&m, 0, sizeof m); m.d[1] = 0x80000000u;
  memset(&mv, 0x66, sizeof mv);
  h_maskst_d(mem + PAGE + 128, m, mv);
  if (!page_dirty((u64)(uintptr_t)(mem + PAGE) & ~(u64)(PAGE - 1))) {
    fprintf(stderr, "maskst miss\n"); free(mem); return 7;
  }

  /* Disarmed: no dirty. */
  rt_store_hook_clear();
  clear_dirty();
  sst64(mem + PAGE + 16, 9);
  if (dirty_n != 0 || rt_store_hook_armed()) {
    fprintf(stderr, "disarmed still notes\n"); free(mem); return 8;
  }

  /* Plain st* (stack-like) must not note even when armed — simulate by calling st64 while armed. */
  starts[0] = (u64)(uintptr_t)(mem + PAGE);
  ends[0] = (u64)(uintptr_t)(mem + 2 * PAGE);
  rt_store_hook_arm(starts, ends, 1, PAGE);
  clear_dirty();
  st64(mem + PAGE + 24, 7);
  if (dirty_n != 0) { fprintf(stderr, "plain st64 noted\n"); free(mem); return 9; }

  /* Repeat hit on the same page: dirty once; open-table must not re-fire (TLS added-page cache). */
  clear_dirty();
  rt_store_hook_arm(starts, ends, 1, PAGE);
  sst64(mem + PAGE + 32, 1);
  sst64(mem + PAGE + 40, 2);
  sst64(mem + PAGE + 48, 3);
  if (dirty_n != 1) {
    fprintf(stderr, "repeat hit dirty_n=%u (want 1)\n", dirty_n);
    free(mem);
    return 10;
  }

  printf("litmus ok\n");
  free(mem);
  return 0;
}

static int bench(void) {
  enum { N = 2000000 };
  u8 *mem = aligned_alloc(PAGE, 4 * PAGE);
  if (!mem) return 1;
  memset(mem, 0, 4 * PAGE);
  u64 starts[1] = { (u64)(uintptr_t)(mem + PAGE) };
  u64 ends[1] = { (u64)(uintptr_t)(mem + 2 * PAGE) };
  rt_store_hook_install(on_dirty);

  /* Flag-off / disarmed. */
  rt_store_hook_clear();
  double t0 = ns_now();
  for (int i = 0; i < N; i++) sst64(mem + (i & 7) * 8, (u64)i);
  double off = (ns_now() - t0) / N;

  /* Armed, miss (stores outside watched range). */
  clear_dirty();
  rt_store_hook_arm(starts, ends, 1, PAGE);
  t0 = ns_now();
  for (int i = 0; i < N; i++) sst64(mem + (i & 7) * 8, (u64)i);
  double miss = (ns_now() - t0) / N;

  /* Armed, hit (same page streaming — TLS fast path after first). */
  clear_dirty();
  rt_store_hook_arm(starts, ends, 1, PAGE);
  t0 = ns_now();
  for (int i = 0; i < N; i++) sst64(mem + PAGE + (i & 15) * 8, (u64)i);
  double hit = (ns_now() - t0) / N;

  /* Baseline plain st64 (no note). */
  t0 = ns_now();
  for (int i = 0; i < N; i++) st64(mem + (i & 7) * 8, (u64)i);
  double plain = (ns_now() - t0) / N;

  printf("bench ns/store plain=%.3f disarmed=%.3f armed_miss=%.3f armed_hit=%.3f\n",
         plain, off, miss, hit);
  printf("prediction: 3e6 shared stores * armed_miss %.3f ns = %.1f ms frame upper bound\n",
         miss, 3e6 * miss / 1e6);
  free(mem);
  return 0;
}

int main(int argc, char **argv) {
  if (argc > 1 && !strcmp(argv[1], "bench")) return bench();
  return litmus();
}
