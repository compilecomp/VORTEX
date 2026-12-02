// CEP:FILE scripts/bench/kernels/kernels.rs
// CEP:WHAT Rust implementation of the benchmark kernels, selected by argv.
// CEP:WHY Compiled safe-language reference for the cross-language suite.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Exits 2 on unknown kernel names.
// CEP:ASSUMES rustc -O; i64 wrapping is not relied on (values stay in range);
//        binary64 IEEE-754 arithmetic.
// CEP:COST O(kernel work).
// CEP:EVIDENCE docs/audit/benchmark_raw.json
use std::process::exit;

const PARSE_MASK: u64 = (1u64 << 43) - 1;

fn parse_word(k: usize) -> u64 {
    let v = ((k as u64).wrapping_mul(2_654_435_761)) % 100_000_000;
    let mut w = 0u64;
    for j in 0..4 {
        let d = (v / 10u64.pow(7 - j as u32)) % 10;
        w = w * 256 + (d + 48);
    }
    w
}

fn kfib(n: i64) -> i64 {
    if n < 2 {
        n
    } else {
        kfib(n - 1) + kfib(n - 2)
    }
}

fn ksum() -> i64 {
    let mut s = 0i64;
    for i in 1..=1_000_000i64 {
        s += i;
    }
    s
}

fn ksumvar() -> i64 {
    let mut s = 0i64;
    for i in 0..100_000_000i64 {
        s += (i * 7) & 65_535;
    }
    s
}

fn kparse() -> u64 {
    let mut s = 0u64;
    for _ in 0..400 {
        for k in 0..512usize {
            let mut w = parse_word(k);
            for _ in 0..4 {
                let dig = ((w >> 56) & 255) - 48;
                s = (s.wrapping_mul(10).wrapping_add(dig)) & PARSE_MASK;
                w <<= 8;
            }
        }
    }
    s
}

fn kmandel() -> f64 {
    let mut s = 0.0f64;
    for py in 0..600 {
        for px in 0..800 {
            // window fully inside the main cardioid (x/1200 - 0.15,
            // y/1200): max |zr|+|zi| stays <= 0.52 even at 10000
            // iterations, so the fixed 100-iteration orbit provably
            // never overflows and the checksum is finite.
            let cx = (px as f64 - 400.0) / 1200.0 - 0.15;
            let cy = (py as f64 - 300.0) / 1200.0;
            let mut zr = 0.0f64;
            let mut zi = 0.0f64;
            for _ in 0..100 {
                let t = zr * zr - zi * zi + cx;
                zi = 2.0 * zr * zi + cy;
                zr = t;
            }
            s += zr * 1000.0 + zi;
        }
    }
    s
}

const NB_X: [f64; 5] = [0.0, 4.84143144246472090e+00, 8.34336671824457987e+00, 1.28943695621391310e+01, 1.53796971133409575e+01];
const NB_Y: [f64; 5] = [0.0, -1.16032004402742839e+00, 4.12479856412430469e+00, -1.51111514016986312e+01, -2.59193146099879641e+01];
const NB_Z: [f64; 5] = [0.0, -1.03622044471123109e-01, -4.03523417114321381e-01, -2.23307578892655707e-01, 1.79258772950371181e-01];
const NB_VX: [f64; 5] = [0.0, 1.66007664274403694e-03, -2.76742510726862411e-03, 2.96460137564761618e-03, 2.68067772490389322e-03];
const NB_VY: [f64; 5] = [0.0, 7.69901118419740425e-03, 4.99852801234917238e-03, 2.37847173959480950e-03, 1.62824170038242295e-03];
const NB_VZ: [f64; 5] = [0.0, -6.90460016972063023e-05, 2.30417297573763929e-05, -2.96589568540237556e-05, -9.51592254519715870e-05];
const NB_M: [f64; 5] = [1.0, 9.54791938424326609e-04, 2.85885980666130812e-04, 4.36624404335156298e-05, 5.15138902046611451e-05];

