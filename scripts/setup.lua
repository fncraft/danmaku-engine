-- Edit this file, save and press R. All waits are in seconds.
game { title = "Night Shift", subtitle = "A runway full of stars" }
player {
    lives = 4, bombs = 2, speed = 360, focus_speed = 145, hitbox = 4,
    shot_interval = 6, graze_points = 75, bomb_ticks = 150
}

-- Draw the player's volley. Each emitter can change position and angle
-- when the player holds focus.
for i = -1, 1 do
    weapon { x = i * 14, angle = i * 12, focus_x = i * 8, focus_angle = i * 2 }
end

on("graze", { every = 20, bombs = 1, points = 1000 })
on("miss", { shield = 300 })
enemy("lantern", { health = 22, radius = 16, score = 750, drops = 2, pattern = "echo" })

pattern("pinwheel", function()
    for i = 0, 29 do
        ring { count = 6, speed = 155, angle = i * 12, sprite = "blue_orb" }
        wait(0.1)
    end
end)

pattern("echo", function()
    fan { count = 5, speed = 210, spread = 48, aimed = true, sprite = "pearl" }
    wait(0.6)
    ring { count = 16, speed = 145, curve = 22, sprite = "star" }
    wait(0.8)
end)

-- Optional compact HUD. Uncomment and change just the settings you want.
-- ui { sides = false, numbers = true, accent = "#80eaff" }

-- Try with --difficulty easy, or add default = true inside the braces.
-- difficulty("easy", {
--     lives = 6, bombs = 4, auto_bomb = true, auto_fire = true,
--     bullet_speed = 80, density = 75, boss_health = 85
-- })
