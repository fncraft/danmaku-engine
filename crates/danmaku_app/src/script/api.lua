-- The authoring API. Only `env` is visible to an authored chunk. Commands are
-- snapshots, so authors can reuse an options table inside a loop.
--
-- `where_` (from Rust) names the innermost author line, such as "main.lua:12".
-- Every error and every command carries it, so messages point at the
-- author's own code instead of this file.
local where_, log, image_size = ...

local function fail(message)
    error(where_() .. ": " .. message, 0)
end
local function check(ok, message)
    if not ok then fail(message) end
    return ok
end

local env = {
    ipairs = ipairs, assert = assert, error = error, select = select,
    type = type, tostring = tostring, tonumber = tonumber,
    math = {
        floor = math.floor, ceil = math.ceil, min = math.min, max = math.max,
        abs = math.abs, sqrt = math.sqrt, sin = math.sin, cos = math.cos,
        tan = math.tan, atan = math.atan, rad = math.rad, deg = math.deg,
        fmod = math.fmod, pi = math.pi, huge = math.huge,
    },
    string = {
        format = string.format, rep = string.rep, sub = string.sub,
        upper = string.upper, lower = string.lower, len = string.len,
        find = string.find, gsub = string.gsub, match = string.match,
    },
    table = {
        insert = table.insert, remove = table.remove, concat = table.concat,
        unpack = table.unpack, sort = table.sort,
    },
}

-- print() writes to the terminal with the line it came from.
function env.print(...)
    local parts = {}
    for i = 1, select("#", ...) do parts[i] = tostring((select(i, ...))) end
    log(where_(), table.concat(parts, "  "))
end

local commands, scope, last = {}, nil, nil
local remaining = 1024 * 1024
local function spend(bytes)
    remaining = remaining - bytes
    check(remaining >= 0, "the script produces too much data (the limit is 1 MiB)")
end

-- Angles are interchangeable modulo 360, so a long spiral can keep counting.
local angles = { angle = true, turn = true, focus_angle = true }

