-- MOON GARDEN    Edit this file, save and press R. All art is replaceable.
-- Title screen: Left / Right selects a difficulty. Stage Select starts any chapter.
assets("art")
game { title = "Moon Garden", subtitle = "Four keys to the morning", hero = "Fern" }
effects { attack = "ribbon", bomb = "lotus", duration = seconds(1),
    attack_colour = "#68FFE0", bomb_colour = "#FF8ABC" }
ui { sides = false, items = true, bonus = true, numbers = true, accent = "#FFDC87" }

-- Replace art/player.png with a PNG or a horizontal strip of square frames.
-- Try "spread" or "needle" instead of "satellites".
player {
    loadout = "satellites", size = 68, tilt = 12, hitbox = 4,
    speed = 365, focus_speed = 145, spawn_y = 832,
    lives = 4, bombs = 3, bomb_damage = 35, shot_interval = 7
}
difficulty("easy", { default = true, lives = 6, auto_fire = true, auto_bomb = true,
    density = 75, bullet_speed = 80, boss_health = 85 })
difficulty("hard", { density = 120, bullet_speed = 110, boss_health = 115 })
difficulty("lunatic", { density = 145, bullet_speed = 120, boss_health = 135 })

-- Extra emitters unlock as items accumulate. Focus pulls the satellites inward.
weapon { items = 12, shots = 2, spread = 38, gap = 48, focus_spread = 4 }
weapon { items = 80, option = true, x = -76, focus_x = -32, y = 30, angle = -22, focus_angle = -2 }
weapon { items = 80, option = true, x =  76, focus_x =  32, y = 30, angle =  22, focus_angle =  2 }
on("capture", { points = 15000, bombs = 1 })
on("graze", { every = 45, bombs = 1 })
on("item", { every = 160, lives = 1 })
on("kill", { every = 12, points = 5000, shield = 90 })

-- Pictures come from art/enemies/ and art/bosses/. Names are lowercased.
enemy("mote",   { health = 10, drops = 2 })
enemy("darter", { health = 18, radius = 16, drops = 3 })
enemy("bloom",  { health = 64, radius = 24, drops = 6, score = 2500 })

-- Combine ready-made attacks into a looping sequence. "every" is in seconds.
barrage("sunwheel", {
    { style = "spiral", repeats = 20, turn = 11, count = 6 },
    { style = "burst", repeats = 3, every = 0.4, count = 7, spread = 70 },
    { style = "spiral", repeats = 20, turn = -11, count = 6, sprite = "pearl" }
})
barrage("tide", {
    { style = "curtain", x = -270, count = 11, every = 0.5, gravity_x = 28 },
    { style = "curtain", x = -246, count = 11, every = 0.5, gravity_x = -28 },
    { style = "lanterns", repeats = 3, every = 0.52, speed = 168 }
})
barrage("mirror", {
    { style = "petals", x = -144, curve = -25, repeats = 1, every = 0 },
    { style = "petals", x = 144, curve = 25, repeats = 1, sprite = "blue_orb", every = 0.6 },
    { style = "burst", count = 9, spread = 110, every = 0.75 }
})
barrage("eclipse", {
    { style = "boxes", count = 7, repeats = 4, turn = 22, every = 0.48 },
    { style = "drizzle", count = 4, repeats = 8, every = 0.18 },
    { style = "spiral", count = 9, repeats = 24, turn = -7, speed = 175, sprite = "pearl" },
    { style = "stream", count = 3, spread = 30, repeats = 6, every = 0.2 }
})

-- 1. First light. Clear a wave before the next group enters.
level {
    title = "Lotus Gate", subtitle = "The key of brass",
    steps = {
        { say = "Four locks on the sunrise. Who closed them?", speaker = "Fern" },
        { row = "mote", attack = "burst", count = 4, every = 0.6 },
        { clear = true },
        { row = "mote", formation = "v", count = 5, attack = "stream", every = 0.35 },
        { clear = true },
        { wave = "bloom", attack = "lanterns", hold = seconds(5), after = 1.5 },
        { row = "mote", attack = "burst", count = 3, every = 0.7 },
        { clear = true },
        { row = "darter", attack = "burst", formation = "cross", count = 4, every = 0.65 },
        { clear = true },
        { say = "I locked the gate. The river was climbing the stairs.", speaker = "Lark" },
        { say = "Then lend me the key. I can swim.", speaker = "Fern" },
        { music = "art/duel.ogg" },
        { boss = "Lark", phases = {
            { attack = "spiral", health = 360, sway = 96, seconds = 18 },
            { name = "Brass Sunwheel", pattern = "sunwheel", health = 620, no_bomb = true, seconds = 24 }
        } },
        { say = "Follow the stairs down. If you see the sky, turn around.", speaker = "Lark" }
    }
}

