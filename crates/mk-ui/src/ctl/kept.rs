//! Answers of reading commands, kept until the book changes. A view is built twice
//! for every key and click; what it shows is read from the book once.

use std::collections::HashMap;

use serde_json::Value;

use super::App;

/// Enough for a view with its dialogs; typing a date asks a new question per key.
const MOST: usize = 64;

/// Answers by command and arguments, for one book generation and day.
#[derive(Debug)]
pub(crate) struct Kept<T> {
    generation: u64,
    today: String,
    answers: HashMap<String, T>,
}

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self {
            generation: 0,
            today: String::new(),
            answers: HashMap::new(),
        }
    }
}

impl<T: Clone> Kept<T> {
    /// The answer kept for `key`, unless the book or the day changed since.
    pub(crate) fn get(&self, generation: u64, today: &str, key: &str) -> Option<T> {
        (self.generation == generation && self.today == today)
            .then(|| self.answers.get(key).cloned())
            .flatten()
    }

    pub(crate) fn put(&mut self, generation: u64, today: &str, key: String, answer: T) {
        if self.generation != generation || self.today != today || self.answers.len() >= MOST {
            self.answers.clear();
            self.generation = generation;
            today.clone_into(&mut self.today);
        }
        self.answers.insert(key, answer);
    }
}

impl App {
    /// The answer of a reading command, asked only when the book changed since the last
    /// time; `None` (and nothing kept) on an error, which is not shown.
    pub(crate) fn ask_kept(&mut self, command: &str, args: Value) -> Option<Value> {
        let key = format!("{command} {args}");
        let today = self.today();
        if let Some(v) = self.kept.get(self.generation, &today, &key) {
            return Some(v);
        }
        let v = self.backend.invoke(command, args).ok()?;
        self.kept.put(self.generation, &today, key, v.clone());
        Some(v)
    }

    /// [`App::read`], asking the book only when it changed since the last time. An
    /// error is shown and not kept.
    pub(crate) fn read_kept(&mut self, command: &str, args: Value) -> Option<Value> {
        let key = format!("{command} {args}");
        let today = self.today();
        if let Some(v) = self.kept.get(self.generation, &today, &key) {
            return Some(v);
        }
        let v = self.read(command, args)?;
        self.kept.put(self.generation, &today, key, v.clone());
        Some(v)
    }
}
