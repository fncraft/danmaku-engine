-- Source rectangles in pixels. The last number is the pixel-art grid size.
local function frame(file, role, x, y, w, h, pixels)
    sprite(role, { file = file, x = x, y = y, w = w, h = h, pixels = pixels })
end

-- A separate pose per frame. Keep the centre of each dress on its hitbox.
local function strip(name, image, pixels, ticks, y, height, width, centres)
    local frames = {}
    for i, cx in ipairs(centres) do
        frames[i] = { file = image, x = cx - width / 2, y = y, w = width, h = height, pixels = pixels }
    end
    animation(name, ticks, frames)
end
strip("player",    "motion.png", 48, 10,   0, 292, 274, {166,476,793,1105})
strip("boss.Beni", "motion.png", 64, 16, 304, 302, 266, {166,475,791,1104})
strip("boss.Mio",  "motion.png", 64, 21, 621, 304, 264, {167,479,793,1107})
strip("boss.Yura", "motion.png", 64, 17, 933, 321, 308, {160,475,789,1099})

-- Return through the middle wing position on the upstroke.
local wings = {218,627,1033,627}
strip("enemy.leaf", "flutter.png", 36,  8,  60, 300, 372, wings)
strip("enemy.ink",  "flutter.png", 40, 14, 441, 360, 372, wings)
strip("enemy.cog",  "flutter.png", 44, 10, 880, 300, 390, wings)

frame("objects.png", "star",       80, 490, 280, 278, 18)
frame("objects.png", "blue_orb",  503, 505, 246, 248, 18)
frame("objects.png", "pearl",     906, 506, 249, 246, 18)
frame("objects.png", "shot",      170, 865, 100, 342, 32)
frame("objects.png", "pickup",    510, 905, 229, 257, 16)
frame("objects.png", "focus",     900, 905, 264, 260, 18)


background { stage = 0, file = "title.png" }
for i = 1, 3 do
    background { stage = i, file = "scenery.png", column = i, columns = 3 }
end
