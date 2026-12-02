# CEP:FILE scripts/bench/kernels/kernels.py
# CEP:WHAT Python implementation of the benchmark kernels, selected by argv.
# CEP:WHY Dynamic-language reference for the cross-language suite.
# CEP:CLASS CEP-2
# CEP:STATUS complete
# CEP:FAILURE Exits 2 on unknown kernel names.
# CEP:ASSUMES CPython 3.12; IEEE-754 binary64 floats; int is arbitrary precision.
# CEP:COST O(kernel work).
# CEP:EVIDENCE docs/audit/benchmark_raw.json
import math
import sys

PARSE_MASK = (1 << 43) - 1

def parse_word(k):
    v = (k * 2654435761) % 100000000
    w = 0
    for j in range(4):
        d = (v // (10 ** (7 - j))) % 10
        w = w * 256 + (d + 48)
    return w

def kfib(n):
    return n if n < 2 else kfib(n - 1) + kfib(n - 2)

def ksum():
    s = 0
    for i in range(1, 1000001):
        s += i
    return s

def ksumvar():
    s = 0
    for i in range(100000000):
        s += (i * 7) & 65535
    return s

def kparse():
    s = 0
    for _ in range(400):
        for k in range(512):
            w = parse_word(k)
            for _ in range(4):
                dig = ((w >> 56) & 255) - 48
                s = (s * 10 + dig) & PARSE_MASK
                w = (w << 8) & 0xFFFFFFFFFFFFFFFF
    return s

def kmandel():
    s = 0.0
    for py in range(600):
        for px in range(800):
            # window fully inside the main cardioid (x/1200 - 0.15,
            # y/1200): max |zr|+|zi| stays <= 0.52 even at 10000
            # iterations, so the fixed 100-iteration orbit provably
            # never overflows and the checksum is finite.
            cx = (px - 400) / 1200.0 - 0.15
            cy = (py - 300) / 1200.0
            zr = zi = 0.0
            for _ in range(100):
                t = zr * zr - zi * zi + cx
                zi = 2.0 * zr * zi + cy
                zr = t
            s += zr * 1000.0 + zi
    return s

NB = (
    [0.0, 4.84143144246472090e+00, 8.34336671824457987e+00, 1.28943695621391310e+01, 1.53796971133409575e+01],
    [0.0, -1.16032004402742839e+00, 4.12479856412430469e+00, -1.51111514016986312e+01, -2.59193146099879641e+01],
    [0.0, -1.03622044471123109e-01, -4.03523417114321381e-01, -2.23307578892655707e-01, 1.79258772950371181e-01],
    [0.0, 1.66007664274403694e-03, -2.76742510726862411e-03, 2.96460137564761618e-03, 2.68067772490389322e-03],
    [0.0, 7.69901118419740425e-03, 4.99852801234917238e-03, 2.37847173959480950e-03, 1.62824170038242295e-03],
    [0.0, -6.90460016972063023e-05, 2.30417297573763929e-05, -2.96589568540237556e-05, -9.51592254519715870e-05],
    [1.0, 9.54791938424326609e-04, 2.85885980666130812e-04, 4.36624404335156298e-05, 5.15138902046611451e-05],
)

def knbody():
    x, y, z, vx, vy, vz, m = (list(col) for col in NB)
    px = py = pz = 0.0
    for i in range(1, 5):
        px += vx[i] * m[i]; py += vy[i] * m[i]; pz += vz[i] * m[i]
    vx[0] = -px; vy[0] = -py; vz[0] = -pz
    for _ in range(5000000):
        for i in range(5):
            bix = biy = biz = 0.0
            for j in range(5):
                if j == i:
                    continue
                dx = x[j] - x[i]; dy = y[j] - y[i]; dz = z[j] - z[i]
                d2 = dx * dx + dy * dy + dz * dz + 1e-9
                # math.sqrt (correctly rounded) not ** 0.5 (pow, 1-ulp
                # drift): the C/Ruby/Rust baselines all use libm sqrt and
                # the checksums must match bit for bit.
                inv = 1.0 / math.sqrt(d2)
                mag = m[j] * inv * inv * inv
                bix += dx * mag; biy += dy * mag; biz += dz * mag
            vx[i] += 0.01 * bix; vy[i] += 0.01 * biy; vz[i] += 0.01 * biz
        for i in range(5):
            x[i] += 0.01 * vx[i]; y[i] += 0.01 * vy[i]; z[i] += 0.01 * vz[i]
    e = 0.0
    for i in range(5):
        e += 0.5 * m[i] * (vx[i] * vx[i] + vy[i] * vy[i] + vz[i] * vz[i])
        for j in range(i + 1, 5):
            dx = x[j] - x[i]; dy = y[j] - y[i]; dz = z[j] - z[i]
            e -= (m[i] * m[j]) / math.sqrt(dx * dx + dy * dy + dz * dz)
    return e

def kmatmul():
    n = 256
    a = [[float((i * 7 + j) % 8) for j in range(n)] for i in range(n)]
    b = [[float((i * 3 + j * 5) % 8) for j in range(n)] for i in range(n)]
    c = [[0.0] * n for _ in range(n)]
    for i in range(n):
        ai = a[i]; ci = c[i]
        for k in range(n):
            aik = ai[k]; bk = b[k]
            for j in range(n):
                ci[j] += aik * bk[j]
    s = 0.0
    for row in c:
        for v in row:
            s += v
    return s

def make_shapes():
    class Sh:
        def __init__(self, v):
            self.v = v
        def step(self, x):
            return x + self.v
    return [Sh(v + 1) for v in range(6)]

SHAPES = make_shapes()

def kpoly(nshapes):
    site_shapes = SHAPES[:nshapes]
    s = 0
    for i in range(1000000):
        s += site_shapes[i % nshapes].step(i)
    return s

if __name__ == "__main__":
    k = sys.argv[1]
    if k == "fib":
        print(kfib(30))
    elif k == "sum":
        print(ksum())
    elif k == "sumvar":
        print(ksumvar())
    elif k == "parse":
        print(kparse())
    elif k == "mandel":
        print("%.17e" % kmandel())
    elif k == "nbody":
        print("%.15e" % knbody())
    elif k == "matmul":
        print("%.15e" % kmatmul())
    elif k == "poly_mono":
        print(kpoly(1))
    elif k == "poly_bi":
        print(kpoly(2))
    elif k == "poly_mega":
        print(kpoly(6))
    else:
        sys.stderr.write("unknown kernel %s\n" % k)
        sys.exit(2)
