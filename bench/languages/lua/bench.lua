-- The four rules in Lua, for LuaJIT and Luau. Arguments: <rule> <plain|tuned>.
-- See ../README.md for what every version must do. Lua counts with 64-bit numbers, so it has no hash to compare.
local rule, style = ...
local ffi = jit and require("ffi")
local clock, sqrt, floor, max, min = os.clock, math.sqrt, math.floor, math.max, math.min

local DT, PX, PY = 1 / 60, 1536, 764
local ENEMIES, SHOTS = 10000, 1000

-- os.clock counts whole milliseconds on Windows in LuaJIT, so ask the system there.
if ffi and ffi.os == "Windows" then
  ffi.cdef("int QueryPerformanceCounter(int64_t *); int QueryPerformanceFrequency(int64_t *);")
  local now = ffi.new("int64_t[1]")
  ffi.C.QueryPerformanceFrequency(now)
  local rate = tonumber(now[0])
  clock = function()
    ffi.C.QueryPerformanceCounter(now)
    return tonumber(now[0]) / rate
  end
end

local sx, sy = 1, 1
local function roll()
  sx = (sx * 1229 + 1) % 4096
  sy = (sy * 1013 + 7) % 2039
end

local total = 0

local function median(frames, frame)
  local times = {}
  for i = 1, frames do
    local start = clock()
    frame()
    local t = (clock() - start) * 1000
    if i > frames / 2 then times[#times + 1] = t end
  end
  table.sort(times)
  return times[floor(#times / 2) + 1]
end

-- Plain: a table for each enemy, and the rule as a loop.

local function enemies(vy)
  local list = {}
  for i = 1, ENEMIES do
    roll()
    list[i] = { x = sx * 0.75, y = sy * 0.75, vx = 0, vy = vy, speed = 30, hp = 100, target = false }
  end
  return list
end
local function move(list)
  for i = 1, #list do
    local t = list[i]
    t.x = t.x + t.vx * DT
    t.y = t.y + t.vy * DT
  end
end
local function walk(e, tx, ty)
  local dx, dy = tx - e.x, ty - e.y
  local far = sqrt(dx * dx + dy * dy)
  if far > 4 then
    e.vx = dx / far * e.speed
    e.vy = dy / far * e.speed
  else
    e.vx = 0
    e.vy = 0
  end
end
local function sum(list)
  for _, t in ipairs(list) do total = total + t.x + t.y + t.vx + t.vy end
end

local plain = {}
function plain.chase(frames)
  local list = enemies(0)
  local t = median(frames, function()
    for i = 1, #list do walk(list[i], PX, PY) end
    move(list)
  end)
  sum(list)
  return t
end
function plain.follow(frames)
  local list = enemies(0)
  for i = 1, #list do
    roll()
    list[i].target = list[floor(sx * 625 / 256) + 1]
  end
  local t = median(frames, function()
    for i = 1, #list do
      local e = list[i]
      walk(e, e.target.x, e.target.y)
    end
    move(list)
  end)
  sum(list)
  return t
end
function plain.hits(frames)
  local list, shots = enemies(15), {}
  for i = 1, SHOTS do
    roll()
    shots[i] = { x = sx * 0.75, y = sy * 0.75, vx = 60, vy = 0, damage = 1 }
  end
  local t = median(frames, function()
    for k = 1, #shots do
      local s = shots[k]
      local x, y, damage = s.x, s.y, s.damage
      for i = 1, #list do
        local e = list[i]
        local dx, dy = e.x - x, e.y - y
        if dx * dx + dy * dy < 64 then e.hp = e.hp - damage end
      end
    end
    move(list)
    move(shots)
  end)
  for _, e in ipairs(list) do total = total + e.x + e.y + e.hp end
  return t
end
function plain.spray(frames)
  local shots = {}
  local t = median(frames, function()
    for _ = 1, 100 do
      roll()
      shots[#shots + 1] =
        { x = PX, y = PY, vx = (sx - 2048) * 0.125, vy = (sy - 1019) * 0.25, damage = 1, life = 64 + floor(sx / 64) }
    end
    local kept, count = 0, #shots
    for i = 1, count do
      local s = shots[i]
      s.life = s.life - 1
      if s.life > 0 then
        kept = kept + 1
        shots[kept] = s
      end
    end
    for i = count, kept + 1, -1 do shots[i] = nil end
    move(shots)
  end)
  sum(shots)
  return t
end

-- Tuned: one array for each field, with 32-bit numbers in LuaJIT. A grid for the hits, and dead shots swapped with
-- the last one.

local function column(n, value)
  if ffi then return ffi.new("float[?]", n + 1, value) end
  return table.create(n, value)
end
local function whole(n)
  if ffi then return ffi.new("int[?]", n + 1) end
  return table.create(n, 0)
end
local function columns(n, vx, vy)
  local x, y = column(n, 0), column(n, 0)
  for i = 1, n do
    roll()
    x[i], y[i] = sx * 0.75, sy * 0.75
  end
  return x, y, column(n, vx), column(n, vy)
end
local function go(n, x, y, vx, vy)
  for i = 1, n do
    x[i] = x[i] + vx[i] * DT
    y[i] = y[i] + vy[i] * DT
  end
end
local function sums(n, x, y, vx, vy)
  for i = 1, n do total = total + x[i] + y[i] + vx[i] + vy[i] end
end

local tuned = {}
function tuned.chase(frames)
  local x, y, vx, vy = columns(ENEMIES, 0, 0)
  local speed = column(ENEMIES, 30)
  local t = median(frames, function()
    for i = 1, ENEMIES do
      local dx, dy = PX - x[i], PY - y[i]
      local far = sqrt(dx * dx + dy * dy)
      if far > 4 then
        vx[i] = dx / far * speed[i]
        vy[i] = dy / far * speed[i]
      else
        vx[i] = 0
        vy[i] = 0
      end
    end
    go(ENEMIES, x, y, vx, vy)
  end)
  sums(ENEMIES, x, y, vx, vy)
  return t
end
function tuned.follow(frames)
  local x, y, vx, vy = columns(ENEMIES, 0, 0)
  local speed, target = column(ENEMIES, 30), whole(ENEMIES)
  for i = 1, ENEMIES do
    roll()
    target[i] = floor(sx * 625 / 256) + 1
  end
  local t = median(frames, function()
    for i = 1, ENEMIES do
      local at = target[i]
      local dx, dy = x[at] - x[i], y[at] - y[i]
      local far = sqrt(dx * dx + dy * dy)
      if far > 4 then
        vx[i] = dx / far * speed[i]
        vy[i] = dy / far * speed[i]
      else
        vx[i] = 0
        vy[i] = 0
      end
    end
    go(ENEMIES, x, y, vx, vy)
  end)
  sums(ENEMIES, x, y, vx, vy)
  return t
end
function tuned.hits(frames)
  local W, H, SIDE = 100, 50, 1 / 32
  local x, y, vx, vy = columns(ENEMIES, 0, 15)
  local hp = column(ENEMIES, 100)
  local shot_x, shot_y, shot_vx, shot_vy = columns(SHOTS, 60, 0)
  local damage = column(SHOTS, 1)
  local start, items, cell = whole(W * H + 1), whole(ENEMIES), whole(ENEMIES)
  local t = median(frames, function()
    for i = 1, W * H + 1 do start[i] = 0 end
    for i = 1, ENEMIES do
      local at = floor(y[i] * SIDE) * W + floor(x[i] * SIDE) + 1
      cell[i] = at
      start[at] = start[at] + 1
    end
    local n = 1
    for i = 1, W * H + 1 do
      n = n + start[i]
      start[i] = n
    end
    for i = ENEMIES, 1, -1 do
      local first = start[cell[i]] - 1
      start[cell[i]] = first
      items[first] = i
    end
    for k = 1, SHOTS do
      local px, py = shot_x[k], shot_y[k]
      local left, right = max(0, floor((px - 8) * SIDE)), min(W - 1, floor((px + 8) * SIDE))
      local top, bottom = max(0, floor((py - 8) * SIDE)), min(H - 1, floor((py + 8) * SIDE))
      for row = top, bottom do
        for j = start[row * W + left + 1], start[row * W + right + 2] - 1 do
          local i = items[j]
          local dx, dy = x[i] - px, y[i] - py
          if dx * dx + dy * dy < 64 then hp[i] = hp[i] - damage[k] end
        end
      end
    end
    go(ENEMIES, x, y, vx, vy)
    go(SHOTS, shot_x, shot_y, shot_vx, shot_vy)
  end)
  for i = 1, ENEMIES do total = total + x[i] + y[i] + hp[i] end
  return t
end
function tuned.spray(frames)
  local room, n = 20000, 0
  local x, y, vx, vy, life = column(room, 0), column(room, 0), column(room, 0), column(room, 0), whole(room)
  local t = median(frames, function()
    for _ = 1, 100 do
      roll()
      n = n + 1
      x[n], y[n], vx[n], vy[n] = PX, PY, (sx - 2048) * 0.125, (sy - 1019) * 0.25
      life[n] = 64 + floor(sx / 64)
    end
    local i = 1
    while i <= n do
      local left = life[i] - 1
      life[i] = left
      if left > 0 then
        i = i + 1
      else
        -- The last one comes here and takes its turn next.
        x[i], y[i], vx[i], vy[i], life[i] = x[n], y[n], vx[n], vy[n], life[n]
        n = n - 1
      end
    end
    go(n, x, y, vx, vy)
  end)
  sums(n, x, y, vx, vy)
  return t
end

local t = (style == "tuned" and tuned or plain)[rule](rule == "hits" and 120 or 600)
print(string.format("%.6f - %.3f", t, total))
