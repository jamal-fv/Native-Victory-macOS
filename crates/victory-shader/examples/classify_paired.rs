//! `cargo run --release -p victory-shader --example classify_paired -- <corpus> <hashes.txt>`

use victory_shader::Container;
use victory_shader::emit::{Options, translate_with};

fn psv0_threads(dxil: &[u8]) -> Option<[u32; 3]> {
    let c = Container::parse(dxil).ok()?;
    let part = c.part(victory_shader::FourCC::PSV0)?;
    let d = part.data.get(40..52)?;
    let n = |k: usize| -> Option<u32> {
        Some(u32::from_le_bytes(d.get(k * 4..k * 4 + 4)?.try_into().ok()?))
    };
    Some([n(0)?, n(1)?, n(2)?])
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("corpus dir");
    let list = args.next().expect("hash list file");
    let on = Options {
        paired_waves: true,
        wave32_host: true,
        zero_copy_memory: true,
        ..Default::default()
    };
    let off = Options {
        paired_waves: false,
        ..on
    };
    println!("hash\tstatus\tconsole_tpg\thost_tpg\tpaired\tlane_ratio\tms");
    for line in std::fs::read_to_string(&list).expect("list").lines() {
        let h = line.trim();
        if h.is_empty() {
            continue;
        }
        let path = std::path::Path::new(&dir).join(format!("compute_{h}.bin"));
        let Ok(bytes) = std::fs::read(&path) else {
            println!("{h}\tmissing\t\t\t\t\t0");
            continue;
        };
        let t0 = std::time::Instant::now();
        let console = match translate_with(&bytes, off) {
            Ok(hs) => psv0_threads(&hs.dxil),
            Err(e) => {
                println!("{h}\trefused_off\t{}\t\t\t\t{}", e, t0.elapsed().as_millis());
                continue;
            }
        };
        let host = match translate_with(&bytes, on) {
            Ok(hs) => psv0_threads(&hs.dxil),
            Err(e) => {
                println!("{h}\trefused_on\t{:?}\t\t\t\t{}", console, e);
                continue;
            }
        };
        let (Some(c), Some(ht)) = (console, host) else {
            println!("{h}\tno_psv0\t{:?}\t{:?}\t\t\t{}", console, host, t0.elapsed().as_millis());
            continue;
        };
        let cl = c[0] as u64 * c[1] as u64 * c[2] as u64;
        let hl = ht[0] as u64 * ht[1] as u64 * ht[2] as u64;
        let paired = hl * 2 == cl && cl > 0;
        let ratio = if hl == 0 { 0.0 } else { cl as f64 / hl as f64 };
        println!(
            "{h}\tok\t{},{},{}\t{},{},{}\t{}\t{:.2}\t{}",
            c[0],
            c[1],
            c[2],
            ht[0],
            ht[1],
            ht[2],
            paired,
            ratio,
            t0.elapsed().as_millis()
        );
    }
}