fn knbody() -> f64 {
    let mut x = NB_X; let mut y = NB_Y; let mut z = NB_Z;
    let mut vx = NB_VX; let mut vy = NB_VY; let mut vz = NB_VZ; let m = NB_M;
    let (mut px, mut py, mut pz) = (0.0, 0.0, 0.0);
    for i in 1..5 {
        px += vx[i] * m[i]; py += vy[i] * m[i]; pz += vz[i] * m[i];
    }
    vx[0] = -px; vy[0] = -py; vz[0] = -pz;
    for _ in 0..5_000_000i64 {
        for i in 0..5 {
            let mut bix = 0.0; let mut biy = 0.0; let mut biz = 0.0;
            for j in 0..5 {
                if j == i { continue; }
                let dx = x[j] - x[i]; let dy = y[j] - y[i]; let dz = z[j] - z[i];
                let d2 = dx * dx + dy * dy + dz * dz + 1e-9;
                let inv = 1.0 / d2.sqrt();
                let mag = m[j] * inv * inv * inv;
                bix += dx * mag; biy += dy * mag; biz += dz * mag;
            }
            vx[i] += 0.01 * bix; vy[i] += 0.01 * biy; vz[i] += 0.01 * biz;
        }
        for i in 0..5 {
            x[i] += 0.01 * vx[i]; y[i] += 0.01 * vy[i]; z[i] += 0.01 * vz[i];
        }
    }
    let mut e = 0.0;
    for i in 0..5 {
        e += 0.5 * m[i] * (vx[i] * vx[i] + vy[i] * vy[i] + vz[i] * vz[i]);
        for j in (i + 1)..5 {
            let dx = x[j] - x[i]; let dy = y[j] - y[i]; let dz = z[j] - z[i];
            e -= (m[i] * m[j]) / (dx * dx + dy * dy + dz * dz).sqrt();
        }
    }
    e
}

fn kmatmul() -> f64 {
    let n = 256usize;
    let mut a = vec![0.0f64; n * n];
    let mut b = vec![0.0f64; n * n];
    let mut c = vec![0.0f64; n * n];
    for i in 0..n {
        for j in 0..n {
            a[i * n + j] = ((i * 7 + j) % 8) as f64;
            b[i * n + j] = ((i * 3 + j * 5) % 8) as f64;
        }
    }
    for i in 0..n {
        for k in 0..n {
            let aik = a[i * n + k];
            for j in 0..n {
                c[i * n + j] += aik * b[k * n + j];
            }
        }
    }
    c.iter().sum()
}

trait Shape {
    fn step(&self, x: i64) -> i64;
}

struct PolyShape(i64);
impl Shape for PolyShape {
    fn step(&self, x: i64) -> i64 {
        x + self.0
    }
}

fn kpoly(nshapes: usize) -> i64 {
    let site: Vec<Box<dyn Shape>> = (1..=nshapes).map(|v| Box::new(PolyShape(v as i64)) as Box<dyn Shape>).collect();
    let mut s = 0i64;
    for i in 0..1_000_000i64 {
        s += site[(i as usize) % nshapes].step(i);
    }
    s
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: kernels <name>");
        exit(2);
    }
    match args[1].as_str() {
        "fib" => println!("{}", kfib(30)),
        "sum" => println!("{}", ksum()),
        "sumvar" => println!("{}", ksumvar()),
        "parse" => println!("{}", kparse()),
        "mandel" => println!("{:.17e}", kmandel()),
        "nbody" => println!("{:.15e}", knbody()),
        "matmul" => println!("{:.15e}", kmatmul()),
        "poly_mono" => println!("{}", kpoly(1)),
        "poly_bi" => println!("{}", kpoly(2)),
        "poly_mega" => println!("{}", kpoly(6)),
        other => {
            eprintln!("unknown kernel {}", other);
            exit(2);
        }
    }
}
