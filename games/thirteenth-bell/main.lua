-- The Thirteenth Bell
game { theme = "music/river.ogg", hero = "Suzu", title = "The Thirteenth Bell", subtitle = "A borrowed minute at the end of autumn" }
player {
    lives = 6, bombs = 3, speed = 365, focus_speed = 148, hitbox = 4,
    shot_interval = 6, protection = 270, graze_points = 100, bomb_ticks = 180
}

-- Two outer tines and a straight central note.
for i = -1, 1 do
    weapon { x = i * 14, angle = i * 12, focus_x = i * 7,
             focus_angle = i * 2, speed = 1540, radius = 7 }
end
on("graze", { every = 35, bombs = 1, points = 13000 })
on("graze", { every = 130, lives = 1 })
on("bomb", { every = 3, shield = 240 })

require("sprites")
require("patterns")
require("stages.pass")
require("stages.river")
require("stages.tower")
