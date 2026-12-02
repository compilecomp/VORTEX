-- CEP:FILE scripts/bench/kernels/kernels.lua
-- CEP:WHAT Lua 5.4 implementation of the benchmark kernels, selected by arg.
-- CEP:WHY Dynamic-language reference for the cross-language suite.
-- CEP:CLASS CEP-2
-- CEP:STATUS complete
-- CEP:FAILURE Errors out on unknown kernel names.
-- CEP:ASSUMES Lua 5.4 64-bit integers, binary64 floats.
-- CEP:COST O(kernel work).
-- CEP:EVIDENCE docs/audit/benchmark_raw.json
local PARSE_MASK = (1 << 43) - 1

local function parse_word(k)
   local v = (k * 2654435761) % 100000000
   local w = 0
   for j = 0, 3 do
      local d = (v // (10 ^ (7 - j))) % 10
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
   for i = 0, 99999999 do s = s + ((i * 7) & 65535) end
   return s
end

local function kparse()
   local s = 0
   for _ = 1, 400 do
      for k = 0, 511 do
         local w = parse_word(k)
         for _ = 1, 4 do
            local dig = ((w >> 56) & 255) - 48
            s = (s * 10 + dig) & PARSE_MASK
            w = (w << 8) & 0xFFFFFFFFFFFFFFFF
         end
      end
   end
   return s
end

local function kmandel()
   local s = 0.0
   for py = 0, 599 do
      for px = 0, 799 do
         local cx = (px - 400) / 200.0 - 0.5
         local cy = (py - 300) / 200.0
         local zr, zi = 0.0, 0.0
         for _ = 1, 100 do
            local t = zr * zr - zi * zi + cx
            zi = 2.0 * zr * zi + cy
            zr = t
         end
         s = s + zr * 1000.0 + zi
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
   print(kfib(30))
elseif k == "sum" then
   print(ksum())
elseif k == "sumvar" then
   print(ksumvar())
elseif k == "parse" then
   print(kparse())
elseif k == "mandel" then
   print(string.format("%.17e", kmandel()))
elseif k == "matmul" then
   print(string.format("%.15e", kmatmul()))
elseif k == "poly_mono" then
   print(kpoly(1))
elseif k == "poly_bi" then
   print(kpoly(2))
elseif k == "poly_mega" then
   print(kpoly(6))
else
   io.stderr:write("unknown kernel " .. tostring(k) .. "\n")
   os.exit(2)
end
