-- CEP:FILE scripts/bench/kernels/kernels.lua
-- CEP:WHAT Lua implementation of the benchmark kernels, selected by arg.
-- CEP:WHY Dynamic-language reference for the cross-language suite.
-- CEP:CLASS CEP-2
-- CEP:STATUS complete
-- CEP:FAILURE Errors out on unknown kernel names.
-- CEP:ASSUMES Runs unchanged on Lua 5.4 and LuaJIT 2.1 (5.1 syntax: no
--   //, <<, >>, &, | operators). All integer arithmetic stays exact in
--   binary64: fib/sum/sumvar/poly accumulators and the parse state are
--   bounded below 2^53 (parse state below 2^43 by PARSE_MOD), and every
--   intermediate is an exact integer double. Integer kernels print via
--   string.format("%.0f") so both dialects emit the same checksum string
--   as the C unsigned long long prints.
-- CEP:COST O(kernel work).
-- CEP:EVIDENCE docs/audit/benchmark_raw.json
local PARSE_MOD = 2 ^ 43          -- 8796093022208.0; acc & ((1<<43)-1) == acc % 2^43
local WORD_TOP = 72057594037927936.0 -- 2^56; w >> 56 == floor(w / 2^56) for w < 2^56

local function parse_word(k)
   local v = (k * 2654435761) % 100000000
   local w = 0
   for j = 0, 3 do
      local d = math.floor(v / 10 ^ (7 - j)) % 10
      w = w * 256 + (d + 48)
   end
   return w
end

local function kfib(n)
   if n < 2 then return n end
   return kfib(n - 1) + kfib(n - 2)
end

local function ksum()
   local s = 0
   for i = 1, 1000000 do s = s + i end
   return s
end

local function ksumvar()
   local s = 0
   for i = 0, 99999999 do s = s + ((i * 7) % 65536) end
   return s
end

local function kparse()
   local s = 0
   for _ = 1, 400 do
      for k = 0, 511 do
         local w = parse_word(k)
         for _ = 1, 4 do
            -- (w >> 56) & 255, as pure arithmetic: packed word carries at
            -- most 4 ASCII bytes, so w < 2^54 and the shift extracts the
            -- top byte; dig is -48 whenever w < 2^56 (same as the
            -- unsigned shift in C/Rust/Python/Ruby, which also read 0).
            local dig = math.floor(w / WORD_TOP) % 256 - 48
            s = (s * 10 + dig) % PARSE_MOD
            -- w << 8: w <= 2^54 * 256 < 2^64, multiple of 256, exact in
            -- binary64, so the 2^64 mask in the other languages is a
            -- no-op here too and is dropped.
            w = w * 256
         end
      end
   end
   return s
end

local function kmandel()
   local s = 0.0
   for py = 0, 599 do
      for px = 0, 799 do
         -- window fully inside the main cardioid (x/1200 - 0.15,
         -- y/1200): max |zr|+|zi| stays <= 0.52 even at 10000
         -- iterations, so the fixed 100-iteration orbit provably
         -- never overflows and the checksum is finite.
         local cx = (px - 400) / 1200.0 - 0.15
         local cy = (py - 300) / 1200.0
         local zr, zi = 0.0, 0.0
         for _ = 1, 100 do
            local t = zr * zr - zi * zi + cx
            zi = 2.0 * zr * zi + cy
            zr = t
         end
         s = s + (zr * 1000.0 + zi)
      end
   end
   return s
end

local function kmatmul()
   local n = 256
   local a, b, c = {}, {}, {}
   for i = 0, n - 1 do
      a[i], b[i], c[i] = {}, {}, {}
      for j = 0, n - 1 do
         a[i][j] = (i * 7 + j) % 8 + 0.0
         b[i][j] = (i * 3 + j * 5) % 8 + 0.0
         c[i][j] = 0.0
      end
   end
   for i = 0, n - 1 do
      local ai, ci = a[i], c[i]
      for k = 0, n - 1 do
         local aik = ai[k]
         local bk = b[k]
         for j = 0, n - 1 do
            ci[j] = ci[j] + aik * bk[j]
         end
      end
   end
   local s = 0.0
   for i = 0, n - 1 do
      for j = 0, n - 1 do s = s + c[i][j] end
   end
   return s
end

local NB_X = {0.0, 4.84143144246472090e+00, 8.34336671824457987e+00, 1.28943695621391310e+01, 1.53796971133409575e+01}
local NB_Y = {0.0, -1.16032004402742839e+00, 4.12479856412430469e+00, -1.51111514016986312e+01, -2.59193146099879641e+01}
local NB_Z = {0.0, -1.03622044471123109e-01, -4.03523417114321381e-01, -2.23307578892655707e-01, 1.79258772950371181e-01}
local NB_VX = {0.0, 1.66007664274403694e-03, -2.76742510726862411e-03, 2.96460137564761618e-03, 2.68067772490389322e-03}
local NB_VY = {0.0, 7.69901118419740425e-03, 4.99852801234917238e-03, 2.37847173959480950e-03, 1.62824170038242295e-03}
local NB_VZ = {0.0, -6.90460016972063023e-05, 2.30417297573763929e-05, -2.96589568540237556e-05, -9.51592254519715870e-05}
local NB_M = {1.0, 9.54791938424326609e-04, 2.85885980666130812e-04, 4.36624404335156298e-05, 5.15138902046611451e-05}

local function knbody()
   -- bodies are 0-indexed like the C original; the NB_* tables above are
   -- 1-based Lua lists, so remap i -> i-1 (no unpack: LuaJIT 5.1 lacks
   -- table.unpack and Lua 5.4 lacks unpack).
   local function copy5(t)
      return { [0] = t[1], [1] = t[2], [2] = t[3], [3] = t[4], [4] = t[5] }
   end
   local x, y, z = copy5(NB_X), copy5(NB_Y), copy5(NB_Z)
   local vx, vy, vz = copy5(NB_VX), copy5(NB_VY), copy5(NB_VZ)
   local m = copy5(NB_M)
   local px, py, pz = 0.0, 0.0, 0.0
   for i = 1, 4 do
      px = px + vx[i] * m[i]; py = py + vy[i] * m[i]; pz = pz + vz[i] * m[i]
   end
   vx[0] = -px; vy[0] = -py; vz[0] = -pz
   for _ = 1, 5000000 do
      for i = 0, 4 do
         local bix, biy, biz = 0.0, 0.0, 0.0
         for j = 0, 4 do
            if j ~= i then
               local dx = x[j] - x[i]; local dy = y[j] - y[i]; local dz = z[j] - z[i]
               local d2 = dx * dx + dy * dy + dz * dz + 1e-9
               local inv = 1.0 / math.sqrt(d2)
               local mag = m[j] * inv * inv * inv
               bix = bix + dx * mag; biy = biy + dy * mag; biz = biz + dz * mag
            end
         end
         vx[i] = vx[i] + 0.01 * bix; vy[i] = vy[i] + 0.01 * biy; vz[i] = vz[i] + 0.01 * biz
      end
      for i = 0, 4 do
         x[i] = x[i] + 0.01 * vx[i]; y[i] = y[i] + 0.01 * vy[i]; z[i] = z[i] + 0.01 * vz[i]
      end
   end
   local e = 0.0
   for i = 0, 4 do
      e = e + 0.5 * m[i] * (vx[i] * vx[i] + vy[i] * vy[i] + vz[i] * vz[i])
      for j = i + 1, 4 do
         local dx = x[j] - x[i]; local dy = y[j] - y[i]; local dz = z[j] - z[i]
         e = e - (m[i] * m[j]) / math.sqrt(dx * dx + dy * dy + dz * dz)
      end
   end
   return e
end

local shapes = {}
do
   for v = 1, 6 do
      shapes[v] = { v = v, step = function(self, x) return x + self.v end }
   end
end

local function kpoly(nshapes)
   local site = {}
   for i = 1, nshapes do site[i] = shapes[i] end
   local s = 0
   for i = 0, 999999 do
      s = s + site[(i % nshapes) + 1]:step(i)
   end
   return s
end

local k = arg[1]
if k == "fib" then
   print(string.format("%.0f", kfib(30)))
elseif k == "sum" then
   print(string.format("%.0f", ksum()))
elseif k == "sumvar" then
   print(string.format("%.0f", ksumvar()))
elseif k == "parse" then
   print(string.format("%.0f", kparse()))
elseif k == "mandel" then
   print(string.format("%.17e", kmandel()))
elseif k == "matmul" then
   print(string.format("%.15e", kmatmul()))
elseif k == "nbody" then
   print(string.format("%.15e", knbody()))
elseif k == "poly_mono" then
   print(string.format("%.0f", kpoly(1)))
elseif k == "poly_bi" then
   print(string.format("%.0f", kpoly(2)))
elseif k == "poly_mega" then
   print(string.format("%.0f", kpoly(6)))
else
   io.stderr:write("unknown kernel " .. tostring(k) .. "\n")
   os.exit(2)
end
