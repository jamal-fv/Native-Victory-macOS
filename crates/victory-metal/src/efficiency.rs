//! Clocks (burst vs continuous) and occupancy for `victory-metal --efficiency`.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::{NSString, NSURL};
use objc2_metal::*;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

type Dev = Retained<ProtocolObject<dyn MTLDevice>>;
type Buf = Retained<ProtocolObject<dyn MTLBuffer>>;
type Pso = Retained<ProtocolObject<dyn MTLComputePipelineState>>;
type Queue = Retained<ProtocolObject<dyn MTLCommandQueue>>;

const MSL: &str = r#"
#include <metal_stdlib>
using namespace metal;
// Light: high occupancy reference.
kernel void light(device float* o [[buffer(0)]], uint i [[thread_position_in_grid]]) {
    o[i] = o[i] * 1.0001f + 0.001f;
}
// Heavy ALU: long enough that DVFS / occupancy show in GPU timestamps.
kernel void heavy(device float* o [[buffer(0)]], uint i [[thread_position_in_grid]]) {
    float4 a = float4(o[i]);
    for (uint k = 0; k < 128u; k++) {
        a = a * a + float4(0.11f, 0.22f, 0.33f, 0.44f);
        a = rsqrt(a + 1.0f);
    }
    o[i] = a.x + a.y + a.z + a.w;
}
"#;

fn pso(dev: &Dev, lib: &Retained<ProtocolObject<dyn MTLLibrary>>, name: &str) -> Pso {
    let f = lib
        .newFunctionWithName(&NSString::from_str(name))
        .expect("function");
    dev.newComputePipelineStateWithFunction_error(&f)
        .expect("pso")
}

fn gpu_ms(cb: &ProtocolObject<dyn MTLCommandBuffer>) -> f64 {
    (cb.GPUEndTime() - cb.GPUStartTime()) * 1e3
}

/// One dispatch of `threads` with `tpg` threads/group into `buf`.
fn encode_one(
    cb: &ProtocolObject<dyn MTLCommandBuffer>,
    p: &Pso,
    buf: &Buf,
    threads: usize,
    tpg: usize,
) {
    let e = cb.computeCommandEncoder().expect("enc");
    e.setComputePipelineState(p);
    // SAFETY: offset 0 is inside `buf`.
    unsafe { e.setBuffer_offset_atIndex(Some(buf), 0, 0) };
    let tpg = tpg.max(1).min(threads.max(1));
    let groups = threads.div_ceil(tpg);
    e.dispatchThreadgroups_threadsPerThreadgroup(
        MTLSize {
            width: groups,
            height: 1,
            depth: 1,
        },
        MTLSize {
            width: tpg,
            height: 1,
            depth: 1,
        },
    );
    e.endEncoding();
}

fn run_cb(q: &Queue, build: impl FnOnce(&ProtocolObject<dyn MTLCommandBuffer>)) -> f64 {
    let cb = q.commandBuffer().expect("cb");
    build(&cb);
    cb.commit();
    cb.waitUntilCompleted();
    assert!(cb.error().is_none(), "{:?}", cb.error());
    gpu_ms(&cb)
}

fn median(xs: &mut [f64]) -> f64 {
    xs.sort_by(|a, b| a.total_cmp(b));
    xs[xs.len() / 2]
}

fn print_pso(label: &str, p: &Pso) {
    let max_t = p.maxTotalThreadsPerThreadgroup();
    let width = p.threadExecutionWidth();
    let tg = p.staticThreadgroupMemoryLength();
    println!(
        "  {label}: maxTotalThreadsPerThreadgroup={max_t} threadExecutionWidth={width} staticTG={tg}"
    );
}

/// Title-like burst: many short CBs with a host gap between them (feed starvation).
fn burst_with_gap(
    q: &Queue,
    p: &Pso,
    buf: &Buf,
    cbs: usize,
    threads_per_cb: usize,
    tpg: usize,
    gap_us: u64,
) -> (f64, f64) {
    let mut gpu = 0.0;
    let wall = Instant::now();
    for i in 0..cbs {
        gpu += run_cb(q, |cb| encode_one(cb, p, buf, threads_per_cb, tpg));
        if gap_us > 0 && i + 1 < cbs {
            thread::sleep(Duration::from_micros(gap_us));
        }
    }
    (gpu, wall.elapsed().as_secs_f64() * 1e3)
}

