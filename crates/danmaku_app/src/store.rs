//! Persistent settings and high scores as a small `key=value` text file:
//! in the platform data directory natively, `localStorage` in the browser
//! (see `engine_platform::save_text`). Failing to read or write it never
//! stops the game; it just starts from defaults.

use std::collections::BTreeMap;
use std::str::FromStr;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Store {
    app: String,
    file: String,
    values: BTreeMap<String, String>,
}

impl Store {
    /// Load `file` of application `app` (or start empty).
    pub fn load(app: &str, file: &str) -> Store {
        let mut store = Store::parse(&engine_platform::load_text(app, file).unwrap_or_default());
        store.app = app.into();
        store.file = file.into();
        store
    }

    /// Parse `key=value` lines; anything else is ignored.
    pub fn parse(text: &str) -> Store {
        let values = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .filter(|(k, _)| !k.is_empty())
            .collect();
        Store {
            values,
            ..Store::default()
        }
    }

    /// The file's text.
    pub fn serialise(&self) -> String {
        self.values
            .iter()
            .map(|(k, v)| format!("{k}={v}\n"))
            .collect()
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// A parsed value; `None` if missing or malformed.
    pub fn get<T: FromStr>(&self, key: &str) -> Option<T> {
        self.get_str(key)?.parse().ok()
    }

    /// Set a value (keys and values must not contain line breaks; keys not
    /// `=` either).
    pub fn set(&mut self, key: &str, value: impl ToString) {
        let value = value.to_string();
        debug_assert!(!key.contains(['=', '\n']) && !value.contains('\n'));
        self.values.insert(key.into(), value);
    }

    /// Raise `key` to `score` if that beats it; returns true for a new
    /// record.
    pub fn record(&mut self, key: &str, score: u64) -> bool {
        if score > self.get(key).unwrap_or(0) {
            self.set(key, score);
            true
        } else {
            false
        }
    }

    /// Write the file back.
    pub fn write(&self) {
        if self.app.is_empty() || !engine_platform::save_text(&self.app, &self.file, &self.serialise()) {
            log::warn!("could not save {}", self.file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_records() {
        let mut s = Store::default();
        s.set("language", "tr");
        assert!(s.record("hiscore.2", 1234));
        assert!(!s.record("hiscore.2", 1000));
        let back = Store::parse(&s.serialise());
        assert_eq!(back.get_str("language"), Some("tr"));
        assert_eq!(back.get::<u64>("hiscore.2"), Some(1234));
        assert_eq!(back.get::<u64>("language"), None);
        assert_eq!(Store::parse("junk\n = x\na = 1").get::<u32>("a"), Some(1));
    }
}
