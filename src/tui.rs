//! The terminal launcher shown when `danmaku` starts without arguments.
//!
//! Every action runs this same executable again with ordinary command-line
//! arguments (`run`, `check`, `new`, `build`, `demo`) and waits for it. Each
//! game therefore gets a fresh window and process, and the menu comes back
//! when it closes.

use anyhow::{Context, Result};
use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    execute, queue,
    style::{Attribute, Color, Print, SetAttribute, SetForegroundColor},
    terminal::{self, ClearType},
};
use std::{
    io::{IsTerminal, Write, stdout},
    path::{Path, PathBuf},
    process::Command,
};

/// Show the launcher when a person is at a terminal. Returns false when
/// the caller should start the demo instead, such as when output is piped.
pub fn launch() -> Result<bool> {
    if !std::io::stdin().is_terminal() || !stdout().is_terminal() {
        return Ok(false);
    }
    Launcher::new()?.run()?;
    Ok(true)
}

const GOLD: Color = Color::Rgb {
    r: 255,
    g: 214,
    b: 120,
};
const ROSE: Color = Color::Rgb {
    r: 255,
    g: 120,
    b: 160,
};
const CYAN: Color = Color::Rgb {
    r: 110,
    g: 220,
    b: 255,
};
const DIM: Color = Color::Rgb {
    r: 150,
    g: 145,
    b: 190,
};

/// A game folder found near the working directory.
struct Found {
    title: String,
    path: PathBuf,
}

enum Choice<T> {
    Pick(T),
    Back,
}

struct Launcher {
    exe: PathBuf,
    /// Building needs the engine checkout this executable came from.
    can_build: bool,
    /// The last result, shown under the menu.
    status: Option<(bool, String)>,
}

impl Launcher {
    fn new() -> Result<Self> {
        Ok(Self {
            exe: std::env::current_exe().context("finding the danmaku executable")?,
            can_build: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("Cargo.toml")
                .is_file(),
            status: None,
        })
    }

    fn run(&mut self) -> Result<()> {
        let _screen = Screen::enter()?;
        loop {
            let mut items = vec![
                "Make a new game folder",
                "Run a game",
                "Check a game for mistakes",
            ];
            if self.can_build {
                items.push("Build a game to share");
            }
            items.extend(["Try the Starfall demo", "Quit"]);
            let picked = match self.menu("What would you like to do?", &items, 0)? {
                Choice::Pick(i) => items[i],
                Choice::Back => return Ok(()),
            };
            match picked {
                "Run a game" => {
                    if let Some(game) = self.pick_game("Run which game?")? {
                        self.spawn(&["run".as_ref(), game.as_os_str()], false)?;
                    }
                }
                "Try the Starfall demo" => {
                    self.spawn(&["demo".as_ref()], false)?;
                }
                "Make a new game folder" => self.new_game()?,
                "Check a game for mistakes" => {
                    if let Some(game) = self.pick_game("Check which game?")? {
                        self.spawn(&["check".as_ref(), game.as_os_str()], true)?;
                    }
                }
                "Build a game to share" => self.build()?,
                _ => return Ok(()),
            }
        }
    }

    fn new_game(&mut self) -> Result<()> {
        let Some(name) = self.prompt(
            "Name the new game's folder",
            "It is created in the current folder with a starter game you can edit.",
        )?
        else {
            return Ok(());
        };
        let starters = [
            "Night Shift - custom patterns and portraits",
            "Moon Garden - four stages, sprites and music",
        ];
        let mut args = vec!["new".as_ref(), name.as_ref()];
        match self.menu("Choose a starter game", &starters, 0)? {
            Choice::Back => return Ok(()),
            Choice::Pick(1) => args.push("--simple".as_ref()),
            _ => {}
        }
        if self.spawn(&args, true)? {
            let items = ["Run it now", "Back to the menu"];
            if let Choice::Pick(0) = self.menu(&format!("Created {name}"), &items, 0)? {
                self.spawn(&["run".as_ref(), name.as_ref()], false)?;
            }
        }
        Ok(())
    }

    fn build(&mut self) -> Result<()> {
        let Some(game) = self.pick_game("Build which game?")? else {
            return Ok(());
        };
        let items = [
            "This computer (an app you can send to others)",
            "A web browser (WebAssembly)",
        ];
        let wasm = match self.menu("Build it for", &items, 0)? {
            Choice::Pick(i) => i == 1,
            Choice::Back => return Ok(()),
        };
        let mut args = vec!["build".as_ref(), game.as_os_str()];
        if wasm {
            args.push("--wasm".as_ref());
        }
        self.spawn(&args, true)?;
        Ok(())
    }