/// Queue depth: commit all CBs then wait (GPU should stay busy if feed is dense).
fn burst_queued(
    q: &Queue,
    p: &Pso,
    buf: &Buf,
    cbs: usize,
    threads_per_cb: usize,
    tpg: usize,
) -> (f64, f64) {
    let wall = Instant::now();
    let mut handles = Vec::with_capacity(cbs);
    for _ in 0..cbs {
        let cb = q.commandBuffer().expect("cb");
        encode_one(&cb, p, buf, threads_per_cb, tpg);
        cb.commit();
        handles.push(cb);
    }
    let mut gpu = 0.0;
    for cb in &handles {
        cb.waitUntilCompleted();
        assert!(cb.error().is_none(), "{:?}", cb.error());
        gpu += gpu_ms(cb);
    }
    (gpu, wall.elapsed().as_secs_f64() * 1e3)
}

/// One CB with `cbs` identical dispatches (continuous encode).
fn continuous(
    q: &Queue,
    p: &Pso,
    buf: &Buf,
    dispatches: usize,
    threads_per: usize,
    tpg: usize,
) -> (f64, f64) {
    let wall = Instant::now();
    let gpu = run_cb(q, |cb| {
        for _ in 0..dispatches {
            encode_one(cb, p, buf, threads_per, tpg);
        }
    });
    (gpu, wall.elapsed().as_secs_f64() * 1e3)
}

fn clock_probe(dev: &Dev, q: &Queue) {
    let lib = dev
        .newLibraryWithSource_options_error(&NSString::from_str(MSL), None)
        .expect("msl");
    let (light, heavy) = (pso(dev, &lib, "light"), pso(dev, &lib, "heavy"));
    println!("\n[occupancy reference — native MSL]");
    print_pso("light", &light);
    print_pso("heavy", &heavy);

    // ~0.5 ms of heavy work per CB matches run-994 gpu/cbs_done; gap ~1.8 ms matches idle/gap.
    let threads = 256 * 1024usize;
    let tpg = 256usize;
    let n = 48usize;
    let buf_len = threads * 4;
    let buf = dev
        .newBufferWithLength_options(buf_len, MTLResourceOptions::StorageModeShared)
        .expect("buf");

    println!("\n[clocks] heavy ALU, threads/cb={threads} tpg={tpg} n={n}");
    println!("  warmup continuous…");
    for _ in 0..3 {
        let _ = continuous(q, &heavy, &buf, n, threads, tpg);
    }

    let mut cont_gpu = Vec::new();
    let mut cont_wall = Vec::new();
    for _ in 0..7 {
        let (g, w) = continuous(q, &heavy, &buf, n, threads, tpg);
        cont_gpu.push(g);
        cont_wall.push(w);
    }
    // Cool down so the next burst starts from a low clock.
    thread::sleep(Duration::from_millis(250));

    let mut gap_gpu = Vec::new();
    let mut gap_wall = Vec::new();
    for _ in 0..5 {
        let (g, w) = burst_with_gap(q, &heavy, &buf, n, threads, tpg, 1800);
        gap_gpu.push(g);
        gap_wall.push(w);
        thread::sleep(Duration::from_millis(100));
    }

    let mut q_gpu = Vec::new();
    let mut q_wall = Vec::new();
    for _ in 0..7 {
        let (g, w) = burst_queued(q, &heavy, &buf, n, threads, tpg);
        q_gpu.push(g);
        q_wall.push(w);
    }

    let c = median(&mut cont_gpu);
    let g = median(&mut gap_gpu);
    let qq = median(&mut q_gpu);
    let cw = median(&mut cont_wall);
    let gw = median(&mut gap_wall);
    let qw = median(&mut q_wall);
    println!(
        "  continuous:     gpu_ms med={c:.3}  wall_ms med={cw:.1}  (1 CB, {n} dispatches)"
    );
    println!(
        "  burst+1.8ms gap: gpu_ms med={g:.3}  wall_ms med={gw:.1}  ({n} CBs, host sleep between)"
    );
    println!(
        "  burst queued:   gpu_ms med={qq:.3}  wall_ms med={qw:.1}  ({n} CBs, commit then wait)"
    );
    println!(
        "  clock tax (gap/continuous gpu): {:.3}×",
        g / c.max(1e-9)
    );
    println!(
        "  queue tax (queued/continuous gpu): {:.3}×",
        qq / c.max(1e-9)
    );

    // Short-CB regime closer to title (~0.5 ms): fewer threads per CB.
    let short_threads = 32 * 1024usize;
    println!("\n[clocks short-CB] threads/cb={short_threads} n={n} (title-like ~sub-ms)");
    for _ in 0..2 {
        let _ = continuous(q, &heavy, &buf, n, short_threads, tpg);
    }
    let mut sc = Vec::new();
    let mut sg = Vec::new();
    let mut sq = Vec::new();
    for _ in 0..5 {
        sc.push(continuous(q, &heavy, &buf, n, short_threads, tpg).0);
    }
    thread::sleep(Duration::from_millis(250));
    for _ in 0..5 {
        sg.push(burst_with_gap(q, &heavy, &buf, n, short_threads, tpg, 1800).0);
        thread::sleep(Duration::from_millis(50));
    }
    for _ in 0..5 {
        sq.push(burst_queued(q, &heavy, &buf, n, short_threads, tpg).0);
    }
    let sc = median(&mut sc);
    let sg = median(&mut sg);
    let sq = median(&mut sq);
    println!("  continuous gpu_ms med={sc:.3}");
    println!("  burst+gap gpu_ms med={sg:.3}  tax={:.3}×", sg / sc.max(1e-9));
    println!("  queued gpu_ms med={sq:.3}  tax={:.3}×", sq / sc.max(1e-9));
}

