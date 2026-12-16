//! Optional side panels for campaigns with a named protagonist.
use crate::{
    CYAN, DIM, GOLD, INK, ROSE, Shape, SpriteInstance, Ui, rgba, rules::Game, story::Story,
};
use std::f32::consts::TAU;

fn dial(ui: &mut Ui, x: f32, y: f32, r: f32, turn: f32) {
    for i in 0..60 {
        let a = TAU * i as f32 / 60.0 + turn;
        let major = i % 5 == 0;
        ui.out.push(SpriteInstance::new(
            [x + a.sin() * r, y - a.cos() * r],
            if major { [2., 8.] } else { [1., 3.] },
            a,
            Shape::Rect,
            if major {
                GOLD
            } else {
                rgba(167, 142, 201, 155)
            },
        ));
    }
}

impl Story {
    pub fn card(
        &self,
        ui: &mut Ui,
        name: &str,
        [x, bottom]: [f32; 2],
        size: f32,
        accent: u32,
        active: bool,
    ) {
        let Some(key) = self.cast.get(name) else {
            return;
        };
        let Ok(frame) = self.atlas.frame(key) else {
            return;
        };
        let tint = if active {
            u32::MAX
        } else {
            rgba(145, 145, 185, 175)
        };
        let half = size * 0.5;
        ui.out.push(SpriteInstance::image(
            [x, bottom - half],
            [half; 2],
            frame.index,
            tint,
        ));
        ui.rect(x - half, bottom, size, 2., accent);
        ui.text_centered(name, x, bottom + 16., 3., if active { accent } else { DIM });
    }

    pub fn show_sides(&self) -> bool {
        self.campaign.ui.sides.unwrap_or(self.hero.is_some())
    }

    pub fn draw_wings(&self, ui: &mut Ui, game: &Game, time: f32) {
        let hero = self.hero.as_deref().unwrap_or("Player");
        let Some(stage) = &game.stage else { return };
        let line = game.dialogue.as_ref().map(|s| s.line());
        let right = line
            .filter(|l| l.right)
            .map(|l| l.speaker.as_str())
            .or_else(|| game.boss.as_ref().map(|b| b.def.name.as_str()));
        for (x, sign) in [(185., 1.), (1095., -1.)] {
            ui.rect(x - 185., 0., 370., 720., rgba(16, 12, 35, 255));
            for i in 0..38 {
                let p = (i * 97 % 341) as f32;
                let q = ((i * 179) as f32 + time * (3. + (i % 5) as f32)) % 720.;
                ui.out.push(SpriteInstance::new(
                    [x + p - 170., q],
                    [2.; 2],
                    0.,
                    Shape::Diamond,
                    rgba(168, 162, 232, 105),
                ));
            }
            ui.rect(x + sign * 181., 0., 2., 720., rgba(196, 156, 100, 180));
            ui.rect(x + sign * 175., 0., 1., 720., rgba(196, 156, 100, 90));
            dial(ui, x, 370., 148., time * 0.04 * sign);
        }
        ui.text_centered(&self.title, 185., 58., 2.4, GOLD);
        ui.text_centered("P L A Y E R", 185., 115., 1.7, CYAN);
        if self.campaign.ui.portraits {
            self.card(
                ui,
                hero,
                [185., 506.],
                280.,
                CYAN,
                line.is_none_or(|l| !l.right),
            );
        }
        ui.text_centered(
            &format!("S T A G E   0{}", game.stage_index + 1),
            1095.,
            58.,
            2.2,
            GOLD,
        );
        ui.text_centered(&stage.title, 1095., 111., 2.8, INK);
        if self.campaign.ui.portraits
            && let Some(name) = right
        {
            self.card(ui, name, [1095., 506.], 280., ROSE, true);
        } else {
            dial(ui, 1095., 370., 112., -time * 0.08);
            for (len, speed) in [(84., 0.6), (59., 0.05)] {
                let a = time * speed;
                ui.out.push(SpriteInstance::new(
                    [1095. + len * 0.5 * a.sin(), 370. - len * 0.5 * a.cos()],
                    [2., len * 0.5],
                    a,
                    Shape::Rect,
                    GOLD,
                ));
            }
            ui.out.push(SpriteInstance::new(
                [1095., 370.],
                [9.; 2],
                0.,
                Shape::Diamond,
                INK,
            ));
        }
        if !self.campaign.ui.hints {
            return;
        }
        let gameplay = &game.rules.gameplay;
        let x_action = gameplay
            .abilities()
            .iter()
            .find(|a| a.key() == danmaku_app::script::AbilityKey::X)
            .map_or("Bomb", |a| a.name.as_str());
        let controls = format!("Z   Shoot     X   {x_action}");
        ui.text_centered(
            if line.is_some() {
                "Z   Reveal / next"
            } else {
                &controls
            },
            185.,
            641.,
            2.,
            INK,
        );
        ui.text_centered(
            if line.is_some() {
                "Esc   Pause"
            } else {
                "Shift   Focus"
            },
            1095.,
            641.,
            2.,
            DIM,
        );
    }
}