    /// Choose a game folder found nearby, or type a path.
    fn pick_game(&mut self, heading: &str) -> Result<Option<PathBuf>> {
        let here = std::env::current_dir()?;
        let mut found = find_games(&here);
        // Games shipped beside the executable, for a double-clicked release
        // whose terminal starts in the home folder.
        if let Some(dir) = self.exe.parent().and_then(|d| d.canonicalize().ok())
            && here.canonicalize().ok().as_deref() != Some(dir.as_path())
        {
            for game in find_games(&dir) {
                let path = dir.join(&game.path);
                let known = found
                    .iter()
                    .any(|f| here.join(&f.path).canonicalize().ok() == path.canonicalize().ok());
                if !known {
                    found.push(Found { path, ..game });
                }
            }
        }
        let mut items: Vec<String> = found
            .iter()
            .map(|g| format!("{}  ({})", g.title, g.path.display()))
            .collect();
        items.push("Type a folder…".into());
        let names: Vec<&str> = items.iter().map(String::as_str).collect();
        match self.menu(heading, &names, 0)? {
            Choice::Pick(i) if i < found.len() => Ok(Some(found[i].path.clone())),
            Choice::Pick(_) => Ok(self
                .prompt(
                    "Folder with a main.lua, or the path of a .lua file",
                    "Paths are relative to the current folder.",
                )?
                .map(PathBuf::from)),
            Choice::Back => Ok(None),
        }
    }

    /// Run this executable with `args` outside the menu screen. Output stays
    /// visible; when `pause` is set, or the command fails, wait for a key so
    /// it can be read.
    fn spawn(&mut self, args: &[&std::ffi::OsStr], pause: bool) -> Result<bool> {
        Screen::leave()?;
        let shown: Vec<_> = args.iter().map(|a| a.to_string_lossy()).collect();
        println!("\n> danmaku {}\n", shown.join(" "));
        let status = Command::new(&self.exe).args(args).status();
        let ok = matches!(&status, Ok(s) if s.success());
        let summary = match &status {
            Ok(_) if ok => format!("Finished: danmaku {}", shown.join(" ")),
            Ok(s) => format!("Failed ({s}): danmaku {}", shown.join(" ")),
            Err(e) => format!("Could not start danmaku: {e}"),
        };
        if pause || !ok {
            println!("\n{summary}\nPress any key to return to the menu.");
            terminal::enable_raw_mode()?;
            wait_key()?;
            terminal::disable_raw_mode()?;
        }
        self.status = Some((ok, summary));
        Screen::reenter()?;
        Ok(ok)
    }

    /// An arrow-key menu. Esc goes back.
    fn menu(&mut self, heading: &str, items: &[&str], start: usize) -> Result<Choice<usize>> {
        let mut cursor = start.min(items.len().saturating_sub(1));
        loop {
            let mut out = stdout();
            self.frame(&mut out, heading)?;
            for (i, item) in items.iter().enumerate() {
                queue!(out, cursor::MoveTo(4, 6 + i as u16))?;
                if i == cursor {
                    queue!(
                        out,
                        SetForegroundColor(GOLD),
                        SetAttribute(Attribute::Bold),
                        Print(format!("> {item}")),
                        SetAttribute(Attribute::Reset)
                    )?;
                } else {
                    queue!(
                        out,
                        SetForegroundColor(Color::Reset),
                        Print(format!("  {item}"))
                    )?;
                }
            }
            self.footer(
                &mut out,
                8 + items.len() as u16,
                "Up/Down choose · Enter select · Esc back",
            )?;
            out.flush()?;
            match wait_key()? {
                KeyCode::Up | KeyCode::Char('k') => {
                    cursor = cursor.checked_sub(1).unwrap_or(items.len() - 1)
                }
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                    cursor = (cursor + 1) % items.len()
                }
                KeyCode::Home => cursor = 0,
                KeyCode::End => cursor = items.len() - 1,
                KeyCode::Enter | KeyCode::Char(' ') => return Ok(Choice::Pick(cursor)),
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Backspace => {
                    return Ok(Choice::Back);
                }
                KeyCode::Char(c) if c.is_ascii_digit() => {
                    let n = c.to_digit(10).unwrap() as usize;
                    if (1..=items.len()).contains(&n) {
                        return Ok(Choice::Pick(n - 1));
                    }
                }
                _ => {}
            }
        }
    }

    /// A one-line text field. Esc cancels; an empty answer counts as cancel.
    fn prompt(&mut self, heading: &str, hint: &str) -> Result<Option<String>> {
        let mut text = String::new();
        loop {
            let mut out = stdout();
            self.frame(&mut out, heading)?;
            queue!(
                out,
                cursor::MoveTo(4, 6),
                SetForegroundColor(GOLD),
                Print("> "),
                SetForegroundColor(Color::Reset),
                Print(&text),
                Print("_"),
                cursor::MoveTo(4, 8),
                SetForegroundColor(DIM),
                Print(hint),
            )?;
            self.footer(&mut out, 10, "Enter confirm · Esc cancel")?;
            out.flush()?;
            match wait_key()? {
                KeyCode::Enter => {
                    let answer = text.trim().to_owned();
                    return Ok((!answer.is_empty()).then_some(answer));
                }
                KeyCode::Esc => return Ok(None),
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Char(c) if text.len() < 400 => text.push(c),
                _ => {}
            }
        }
    }

    fn frame(&self, out: &mut impl Write, heading: &str) -> Result<()> {
        queue!(
            out,
            terminal::Clear(ClearType::All),
            cursor::MoveTo(2, 1),
            SetForegroundColor(ROSE),
            SetAttribute(Attribute::Bold),
            Print("✦ danmaku"),
            SetAttribute(Attribute::Reset),
            SetForegroundColor(DIM),
            Print(format!("  {}", env!("CARGO_PKG_VERSION"))),
            cursor::MoveTo(2, 4),
            SetForegroundColor(CYAN),
            Print(heading),
            SetForegroundColor(Color::Reset),
        )?;
        Ok(())
    }

    fn footer(&self, out: &mut impl Write, row: u16, keys: &str) -> Result<()> {
        if let Some((ok, message)) = &self.status {
            queue!(
                out,
                cursor::MoveTo(2, row),
                SetForegroundColor(if *ok { CYAN } else { ROSE }),
                Print(message),
            )?;
        }
        queue!(
            out,
            cursor::MoveTo(2, row + 2),
            SetForegroundColor(DIM),
            Print(keys),
            SetForegroundColor(Color::Reset),
        )?;
        Ok(())
    }
}