fn occupancy_dxil(dev: &Dev, path: &Path) {
    let dxil = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            println!("{}: read FAILED: {e}", path.display());
            return;
        }
    };
    let c = match victory_shader::Container::parse(&dxil) {
        Ok(c) => c,
        Err(e) => {
            println!("{}: DXBC parse FAILED: {e}", path.display());
            return;
        }
    };
    let native_blob = c
        .part(victory_shader::FourCC::ACCC)
        .or_else(|| c.part(victory_shader::FourCC::DXIL))
        .map(|p| p.data);
    let Some(native_blob) = native_blob else {
        println!("{}: no ACCC/DXIL part", path.display());
        return;
    };
    let native = match victory_shader::native_programs(native_blob) {
        Ok(n) => n,
        Err(e) => {
            println!("{}: native parse FAILED: {e}", path.display());
            return;
        }
    };
    let prog = native
        .iter()
        .find(|p| matches!(p.stage, victory_shader::HwStage::Cs));
    let Some(prog) = prog else {
        println!("{}: no compute stage (n={})", path.display(), native.len());
        return;
    };
    let victory_shader::native::StageIo::Cs(cs) = &prog.io else {
        println!("{}: no compute io", path.display());
        return;
    };
    let tpg = cs.threads;
    let tpg_n = tpg[0] as usize * tpg[1] as usize * tpg[2] as usize;
    let (host_sg, console_w) = crate::wave_gap::wave_counts(tpg_n.max(1), 1, prog.wave64);
    println!(
        "\n{}: wave64={} vgpr={} tpg={}x{}x{} ({} threads) host_sg/group={} console_waves/group={}",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("?"),
        prog.wave64,
        prog.vgprs,
        tpg[0],
        tpg[1],
        tpg[2],
        tpg_n,
        host_sg,
        console_w
    );

    let translated = match victory_shader::emit::translate_with(
        &dxil,
        victory_shader::emit::Options {
            wave32_host: true,
            paired_waves: true,
            zero_copy_memory: true,
            ..Default::default()
        },
    ) {
        Ok(t) => t,
        Err(e) => {
            println!("  translate FAILED: {e}");
            return;
        }
    };
    // Host PSV0 threads (paired halves console 64 → 32); console tpg under-counts slots.
    let host_tpg = psv0_threads(&translated.dxil).unwrap_or(tpg);
    let host_n = host_tpg[0] as usize * host_tpg[1] as usize * host_tpg[2] as usize;
    let paired = host_n * 2 == tpg_n && tpg_n >= 64;
    println!(
        "  host_tpg={}x{}x{} ({} threads) paired={}",
        host_tpg[0], host_tpg[1], host_tpg[2], host_n, paired
    );
    let msc = crate::msc::Msc::open_default();
    let (_, lib) = match msc.convert(&translated.dxil, None) {
        Ok(r) => r,
        Err(e) => {
            println!("  MSC convert FAILED: {e}");
            return;
        }
    };
    let out = std::env::temp_dir().join("victory-eff.metallib");
    if let Err(e) = std::fs::write(&out, &lib) {
        println!("  write metallib FAILED: {e}");
        return;
    }
    let url = NSURL::fileURLWithPath(&NSString::from_str(out.to_str().unwrap()));
    let l = match dev.newLibraryWithURL_error(&url) {
        Ok(l) => l,
        Err(e) => {
            println!("  Metal load FAILED: {e}");
            return;
        }
    };
    let name = match l.functionNames().iter().next() {
        Some(n) => n,
        None => {
            println!("  empty metallib");
            return;
        }
    };
    let f = match l.newFunctionWithName(&name) {
        Some(f) => f,
        None => {
            println!("  no function");
            return;
        }
    };
    match dev.newComputePipelineStateWithFunction_error(&f) {
        Ok(p) => {
            let max_t = p.maxTotalThreadsPerThreadgroup();
            let width = p.threadExecutionWidth();
            let tg = p.staticThreadgroupMemoryLength();
            let denom = host_n.max(1);
            let slots = max_t / denom;
            println!(
                "  Metal PSO: maxTotalThreads={max_t} threadExecutionWidth={width} staticTG={tg} occupancy_slots≈{slots} (maxTotal/host_tpg)"
            );
            if max_t < host_n {
                println!("  WARN: maxTotal < host_tpg — dispatch would be illegal / clamped");
            }
        }
        Err(e) => println!("  PSO FAILED: {e}"),
    }
}

