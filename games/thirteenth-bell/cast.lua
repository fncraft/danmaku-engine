local function actor(name, image, side, speed)
    local opts = { portrait = "cast/" .. image .. ".png", side = side, speed = speed }
    return function(words) say(name, words, opts) end
end
return {
    suzu = actor("Suzu", "suzu", "left", 40),
    beni = actor("Beni", "beni", "right", 60),
    mio = actor("Mio", "mio", "right", 30),
    yura = actor("Yura", "yura", "right", 24)
}
