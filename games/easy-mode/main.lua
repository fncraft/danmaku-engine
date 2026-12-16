-- Easy Mode: a complete game written with the short forms. Nothing here
-- gives a pixel rectangle, a portrait path or an angle. Every shortcut has a
-- longer form for full control; see docs/lua/README.md.
game { title = "Easy Mode", subtitle = "Everything sets itself up", hero = "Suzu" }

-- Pictures are measured for you.
background("title", "title.png")
animation("enemy.moth", "moth.png", { frames = 3, rows = 3 })

-- Health and size have defaults. Only the attack is needed.
enemy("moth", { pattern = "spin" })

pattern("spin", function()
    spiral { count = 6 }
end)

pattern("pop", function()
    ring {}
    fan { aimed = true, sprite = "pearl" }
end)

pattern("bloom", function()
    spiral { count = 8, turn = -9, speed = 130, sprite = "blue_orb" }
end)

stage("Dusk", { background = "sky.png", subtitle = "A quiet evening" }, function()
    -- Suzu's portrait is portraits/suzu.png and Mio's is mio.png. Suzu is
    -- the hero, so she stands on the left and Mio on the right.
    say("Suzu", "The moths are early tonight.")
    say("Mio", "They followed the lamps up from the river.", { speed = 24 })
    say("Suzu", "Then let's light the way back.")

    row("moth", { count = 5 })
    wait(2)
    wave("moth", { x = "left", pattern = "pop" })
    wave("moth", { x = "right", pattern = "pop" })
    wait_clear()

    say("Mio", "You chased off every one of them.")
    boss { name = "Mio", pattern = "bloom", sway = 80 }
    say("Mio", "All right. The lamps are yours.")
end)
