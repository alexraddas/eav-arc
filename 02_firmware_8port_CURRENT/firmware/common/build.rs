//! Builds the resampler's coefficient table: 256 phases x 8 taps of a Kaiser-windowed sinc,
//! as Q30 integers, each phase summing to exactly 1.0.
use std::{env, fs, path::PathBuf};

const PHASES: usize = 256;
const TAPS: usize = 8;

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    while term > 1e-12 * sum {
        term *= (x / (2.0 * k)).powi(2);
        sum += term;
        k += 1.0;
    }
    sum
}

fn main() {
    let beta = 6.0;
    // Cut off a little below Nyquist so 20 kHz passes and images are kept down.
    let cutoff = 0.92;
    let mut out = String::from("pub const PHASES: usize = 256;\npub const TAPS: usize = 8;\n#[cfg_attr(target_os = \"none\", link_section = \".data.resample_table\")]\npub static COEFFS: [[i32; TAPS]; PHASES] = [\n");
    for p in 0..PHASES {
        let frac = p as f64 / PHASES as f64;
        let mut c = [0f64; TAPS];
        for k in 0..TAPS {
            // Output point sits between taps 3 and 4, at 3 + frac.
            let t = k as f64 - 3.0 - frac;
            let sinc = if t.abs() < 1e-12 { 1.0 } else { (std::f64::consts::PI * cutoff * t).sin() / (std::f64::consts::PI * t) };
            let w = t / 4.0;
            let win = if w.abs() >= 1.0 { 0.0 } else { bessel_i0(beta * (1.0 - w * w).sqrt()) / bessel_i0(beta) };
            c[k] = sinc * win;
        }
        let s: f64 = c.iter().sum();
        let mut q: Vec<i64> = c.iter().map(|v| (v / s * (1u64 << 30) as f64).round() as i64).collect();
        let err = (1i64 << 30) - q.iter().sum::<i64>();
        q[3 + (frac >= 0.5) as usize] += err;
        out += &format!("    {:?},\n", q);
    }
    out += "];\n";
    let path = PathBuf::from(env::var("OUT_DIR").unwrap()).join("resample_table.rs");
    fs::write(path, out).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
}
