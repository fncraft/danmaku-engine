//! The four classic difficulty levels. Patterns read the run's difficulty
//! through [`Difficulty::pick`]; the best patterns change the
//! *composition* of an attack (counts, symmetry, spacing) more than its
//! speed.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
    Lunatic,
}

impl Difficulty {
    pub const ALL: [Difficulty; 4] = [
        Difficulty::Easy,
        Difficulty::Normal,
        Difficulty::Hard,
        Difficulty::Lunatic,
    ];

    /// Choose a value per difficulty.
    pub fn pick<T>(self, easy: T, normal: T, hard: T, lunatic: T) -> T {
        match self {
            Difficulty::Easy => easy,
            Difficulty::Normal => normal,
            Difficulty::Hard => hard,
            Difficulty::Lunatic => lunatic,
        }
    }

    /// Stable level names for scripts and command-line options.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|level| level.pick("easy", "normal", "hard", "lunatic") == name)
    }

    /// Localisation key of the difficulty's name.
    pub fn name_key(self) -> &'static str {
        self.pick(
            "difficulty.easy",
            "difficulty.normal",
            "difficulty.hard",
            "difficulty.lunatic",
        )
    }

    pub fn index(self) -> u8 {
        self as u8
    }
}
