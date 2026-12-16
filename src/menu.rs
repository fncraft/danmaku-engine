//! Cover art and navigation for campaigns with a stage-zero background.
use crate::{
    CYAN, DIM, Difficulty, GOLD, INK, KeyCode, KeyboardState, MenuInput, Screen, Shape,
    SpriteInstance, Starfall, Ui, rgba, story::Story,
};

#[cfg(not(target_arch = "wasm32"))]
const ITEMS: &[&str] = &["Start Story", "Stage Select", "How to Play", "Quit"];
#[cfg(target_arch = "wasm32")]
const ITEMS: &[&str] = &["Start Story", "Stage Select", "How to Play"];

impl Screen {
    pub fn in_menu(self) -> bool {
        matches!(
            self,
            Self::Title { .. } | Self::Chapters { .. } | Self::Controls
        )
    }
}

impl Starfall {
    pub fn has_cover(&self) -> bool {
        self.story.as_ref().is_some_and(Story::has_cover)
    }

    pub fn cover_input(&mut self, keys: &mut KeyboardState, quit: &mut bool) {
        let (mut cursor, len) = match self.screen {
            Screen::Title { cursor } => (cursor, ITEMS.len()),
            Screen::Chapters { cursor } => {
                (cursor, self.story.as_ref().unwrap().campaign.stages.len())
            }
            Screen::Controls => (0, 1),
            _ => return,
        };
        if !matches!(self.screen, Screen::Controls) {
            for (key, step) in [(KeyCode::ArrowLeft, 3), (KeyCode::ArrowRight, 1)] {
                if keys.was_pressed(key) {
                    self.difficulty =
                        Difficulty::ALL[(self.difficulty.index() as usize + step) % 4];
                }
            }
        }
        let action = MenuInput::read(keys, &mut cursor, len);
        keys.end_sample();
        self.choose(cursor, action, quit);
    }

    pub(super) fn choose(&mut self, cursor: usize, action: MenuInput, quit: &mut bool) {
        use MenuInput::{Back, Confirm};
        match self.screen {
            Screen::Title { .. } => match (action, cursor) {
                (Confirm, 0) => self.start_from(0),
                (Confirm, 1) => self.screen = Screen::Chapters { cursor: 0 },
                (Confirm, 2) => self.screen = Screen::Controls,
                (Confirm, 3) | (Back, _) if !cfg!(target_arch = "wasm32") => *quit = true,
                _ => self.screen = Screen::Title { cursor },
            },
            Screen::Chapters { .. } => match action {
                Back => self.screen = Screen::Title { cursor: 1 },
                Confirm => self.start_from(cursor),
                _ => self.screen = Screen::Chapters { cursor },
            },
            Screen::Controls if matches!(action, Back | Confirm) => {
                self.screen = Screen::Title { cursor: 2 }
            }
            _ => {}
        }
    }
}

impl Story {
    pub fn has_cover(&self) -> bool {
        self.campaign.backgrounds.contains_key(&0)
    }

    pub fn cover(&self, ui: &mut Ui, screen: Screen, time: f32, difficulty: Difficulty) {
        // Keep the text readable against arbitrary key art. Leave the right side clear.
        for i in 0..72 {
            ui.rect(
                i as f32 * 10.,
                0.,
                10.,
                720.,
                rgba(5, 6, 26, ((72 - i) * 2) as u8),
            );
        }
        for i in 0..36 {
            let f = i as f32;
            let x = 485. + (f * 139. + 21. * (time * 0.4 + f).sin()).rem_euclid(790.);
            let y = (f * 197. - time * (12. + f % 8.)).rem_euclid(720.);
            let r = 1.8 + (time * 1.6 + f).sin();
            ui.out.push(SpriteInstance::new(
                [x, y],
                [r, 2. * r],
                time * 0.5,
                Shape::Diamond,
                rgba(255, 230, 149, 185),
            ));
        }
        let left = 76.;
        let label = match screen {
            Screen::Chapters { .. } => "Stage Select",
            Screen::Controls => "How to Play",
            _ => &self.title,
        };
        let (first, last) = label.rsplit_once(' ').unwrap_or(("", label));
        let fit = |s: &str, scale: f32| scale.min(76. / s.chars().count().max(1) as f32);
        ui.text(first, left, 79., fit(first, 5.25), INK);
        ui.text(last, left, 133., fit(last, 10.), GOLD);
        let sub = match screen {
            Screen::Chapters { .. } => "Begin a fresh run from this stage",
            Screen::Controls => "Keyboard controls",
            _ => &self.subtitle,
        };
        ui.text(sub, left, 261., fit(sub, 1.9), CYAN);
        ui.rect(left, 307., 402., 1., rgba(219, 180, 118, 175));
        ui.out.push(SpriteInstance::new(
            [482., 307.],
            [5.; 2],
            0.,
            Shape::Diamond,
            GOLD,
        ));
        let row = |ui: &mut Ui, i: usize, selected: bool, text: &str| {
            let y = 345. + i as f32 * 59.;
            if selected {
                ui.rect(left - 9., y - 8., 372., 47., rgba(23, 43, 67, 211));
                ui.rect(left - 9., y - 8., 3., 47., GOLD);
                let x = left + 15. + (time * 4.).sin() * 3.;
                if let Some(frame) = self.sprites.pickup {
                    ui.out.push(SpriteInstance::image(
                        [x, y + 15.],
                        [13.; 2],
                        frame,
                        u32::MAX,
                    ));
                } else {
                    ui.text(">", x, y, 3., GOLD);
                }
            }
            ui.text(
                text,
                left + 42.,
                y,
                fit(text, 3.).min(51. / text.chars().count().max(1) as f32),
                if selected { GOLD } else { INK },
            );
        };
        match screen {
            Screen::Title { cursor } => {
                for (i, key) in ITEMS.iter().enumerate() {
                    row(ui, i, cursor == i, key);
                }
            }
            Screen::Chapters { cursor } => {
                let start = cursor.saturating_sub(3);
                for (i, stage) in self.campaign.stages.iter().enumerate().skip(start).take(4) {
                    row(
                        ui,
                        i - start,
                        cursor == i,
                        &format!("{:02}  {}", i + 1, stage.title),
                    );
                }
            }
            Screen::Controls => {
                for (i, (key, desc)) in [
                    ("Arrows", "Move"),
                    ("Shift", "Focus and show hitbox"),
                    ("Z", "Shoot / advance text"),
                    ("X", "Use bomb"),
                    ("Esc", "Pause"),
                    ("R", "Restart and reload"),
                ]
                .into_iter()
                .enumerate()
                {
                    let y = 340. + i as f32 * 41.;
                    ui.text(key, left, y, 2.1, GOLD);
                    ui.text(desc, left + 112., y, 2.1, INK);
                }
            }
            _ => {}
        }
        if !matches!(screen, Screen::Controls) {
            ui.text(
                &format!("Difficulty   < {difficulty:?} >"),
                left,
                595.,
                2.2,
                CYAN,
            );
        }
        let hint = if matches!(screen, Screen::Title { .. }) {
            "Up/Down  Move   Left/Right  Level   Z  Select"
        } else {
            "Z / Enter  Select     Esc  Back"
        };
        ui.text(hint, left, 646., 1.7, DIM);
    }
}
