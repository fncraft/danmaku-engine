-- Only this table is visible to an authored chunk. Commands are snapshots,
-- so authors can reuse an options table inside a loop.
local env = { ipairs = ipairs, assert = assert, math = {
    floor = math.floor, ceil = math.ceil, min = math.min, max = math.max, abs = math.abs
} }
local commands, scope, last = {}, nil, nil
local remaining = 1024 * 1024
local function emit(op, fields)
    assert(#commands < 16000, "too many script commands")
    local row = {op = op}
    for key, value in pairs(fields or {}) do
        assert(type(key) == "string" and key ~= "op", "expected named options")
        local kind = type(value)
        assert(kind == "string" or kind == "number" or kind == "boolean", "expected a scalar option: " .. key)
        if kind == "number" then
            value = assert(math.tointeger(value), "expected a whole number: " .. key)
        end
        remaining = remaining - #key - (kind == "string" and #value or 8)
        assert(remaining >= 0, "script content too large")
        row[key] = value
    end
    commands[#commands + 1] = row
    return row
end

local function define(op, options)
    assert(not scope, "define " .. op .. " outside stages and patterns")
    return emit(op, options)
end
function env.game(options) define("game", options) end
function env.player(options) define("player", options) end
function env.weapon(options) define("weapon", options) end
function env.sprite(name, options)
    assert(type(name) == "string" and #name <= 128, "invalid sprite name")
    define("sprite", options).name = name
end
function env.background(options) define("background", options) end
function env.animation(name, ticks, frames)
    assert(type(name) == "string" and #name <= 120 and #frames >= 2, "animation needs a name and frames")
    define("clip", { name=name, ticks=ticks, count=#frames })
    for i, frame in ipairs(frames) do
        env.sprite(i == 1 and name or name .. "#" .. i, frame)
    end
end
function env.enemy(name, options)
    assert(type(name) == "string" and #name <= 80, "invalid enemy name")
    define("enemy", options).name = name
end
function env.on(event, options)
    assert(type(event) == "string" and #event <= 32, "invalid event")
    define("reaction", options).event = event
end

function env.pattern(name, body)
    assert(not scope, "define patterns outside stages")
    scope, last = "pattern", nil
    emit("pattern", {name=name})
    body()
    scope = nil
end

local function fire(shape, options)
    assert(scope == "pattern", "shots belong inside pattern()")
    last = emit("shot", options)
    last.shape = shape
    last.wait = last.wait or 0
    if last.repeats then last["repeat"], last.repeats = last.repeats, nil end
    if last.sprite == "star" then last.sprite = 0
    elseif last.sprite == "blue_orb" then last.sprite = 1
    elseif last.sprite == "pearl" then last.sprite = 2 end
end
function env.ring(t) fire("ring", t) end
function env.fan(t) fire("fan", t) end
function env.rain(t) fire("rain", t) end

function env.stage(title, body, subtitle)
    assert(not scope, "cannot nest stages")
    scope = "stage"
    emit("stage", {title=title, subtitle=subtitle})
    body()
    if scope then env.stage_clear() end
end
local function in_stage()
    assert(scope == "stage", "expected a stage event")
end
function env.stage_clear()
    in_stage()
    emit("end")
    scope = nil
end
function env.wait_ticks(n)
    assert(type(n) == "number" and n >= 0 and n <= 4294967295 and n % 1 == 0, "invalid tick count")
    n = math.tointeger(n)
    if scope == "pattern" then
        assert(last, "fire a shot before waiting")
        last.wait = last.wait + n
    else
        in_stage()
        emit("wait", {ticks=n})
    end
end
function env.wait(seconds)
    assert(seconds >= 0 and seconds <= 35791394, "invalid delay")
    env.wait_ticks(math.floor(seconds * 120 + 0.5))
end
function env.music(file)
    in_stage()
    emit("music", {file=file})
end
function env.wave(kind, options)
    in_stage()
    local row = emit("wave", options)
    assert(type(kind) == "string", "expected enemy kind")
    remaining = remaining - #kind
    assert(remaining >= 0, "script content too large")
    row.kind = kind
end
function env.wait_clear()
    in_stage()
    emit("clear")
end
-- Store a reusable scene as a function. Expansion happens during loading.
local scenes = {}
function env.dialogue(name, body)
    if body then
        assert(not scope and type(body) == "function", "define dialogue outside stages")
        assert(not scenes[name], "duplicate dialogue")
        scenes[name] = body
    else
        in_stage()
        assert(scenes[name], "unknown dialogue: " .. name)()
    end
end
function env.say(speaker, text, options)
    in_stage()
    local row = emit("say", options)
    row.speaker, row.text = speaker, text
    assert(type(speaker) == "string" and type(text) == "string", "say needs speaker and text")
    remaining = remaining - #speaker - #text
    assert(remaining >= 0, "dialogue too large")
end
function env.boss(options)
    in_stage()
    local info = {}
    for k,v in pairs(options) do if k ~= "phases" then info[k] = v end end
    emit("boss", info)
    for _, phase in ipairs(options.phases) do emit("phase", phase) end
end
return env, commands