fn psv0_threads(dxil: &[u8]) -> Option<[u32; 3]> {
    let c = victory_shader::Container::parse(dxil).ok()?;
    let part = c.part(victory_shader::FourCC::PSV0)?;
    let d = part.data.get(40..52)?;
    let n = |k: usize| -> Option<u32> {
        Some(u32::from_le_bytes(d.get(k * 4..(k * 4 + 4))?.try_into().ok()?))
    };
    Some([n(0)?, n(1)?, n(2)?])
}

/// `victory-metal --efficiency [dxil...]`
pub fn run(files: &[String]) {
    let dev = MTLCreateSystemDefaultDevice().expect("no Metal device");
    let q = dev.newCommandQueue().expect("queue");
    println!("device: {}", dev.name());
    println!(
        "gpu-core-count (config): see ioreg; recommendedMaxWorkingSet={} MiB",
        dev.recommendedMaxWorkingSetSize() / (1 << 20)
    );

    let clocks = std::env::var_os("VICTORY_EFFICIENCY_CLOCKS")
        .map(|v| v != "0")
        .unwrap_or(true);
    if clocks {
        clock_probe(&dev, &q);
    } else {
        println!("\n[clocks] skipped (VICTORY_EFFICIENCY_CLOCKS=0)");
    }

    if files.is_empty() {
        println!(
            "\n[occupancy] pass DXIL / first-binds .bin paths to profile title shaders"
        );
        return;
    }
    println!("\n[occupancy] title DXIL / containers");
    for f in files {
        occupancy_dxil(&dev, Path::new(f));
    }
}
