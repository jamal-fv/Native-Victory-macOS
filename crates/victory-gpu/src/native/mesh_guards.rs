//! Refuse-first policy for native Metal mesh (merge-all guards, adapted).
//! Off until `VICTORY_NATIVE_MESH=1`; known-bad shapes refused before mesh PSO create.

use std::collections::HashSet;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use victory_shader::emit::{METAL_MESH_OUTPUT_BYTES, mesh_outputs};
use victory_shader::FourCC;

/// Undrop native mesh draws. Off by default.
pub(crate) fn enabled() -> bool {
    crate::switch::on("VICTORY_NATIVE_MESH")
}

/// Refuse over-limit mesh outputs unless `VICTORY_MESH_OVER_LIMIT=1`.
pub(crate) fn refuse_over_limit() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !crate::switch::on("VICTORY_MESH_OVER_LIMIT"))
}

fn parse_skip_hashes(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|hash| !hash.is_empty())
        .filter_map(|hash| {
            if hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                Some(hash.to_ascii_lowercase())
            } else {
                tracing::warn!(hash, "VICTORY_SKIP_PIPELINES expects 16-digit shader hashes");
                None
            }
        })
        .collect()
}

fn skip_hashes() -> &'static HashSet<String> {
    static HASHES: OnceLock<HashSet<String>> = OnceLock::new();
    HASHES.get_or_init(|| {
        let mut set = HashSet::new();
        // Mesh hung cold (metal-crash-shaders.txt / merge-all).
        set.insert("29f7805ffefc2e63".into());
        for h in parse_skip_hashes(&std::env::var("VICTORY_SKIP_PIPELINES").unwrap_or_default()) {
            set.insert(h);
        }
        set
    })
}

/// Pre-create refuse for mesh(+optional pixel). Call before any MTL mesh PSO build.
pub(crate) fn refuse_pair(
    name: &str,
    mesh_hash: &str,
    pixel_hash: Option<&str>,
    mesh_dxil: &[u8],
    pixel_dxil: Option<&[u8]>,
) -> Option<&'static str> {
    let hashes = skip_hashes();
    if hashes.contains(mesh_hash) || pixel_hash.is_some_and(|h| hashes.contains(h)) {
        tracing::warn!(name, mesh_hash, ?pixel_hash, "native mesh refused: skip-hash list");
        return Some("in VICTORY_SKIP_PIPELINES / native mesh skip list");
    }
    if refuse_over_limit()
        && let Some(o) = mesh_outputs(mesh_dxil)
        && o.bytes() > METAL_MESH_OUTPUT_BYTES
    {
        tracing::warn!(
            name,
            bytes = o.bytes(),
            limit = METAL_MESH_OUTPUT_BYTES,
            "native mesh refused: outputs over Metal's 32 KiB"
        );
        return Some("the mesh shader's outputs take more than the host GPU allows");
    }
    if let Some(ps) = pixel_dxil {
        let mesh_out = super::state::texcoords(mesh_dxil, FourCC::OSG1);
        let ps_in = super::state::texcoords(ps, FourCC::ISG1);
        let live = mesh_out & ps_in;
        if live & (1 << 1 | 1 << 2) != 0 {
            tracing::warn!(
                name,
                mesh_out,
                ps_in,
                live,
                "native mesh refused: pixel keeps mesh texcoord1/2 live"
            );
            return Some("mesh+pixel keeps texcoord1/2 live (known MTLCompiler hang)");
        }
    }
    None
}

/// Serialise mesh PSO creates (Apple's compiler crashes on parallel mesh builds).
pub(crate) fn one_mesh<T>(build: impl FnOnce() -> T) -> T {
    static TURN: (Mutex<(u64, Option<Instant>)>, Condvar) = (Mutex::new((0, None)), Condvar::new());
    let (lock, freed) = &TURN;
    let mut turn = lock.lock().unwrap_or_else(|e| e.into_inner());
    let steal = Duration::from_secs(120);
    while turn.1.is_some_and(|since| since.elapsed() < steal) {
        turn = freed
            .wait_timeout(turn, Duration::from_secs(1))
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
    if turn.1.is_some() {
        tracing::warn!(after = ?steal, "native mesh build held its turn too long; next starts beside it");
    }
    turn.0 += 1;
    let ticket = turn.0;
    turn.1 = Some(Instant::now());
    drop(turn);
    let made = build();
    let mut turn = lock.lock().unwrap_or_else(|e| e.into_inner());
    if turn.0 == ticket {
        turn.1 = None;
        freed.notify_all();
    }
    made
}

pub(crate) fn xpc_failures(text: &str) -> usize {
    text.lines()
        .filter(|l| l.contains("Compiler failed with XPC_ERROR"))
        .count()
}

pub(crate) fn failures_file_len() -> Option<u64> {
    let path = std::env::var_os("VICTORY_METAL_FAILURES").map(std::path::PathBuf::from)?;
    std::fs::metadata(path).ok().map(|m| m.len())
}

pub(crate) fn refuse_after_xpc(name: &str, before_len: Option<u64>) -> Option<&'static str> {
    let path = std::env::var_os("VICTORY_METAL_FAILURES").map(std::path::PathBuf::from)?;
    let before = before_len?;
    std::thread::sleep(Duration::from_millis(20));
    let Ok(meta) = std::fs::metadata(&path) else {
        return Some("cannot read VICTORY_METAL_FAILURES");
    };
    if meta.len() <= before {
        return None;
    }
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(&path).ok()?;
    file.seek(SeekFrom::Start(before)).ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    let n = xpc_failures(&text);
    if n > 0 {
        tracing::warn!(name, n, "native mesh refused: XPC compiler failures during build");
        Some("Apple's compiler failed while building it")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts_xpc_failures() {
        assert_eq!(super::xpc_failures(""), 0);
        assert_eq!(
            super::xpc_failures(
                "Compiler failed with XPC_ERROR_CONNECTION_INTERRUPTED\n\
                 Compiler failed with XPC_ERROR_CONNECTION_INVALID\n"
            ),
            2
        );
    }
}