/// Wait for a key press. Ctrl+C leaves like Esc does.
fn wait_key() -> Result<KeyCode> {
    loop {
        if let Event::Key(KeyEvent {
            code,
            kind: KeyEventKind::Press,
            modifiers,
            ..
        }) = event::read()?
        {
            if modifiers.contains(KeyModifiers::CONTROL) && code == KeyCode::Char('c') {
                return Ok(KeyCode::Esc);
            }
            return Ok(code);
        }
    }
}

/// The alternate screen in raw mode, restored on drop, even after an error.
struct Screen;

impl Screen {
    fn enter() -> Result<Self> {
        Self::reenter()?;
        Ok(Self)
    }

    fn reenter() -> Result<()> {
        terminal::enable_raw_mode()?;
        execute!(stdout(), terminal::EnterAlternateScreen, cursor::Hide)?;
        Ok(())
    }

    fn leave() -> Result<()> {
        execute!(stdout(), cursor::Show, terminal::LeaveAlternateScreen)?;
        terminal::disable_raw_mode()?;
        Ok(())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = Self::leave();
    }
}

/// Folders holding a main.lua: the current folder, its subfolders and the
/// subfolders of `games/`, sorted by path.
fn find_games(root: &Path) -> Vec<Found> {
    let mut dirs = vec![root.to_owned()];
    for parent in [root.to_owned(), root.join("games")] {
        if let Ok(entries) = std::fs::read_dir(&parent) {
            dirs.extend(entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        }
    }
    let mut found: Vec<Found> = dirs
        .into_iter()
        .filter(|dir| dir.join("main.lua").is_file())
        .map(|dir| {
            let path = dir.strip_prefix(root).map_or(dir.clone(), Path::to_owned);
            let path = if path.as_os_str().is_empty() {
                PathBuf::from(".")
            } else {
                path
            };
            let title = std::fs::read_to_string(dir.join("main.lua"))
                .ok()
                .and_then(|src| title_of(&src))
                .unwrap_or_else(|| {
                    dir.file_name()
                        .map_or("game".into(), |n| n.to_string_lossy().into_owned())
                });
            Found { title, path }
        })
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found.dedup_by(|a, b| a.path == b.path);
    found
}

/// The title from `game { title = "..." }`, read without running Lua.
fn title_of(source: &str) -> Option<String> {
    let start = source.find("game")?;
    let rest = &source[start..];
    let rest = &rest[rest.find("title")?..];
    let rest = rest[5..].trim_start().strip_prefix('=')?.trim_start();
    let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let body = &rest[1..];
    Some(body[..body.find(quote)?].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_game_titles_without_lua() {
        assert_eq!(
            title_of("-- hi\ngame { title = \"Night Shift\", subtitle = 'x' }").as_deref(),
            Some("Night Shift")
        );
        assert_eq!(title_of("game{title='A'}").as_deref(), Some("A"));
        assert_eq!(title_of("stage('x', function() end)"), None);
    }

    #[test]
    fn finds_games_in_the_repository() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let found = find_games(root);
        let titles: Vec<_> = found.iter().map(|g| g.title.as_str()).collect();
        assert!(titles.contains(&"The Thirteenth Bell"), "{titles:?}");
        assert!(titles.contains(&"Easy Mode"), "{titles:?}");
    }
}
