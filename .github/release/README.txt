danmaku
=======

Make and play bullet-hell games written in Lua. Nothing else needs to be
installed.

Start
-----

Windows: double-click danmaku.exe.
macOS:   double-click danmaku. The first time, macOS may refuse to open it
         because it was downloaded. Open System Settings > Privacy &
         Security and choose "Open Anyway", or run this once in Terminal
         from this folder:

             xattr -dr com.apple.quarantine .

A menu opens in a terminal window:

  Make a new game folder    a starter game you can edit
  Run a game                Easy Mode and The Thirteenth Bell are included
  Check a game for mistakes
  Try the Starfall demo

Playing
-------

Arrows move, Shift slows down and shows your hitbox, Z shoots and advances
dialogue, X uses a bomb, Esc pauses. While a game is open, save its Lua
files and press R to reload them.

Making games
------------

docs/lua/README.md walks through a first stage. docs/lua/reference.md lists
every function. games/easy-mode/main.lua is a complete game written with
the shortcuts.

Commands
--------

The menu runs these, which you can also type in a terminal:

  danmaku new <folder>
  danmaku run <folder> [--play]
  danmaku check <folder>
  danmaku demo

Turning a game into its own app (danmaku build) needs Rust and the engine's
source code, so it is not part of this download.