local function emit(op, fields, call)
    check(#commands < 16000,
        "the script produces more than 16000 commands. Check for a loop that runs too many times")
    local row = { op = op, at = where_() }
    for key, value in pairs(fields or {}) do
        check(type(key) == "string",
            call .. " options need names, like { count = 8 }, not a plain list")
        check(key ~= "op" and key ~= "at", "`" .. key .. "` is not an option of " .. call)
        local kind = type(value)
        check(kind == "string" or kind == "number" or kind == "boolean",
            "option `" .. key .. "` of " .. call .. " should be a number, text or true/false, not a " .. kind)
        if kind == "number" then
            check(value == value and value ~= math.huge and value ~= -math.huge,
                "option `" .. key .. "` of " .. call .. " is not a finite number")
            -- Positions, speeds and angles are whole numbers. Round instead of
            -- making authors do it, so `x = 100 * math.cos(a)` just works.
            -- Only huge values are wrapped, so existing games replay exactly.
            if angles[key] and math.abs(value) > 32767 then value = value % 360 end
            check(math.abs(value) < 2 ^ 53, "option `" .. key .. "` of " .. call .. " is too large")
            value = math.tointeger(math.floor(value + 0.5))
        end
        spend(#key + (kind == "string" and #value or 8))
        row[key] = value
    end
    commands[#commands + 1] = row
    return row
end

-- Check that a call received a table of options.
local function options(call, value, example, optional)
    if value == nil and optional then return {} end
    check(type(value) == "table",
        call .. " expects options in braces, like " .. example)
    return value
end
local function name(call, value, limit, example)
    check(type(value) == "string" and value:match("%S"),
        call .. " needs a name in quotes first, like " .. example)
    check(#value <= limit, call .. " name is longer than " .. limit .. " bytes")
    return value
end

-- A shallow copy, so filling in defaults never changes the author's table.
local function copy(t)
    local out = {}
    for k, v in pairs(t) do out[k] = v end
    return out
end
local function ticks_of(s) return math.floor(s * 120 + 0.5) end

local function define(op, fields, call, example)
    check(scope == nil, call .. " sets up the game, so call it at the top of the file, outside stage() and pattern()")
    return emit(op, options(call, fields, example), call)
end
local hero
-- Names that get a side-panel portrait: true means find it by name.
local faces, portraits_for = {}, {}
function env.game(t)
    t = options("game()", t, 'game { title = "My Game" }')
    hero = t.hero
    define("game", t, "game()", "")
end
function env.player(t) define("player", t, "player()", "player { lives = 3 }") end
-- One emitter, or a fan of them with no angle arithmetic:
--   weapon { shots = 5, spread = 40, focus_spread = 8 }
-- `spread` is the full width in degrees, narrowing to `focus_spread` while
-- focused. `gap` is the sideways distance between neighbouring shots.
function env.weapon(t)
    local example = "weapon { shots = 3, spread = 24 }"
    t = options("weapon()", t, example)
    if t.shots == nil then return define("weapon", t, "weapon()", example) end
    local n = t.shots
    check(math.type(n) == "integer" and n >= 1 and n <= 32,
        "weapon(): `shots` is a whole number from 1 to 32")
    local spread, focus = t.spread or 0, t.focus_spread
    local gap = t.gap or 8
    for i = 1, n do
        local one = copy(t)
        one.shots, one.spread, one.focus_spread, one.gap = nil, nil, nil, nil
        local offset = n > 1 and (i - 1) / (n - 1) - 0.5 or 0
        one.angle = (t.angle or 0) + offset * spread
        one.x = (t.x or 0) + (i - (n + 1) / 2) * gap
        if focus then
            one.focus_angle = (t.angle or 0) + offset * focus
            one.focus_x = (t.x or 0) + (i - (n + 1) / 2) * gap / 2
        end
        define("weapon", one, "weapon()", example)
    end
end

-- Stage art. Written either way:
--   background(1, "sky.png")
--   background { stage = 1, file = "scenery.png", column = 1, columns = 3 }
-- Rows go first in the command list, so a stage can declare its own art.
local stages = 0
local function add_background(t, call)
    local row = emit("background", t, call)
    if stages > 0 then
        table.remove(commands)
        table.insert(commands, 1, row)
    end
end
function env.background(n, file)
    check(scope == nil, "background() goes at the top level. Inside a stage, use stage(\"Title\", { background = \"sky.png\" }, function() ... end)")
    if type(n) == "number" or n == "title" then
        check(type(file) == "string", 'background() needs a picture, like background(1, "sky.png")')
        add_background({ stage = n == "title" and 0 or n, file = file }, "background()")
    else
        add_background(options("background()", n, 'background(1, "sky.png")'), "background()")
    end
end

-- Sprites. Leave out the rectangle to use the whole picture:
--   sprite("player", "me.png")
--   sprite("player", { file = "sheet.png", x = 0, y = 0, w = 32, h = 32, pixels = 32 })
local function whole(t, call)
    if t.w == nil or t.h == nil then
        check(type(t.file) == "string", call .. ' needs a picture, like sprite("player", "me.png")')
        local w, h = image_size(t.file)
        check(w, 'cannot find the picture "' .. t.file .. '" in the game folder. Use a PNG file, or give x, y, w and h')
        t.x, t.y = t.x or 0, t.y or 0
        t.w, t.h = t.w or w - t.x, t.h or h - t.y
    end
    return t
end
function env.sprite(n, t, extra)
    local example = 'sprite("player", "me.png")'
    n = name("sprite()", n, 128, example)
    if type(t) == "string" then
        local file = t
        t = copy(options("sprite()", extra, example, true))
        t.file = file
    else
        t = copy(options("sprite()", t, example))
    end
    t = whole(t, "sprite()")
    define("sprite", t, "sprite()", example).name = n
end

-- Animations. Slice a strip of equal frames, or list each frame:
--   animation("player", "walk.png", { frames = 4 })
--   animation("player", 10, { frame1, frame2, ... })
function env.animation(n, ticks, frames)
    local example = 'animation("player", "walk.png", { frames = 4 })'
    n = name("animation()", n, 120, example)
    if type(ticks) == "string" then
        local t = copy(options("animation()", frames, example, true))
        local file, count = ticks, t.frames or 0
        check(math.type(count) == "integer" and count >= 2,
            "animation() needs how many frames the picture holds, like " .. example)
        local w, h = image_size(file)
        check(w, 'cannot find the picture "' .. file .. '" in the game folder')
        local rows, row = t.rows or 1, t.row or 1
        local fw, fh = w // count, h // rows
        frames = {}
        for i = 1, count do
            frames[i] = { file = file, x = (i - 1) * fw, y = (row - 1) * fh, w = fw, h = fh, pixels = t.pixels }
        end
        ticks = t.ticks or 10
    end
    check(type(ticks) == "number" and ticks >= 1,
        "animation() needs a picture or the ticks per frame second, like " .. example)
    check(type(frames) == "table" and #frames >= 2,
        "animation() needs at least two frames, like " .. example)
    define("clip", { name = n, ticks = ticks, count = #frames }, "animation()", "")
    for i, frame in ipairs(frames) do
        env.sprite(i == 1 and n or n .. "#" .. i, frame)
    end
end

-- Enemies need only a name; health and size have friendly defaults.
function env.enemy(n, t)
    local example = 'enemy("moth", { pattern = "spin" })'
    n = name("enemy()", n, 80, example)
    t = copy(options("enemy()", t, example, true))
    t.health, t.radius = t.health or 10, t.radius or 14
    define("enemy", t, "enemy()", example).name = n
end
local events = { graze = true, bomb = true, miss = true }
function env.on(event, t)
    check(events[event], 'on() needs "graze", "bomb" or "miss" first, like on("graze", { every = 20, bombs = 1 })')
    define("reaction", t, "on()", 'on("graze", { every = 20, bombs = 1 })').event = event
end

local function body_of(call, body, example)
    check(type(body) == "function",
        call .. " needs a function holding its steps, like " .. example)
end

local patterns = {}
function env.pattern(n, body)
    local example = 'pattern("spin", function() ring { count = 8 } end)'
    check(scope == nil, "define pattern() at the top level, not inside a stage or another pattern")
    n = name("pattern()", n, 200, example)
    body_of("pattern()", body, example)
    check(not patterns[n], 'there is already a pattern called "' .. n .. '"')
    patterns[n] = true
    scope, last = "pattern", nil
    emit("pattern", { name = n }, "pattern()")
    body()
    check(last, 'pattern "' .. n .. '" fires nothing. Add a ring, fan or rain')
    -- Without a final wait, rest one second before the pattern repeats.
    if last.wait == 0 then last.wait = 120 end
    scope = nil
end

local sprites = { star = 0, blue_orb = 1, pearl = 2 }
local counts = { ring = 8, fan = 5, rain = 3 }
local function fire(shape, t)
    local example = shape .. " { count = 8 }"
    check(scope == "pattern",
        shape .. "() fires bullets, so it belongs inside a pattern(...) body. Enemies and bosses then use that pattern by name")
    t = copy(options(shape .. "()", t, example, true))
    if t.repeats ~= nil then
        check(t["repeat"] == nil, shape .. "() has both `repeats` and `repeat`. Keep `repeats`")
    end
    t.count = t.count or counts[shape]
    -- `every` is the pause after each volley in seconds; `wait` is in ticks.
    if t.every ~= nil then
        check(type(t.every) == "number" and t.every >= 0, shape .. "(): `every` is a number of seconds, like every = 0.1")
        check(t.wait == nil, shape .. "() has both `every` and `wait`. Keep one")
        t.wait, t.every = ticks_of(t.every), nil
    end
    last = emit("shot", t, shape .. "()")
    last.shape = shape
    last.wait = last.wait or 0
    if last.repeats then last["repeat"], last.repeats = last.repeats, nil end
    if type(last.sprite) == "string" then
        check(sprites[last.sprite], 'unknown sprite "' .. last.sprite .. '". Use "star", "blue_orb" or "pearl"')
        last.sprite = sprites[last.sprite]
    end
end
function env.ring(t) fire("ring", t) end
function env.fan(t) fire("fan", t) end
function env.rain(t) fire("rain", t) end
-- A ring that rotates a little each time: no angle arithmetic needed.
function env.spiral(t)
    t = copy(options("spiral()", t, "spiral { count = 6 }", true))
    t.repeats, t.turn = t.repeats or 30, t.turn or 12
    if t.wait == nil then t.every = t.every or 0.1 end
    fire("ring", t)
end

function env.stage(title, body, extra)
    local example = 'stage("Night", function() wave("drone") end)'
    check(scope ~= "stage", "stage() cannot go inside another stage. Close the first one with `end)` before the next")
    check(scope == nil, "stage() cannot go inside a pattern")
    check(type(title) == "string", "stage() needs a title in quotes first, like " .. example)
    -- Options may come before or after the body.
    if type(body) ~= "function" and type(extra) == "function" then body, extra = extra, body end
    body_of("stage()", body, example)
    if type(extra) == "string" then extra = { subtitle = extra } end
    extra = options("stage()", extra, 'stage("Night", { subtitle = "Act one", music = "night.ogg" }, function() ... end)', true)
    for key in pairs(extra) do
        check(key == "subtitle" or key == "music" or key == "background",
            "stage() options are subtitle, music and background, not `" .. tostring(key) .. "`")
    end
    stages = stages + 1
    if extra.background then
        add_background({ stage = stages, file = extra.background }, "stage()")
    end
    scope = "stage"
    emit("stage", { title = title, subtitle = extra.subtitle }, "stage()")
    if extra.music then env.music(extra.music) end
    body()
    if scope then env.stage_clear() end
end
local function in_stage(call)
    if scope == "pattern" then
        fail(call .. " belongs inside a stage(...) body, not a pattern. A pattern only fires bullets")
    end
    check(scope == "stage", call .. " belongs inside a stage(...) body")
end
function env.stage_clear()
    in_stage("stage_clear()")
    emit("end", nil, "stage_clear()")
    scope = nil
end

-- Convert seconds into ticks, for options measured in ticks.
function env.seconds(s)
    check(type(s) == "number" and s >= 0 and s <= 35791394,
        "seconds() needs a number of seconds, like seconds(1.5)")
    return ticks_of(s)
end
function env.wait_ticks(n)
    check(type(n) == "number" and n >= 0 and n <= 4294967295,
        "wait_ticks() needs a number of ticks (120 per second), like wait_ticks(30)")
    n = math.tointeger(math.floor(n + 0.5))
    if scope == "pattern" then
        check(last, "fire a shot before the first wait in a pattern. A pattern starts with ring, fan or rain")
        last.wait = last.wait + n
    else
        in_stage("wait()")
        emit("wait", { ticks = n }, "wait()")
    end
end
function env.wait(s)
    check(type(s) == "number" and s >= 0 and s <= 35791394,
        "wait() needs a number of seconds, like wait(0.5)")
    env.wait_ticks(ticks_of(s))
end
function env.music(file)
    in_stage("music()")
    check(file == nil or type(file) == "string",
        'music() needs a file name in quotes, like music("theme.ogg"), or nothing to fade out')
    emit("music", { file = file }, "music()")
end

-- Named spots across the 720-wide playfield.
local spots = { left = 180, center = 360, centre = 360, right = 540 }
local function spot(t, key)
    local v = t[key]
    if type(v) == "string" then
        check(spots[v], "`" .. key .. '` can be a number or "left", "center" or "right", not "' .. v .. '"')
        t[key] = spots[v]
    end
end
function env.wave(kind, t)
    local example = 'wave("moth", { x = "left" })'
    in_stage("wave()")
    kind = name("wave()", kind, 80, example)
    t = copy(options("wave()", t, example, true))
    spot(t, "x")
    spot(t, "to_x")
    -- With no height given, fly in from above and stop near the top.
    if t.y == nil then
        t.y = -24
        if t.to_y == nil then t.to_y = 160 end
    end
    t.x = t.x or 360
    local row = emit("wave", t, "wave()")
    spend(#kind)
    row.kind = kind
end
-- Several enemies spread evenly across the screen, one after another.
--   row("moth", { count = 4, every = 0.5 })
-- Other options are passed to each wave.
function env.row(kind, t)
    local example = 'row("moth", { count = 4 })'
    in_stage("row()")
    t = copy(options("row()", t, example, true))
    local count, every = t.count or 4, t.every or 0.4
    check(math.type(count) == "integer" and count >= 1, "row(): `count` is a whole number of enemies, like count = 4")
    check(type(every) == "number" and every >= 0, "row(): `every` is the seconds between enemies, like every = 0.5")
    t.count, t.every = nil, nil
    for i = 1, count do
        local one = copy(t)
        one.x = 720 * i / (count + 1)
        env.wave(kind, one)
        if i < count and every > 0 then env.wait(every) end
    end
end
function env.wait_clear()
    in_stage("wait_clear()")
    emit("clear", nil, "wait_clear()")
end
-- Store a reusable scene as a function. Expansion happens during loading.
local scenes = {}
function env.dialogue(n, body)
    local example = 'dialogue("intro", function() say("Pip", "Hello!") end)'
    if body ~= nil then
        check(scope == nil, "define dialogue() at the top level. Inside a stage, play it with dialogue(\"" .. tostring(n) .. "\")")
        n = name("dialogue()", n, 200, example)
        body_of("dialogue()", body, example)
        check(not scenes[n], 'there is already a dialogue called "' .. n .. '"')
        scenes[n] = body
    else
        in_stage("dialogue()")
        check(scenes[n], 'no dialogue called "' .. tostring(n) .. '". Define it above the stage with ' .. example)
        scenes[n]()
    end
end

-- Find "Pip"'s portrait as pip.png, portraits/pip.png or cast/pip.png.
local function find_portrait(speaker)
    local base = speaker:lower():gsub("%s+", "_")
    for _, folder in ipairs({ "", "portraits/", "cast/" }) do
        local file = folder .. base .. ".png"
        if image_size(file) then return file end
    end
end
-- Each speaker keeps the portrait, side and speed of their previous line, so
-- only the first line needs them. Unset, the portrait is found by name, the
-- hero or first speaker stands on the left and everyone else on the right.
-- `portrait = false` turns automatic portraits off for a speaker.
local voices, first_speaker = {}, nil
function env.say(speaker, text, t)
    in_stage("say()")
    check(type(speaker) == "string" and type(text) == "string",
        'say() needs a speaker and a line in quotes, like say("Pip", "Hello!")')
    t = options("say()", t, 'say("Pip", "Hello!", { portrait = "pip.png" })', true)
    local voice = voices[speaker]
    -- Narration (a blank speaker) keeps the plain defaults.
    if not voice and speaker:match("%S") then
        first_speaker = first_speaker or speaker
        voice = {}
        if t.portrait == nil then voice.portrait = find_portrait(speaker) end
        if t.side == nil then
            voice.side = (speaker == (hero or first_speaker)) and "left" or "right"
        end
        voices[speaker] = voice
    end
    voice = voice or {}
    voices[speaker] = voice
    for _, key in ipairs({ "portrait", "side", "speed" }) do
        if t[key] ~= nil then voice[key] = t[key] end
    end
    local merged = copy(t)
    for k, v in pairs(voice) do merged[k] = v end
    if merged.portrait == false then merged.portrait = nil end
    local row = emit("say", merged, "say()")
    row.speaker, row.text = speaker, text
    spend(#speaker + #text)
end

-- A boss with one attack can skip the phase list:
--   boss { name = "Keeper", pattern = "spin" }
-- Phases default to 400 health and 30 seconds.
local phase_keys = { pattern = true, health = true, seconds = true, bonus = true, sway = true, period = true }
function env.boss(t)
    local example = 'boss { name = "Keeper", pattern = "spin" }'
    in_stage("boss()")
    t = options("boss()", t, example)
    local phases = t.phases
    local info = {}
    if phases == nil then
        check(t.pattern, "boss() needs a pattern or a list of phases, like " .. example)
        local phase = {}
        for k, v in pairs(t) do
            if phase_keys[k] then phase[k] = v else info[k] = v end
        end
        phases = { phase }
    else
        check(type(phases) == "table" and #phases > 0,
            "boss() needs a list of phases, like boss { name = \"Keeper\", phases = { { pattern = \"spin\" } } }")
        for k, v in pairs(t) do if k ~= "phases" then info[k] = v end end
    end
    -- The side panel shows a boss's portrait; see finish().
    if type(info.name) == "string" then
        local wanted = info.portrait
        check(wanted == nil or wanted == false or type(wanted) == "string",
            "boss(): `portrait` is a picture file in quotes, or false for none")
        if portraits_for[info.name] == nil then
            faces[#faces + 1] = info.name
            portraits_for[info.name] = true
        end
        if wanted ~= nil then portraits_for[info.name] = wanted end
    end
    info.portrait = nil
    emit("boss", info, "boss()")
    for i, phase in ipairs(phases) do
        phase = copy(options("boss phase " .. i, phase, '{ pattern = "spin" }'))
        phase.health, phase.seconds = phase.health or 400, phase.seconds or 30
        emit("phase", phase, "boss phase " .. i)
    end
end

-- After the script has run: give the hero and every boss a side-panel
-- portrait, found by name, unless dialogue already gave them one. Rows go
-- first, where definitions belong.
local function finish()
    if hero and portraits_for[hero] == nil then
        table.insert(faces, 1, hero)
        portraits_for[hero] = true
    end
    for i = #faces, 1, -1 do
        local who = faces[i]
        -- A portrait set in dialogue (even `false`) wins.
        local spoken = voices[who] and voices[who].portrait ~= nil
        local file = portraits_for[who]
        if file == true then file = find_portrait(who) end
        if not spoken and file then
            table.insert(commands, 1, { op = "cast", name = who, portrait = file })
        end
    end
end
return env, commands, finish
