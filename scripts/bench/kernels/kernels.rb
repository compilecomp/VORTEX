# CEP:FILE scripts/bench/kernels/kernels.rb
# CEP:WHAT Ruby implementation of the benchmark kernels, selected by ARGV.
# CEP:WHY Dynamic-language reference for the cross-language suite.
# CEP:CLASS CEP-2
# CEP:STATUS complete
# CEP:FAILURE Exits 2 on unknown kernel names.
# CEP:ASSUMES Ruby 3.3; Integer is arbitrary precision; Float is binary64.
# CEP:COST O(kernel work).
# CEP:EVIDENCE docs/audit/benchmark_raw.json
PARSE_MASK = (1 << 43) - 1

def parse_word(k)
  v = (k * 2654435761) % 100000000
  w = 0
  4.times do |j|
    d = (v / (10**(7 - j))) % 10
    w = w * 256 + (d + 48)
  end
  w
end

def kfib(n)
  n < 2 ? n : kfib(n - 1) + kfib(n - 2)
end

def ksum
  s = 0
  i = 1
  while i <= 1000000
    s += i
    i += 1
  end
  s
end

def ksumvar
  s = 0
  i = 0
  while i < 100000000
    s += (i * 7) & 65535
    i += 1
  end
  s
end

def kparse
  s = 0
  400.times do
    512.times do |k|
      w = parse_word(k)
      4.times do
        dig = ((w >> 56) & 255) - 48
        s = (s * 10 + dig) & PARSE_MASK
        w = (w << 8) & 0xFFFFFFFFFFFFFFFF
      end
    end
  end
  s
end

def kmandel
  s = 0.0
  600.times do |py|
    800.times do |px|
      # window fully inside the main cardioid (x/1200 - 0.15, y/1200):
      # max |zr|+|zi| stays <= 0.52 even at 10000 iterations, so the
      # fixed 100-iteration orbit provably never overflows and the
      # checksum is finite.
      cx = (px - 400) / 1200.0 - 0.15
      cy = (py - 300) / 1200.0
      zr = 0.0
      zi = 0.0
      100.times do
        t = zr * zr - zi * zi + cx
        zi = 2.0 * zr * zi + cy
        zr = t
      end
      s += zr * 1000.0 + zi
    end
  end
  s
end

NB_X = [0.0, 4.84143144246472090e+00, 8.34336671824457987e+00, 1.28943695621391310e+01, 1.53796971133409575e+01].freeze
NB_Y = [0.0, -1.16032004402742839e+00, 4.12479856412430469e+00, -1.51111514016986312e+01, -2.59193146099879641e+01].freeze
NB_Z = [0.0, -1.03622044471123109e-01, -4.03523417114321381e-01, -2.23307578892655707e-01, 1.79258772950371181e-01].freeze
NB_VX = [0.0, 1.66007664274403694e-03, -2.76742510726862411e-03, 2.96460137564761618e-03, 2.68067772490389322e-03].freeze
NB_VY = [0.0, 7.69901118419740425e-03, 4.99852801234917238e-03, 2.37847173959480950e-03, 1.62824170038242295e-03].freeze
NB_VZ = [0.0, -6.90460016972063023e-05, 2.30417297573763929e-05, -2.96589568540237556e-05, -9.51592254519715870e-05].freeze
NB_M = [1.0, 9.54791938424326609e-04, 2.85885980666130812e-04, 4.36624404335156298e-05, 5.15138902046611451e-05].freeze

def knbody
  x = NB_X.dup; y = NB_Y.dup; z = NB_Z.dup
  vx = NB_VX.dup; vy = NB_VY.dup; vz = NB_VZ.dup; m = NB_M.dup
  px = py = pz = 0.0
  (1..4).each do |i|
    px += vx[i] * m[i]; py += vy[i] * m[i]; pz += vz[i] * m[i]
  end
  vx[0] = -px; vy[0] = -py; vz[0] = -pz
  5000000.times do
    (0..4).each do |i|
      bix = biy = biz = 0.0
      (0..4).each do |j|
        next if j == i
        dx = x[j] - x[i]; dy = y[j] - y[i]; dz = z[j] - z[i]
        d2 = dx * dx + dy * dy + dz * dz + 1e-9
        inv = 1.0 / Math.sqrt(d2)
        mag = m[j] * inv * inv * inv
        bix += dx * mag; biy += dy * mag; biz += dz * mag
      end
      vx[i] += 0.01 * bix; vy[i] += 0.01 * biy; vz[i] += 0.01 * biz
    end
    (0..4).each do |i|
      x[i] += 0.01 * vx[i]; y[i] += 0.01 * vy[i]; z[i] += 0.01 * vz[i]
    end
  end
  e = 0.0
  (0..4).each do |i|
    e += 0.5 * m[i] * (vx[i] * vx[i] + vy[i] * vy[i] + vz[i] * vz[i])
    ((i + 1)..4).each do |j|
      dx = x[j] - x[i]; dy = y[j] - y[i]; dz = z[j] - z[i]
      e -= (m[i] * m[j]) / Math.sqrt(dx * dx + dy * dy + dz * dz)
    end
  end
  e
end

def kmatmul
  n = 256
  a = Array.new(n) { |i| Array.new(n) { |j| ((i * 7 + j) % 8).to_f } }
  b = Array.new(n) { |i| Array.new(n) { |j| ((i * 3 + j * 5) % 8).to_f } }
  c = Array.new(n) { Array.new(n, 0.0) }
  n.times do |i|
    ai = a[i]; ci = c[i]
    n.times do |k|
      aik = ai[k]; bk = b[k]
      n.times do |j|
        ci[j] += aik * bk[j]
      end
    end
  end
  s = 0.0
  c.each { |row| row.each { |v| s += v } }
  s
end

class PolyShape
  def initialize(v)
    @v = v
  end
  def step(x)
    x + @v
  end
end

SHAPES = (1..6).map { |v| PolyShape.new(v) }.freeze

def kpoly(nshapes)
  site = SHAPES.take(nshapes)
  s = 0
  1000000.times do |i|
    s += site[i % nshapes].step(i)
  end
  s
end

k = ARGV[0]
case k
when "fib" then puts kfib(30)
when "sum" then puts ksum
when "sumvar" then puts ksumvar
when "parse" then puts kparse
when "mandel" then puts format("%.17e", kmandel)
when "nbody" then puts format("%.15e", knbody)
when "matmul" then puts format("%.15e", kmatmul)
when "poly_mono" then puts kpoly(1)
when "poly_bi" then puts kpoly(2)
when "poly_mega" then puts kpoly(6)
else
  warn "unknown kernel #{k}"
  exit 2
end