-- 2. Stagger the waves. Rill appears twice, first as a short encounter.
level {
    title = "Mirror Canal", subtitle = "The key of glass",
    steps = {
        { row = "darter", formation = "arc", count = 5, attack = "burst", every = 0.55 },
        { clear = true },
        { wave = "bloom", x = "left", attack = "curtain", after = 1 },
        { wave = "bloom", x = "right", attack = "curtain", after = 1 },
        { clear = true },
        { boss = "Rill", pattern = "tide", health = 280, seconds = 12 },
        { say = "The sky is under my feet. Which way is down?", speaker = "Fern" },
        { row = "mote", formation = "cross", count = 7, attack = "stream", every = 0.4 },
        { clear = true },
        { wave = "bloom", pattern = "mirror", hold = seconds(6), after = 2 },
        { row = "darter", count = 3, attack = "burst", every = 0.8 },
        { clear = true },
        { say = "Stand still. Only your reflection can cross.", speaker = "Rill" },
        { music = "art/duel.ogg" },
        { boss = "Rill", phases = {
            { attack = "lanterns", health = 460, wander = seconds(2), seconds = 18 },
            { name = "River in Reverse", pattern = "tide", health = 650, sway = 90, seconds = 24 },
            { name = "Silver Rain", attack = "drizzle", survival = true, seconds = 12 }
        } }
    }
}

-- 3. Use a preset table to override only the fields that change.
level {
    title = "Orchid Court", subtitle = "The key of silk",
    steps = {
        { say = "My reflection made it here before me.", speaker = "Fern" },
        { row = "mote", formation = "arc", count = 6, attack = { style = "burst", count = 3 }, every = 0.48 },
        { clear = true },
        { wave = "bloom", x = "left", attack = "boxes", hold = seconds(4), after = 1.4 },
        { wave = "bloom", x = "right", attack = "lanterns", hold = seconds(4) },
        { clear = true },
        { row = "darter", formation = "cross", count = 6, attack = "burst", every = 0.58 },
        { clear = true },
        { wave = "bloom", pattern = "sunwheel", hold = seconds(7), after = 2 },
        { row = "mote", count = 4, attack = "stream", every = 0.6 },
        { clear = true },
        { say = "She took my key. She wore your face.", speaker = "Iris" },
        { music = "art/duel.ogg" },
        { boss = "Iris", phases = {
            { attack = { style = "petals", turn = -11 }, health = 420, sway = 105, seconds = 16 },
            { name = "Twin Orchids", pattern = "mirror", health = 680, wander = seconds(2), seconds = 24 },
            { name = "Silk Loom", attack = { style = "boxes", count = 8, turn = -14 },
              health = 750, no_bomb = true, seconds = 26 }
        } },
        { say = "I can weave another. Catch her before the last bell.", speaker = "Iris" }
    }
}

-- 4. A returning guardian and a four-phase finale.
level {
    title = "Star Clock", subtitle = "The key of dawn",
    steps = {
        { row = "darter", formation = "v", count = 5, attack = "burst", every = 0.32 },
        { clear = true },
        { wave = "bloom", attack = "drizzle", hold = seconds(6), after = 1.6 },
        { row = "mote", count = 5, formation = "cross", attack = "stream", every = 0.48 },
        { clear = true },
        { boss = "Lark", pattern = "sunwheel", health = 390, sway = 128, seconds = 16 },
        { wave = "bloom", x = "left", attack = "spiral", after = 1 },
        { wave = "bloom", x = "right", attack = { style = "spiral", turn = -10 }, after = 1 },
        { clear = true },
        { row = "darter", count = 4, attack = "lanterns", every = 0.8 },
        { clear = true },
        { say = "If you open the last lock, I disappear.", speaker = "Vesper" },
        { say = "Only until tonight. I'll be here when the moon comes back.", speaker = "Fern" },
        { music = "art/duel.ogg" },
        { boss = "Vesper", radius = 36, phases = {
            { pattern = "mirror", health = 520, sway = 120, seconds = 18 },
            { name = "Borrowed Sky", pattern = "tide", health = 680, wander = seconds(2), seconds = 22 },
            { name = "Midnight Chimes", pattern = "eclipse", survival = true, seconds = 15 },
            { name = "The Fourth Key", pattern = "eclipse", health = 960, sway = 135,
              no_bomb = true, bonus = 200000, seconds = 36 }
        } },
        { say = "Promise?", speaker = "Vesper" },
        { say = "Every night.", speaker = "Fern" },
        { say = "The locks open. Somewhere below, a second sun rises.   THE END" }
    }
}
