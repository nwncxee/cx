//! The text a shader program is built from: the embedded stages and libraries ([`texts`]), the include expansion and
//! library swap over them ([`source`]) and which override wins ([`overrides`]). Pure text: what the resource chain
//! holds comes in through [`overrides::Source`], and what is worth a log line goes out through [`Log`].

use alloc::string::String;
use alloc::vec::Vec;

pub mod overrides;
pub mod source;
pub mod texts;

/// Where the text path says what it dropped or refused. `always` is a line a player's log carries whatever its level.
pub trait Log {
    fn info(&mut self, line: &str);
    fn always(&mut self, line: &str);
}

/// Keeps the lines, `always` ones marked: what the tests read.
impl Log for Vec<(bool, String)> {
    fn info(&mut self, line: &str) {
        self.push((false, line.into()));
    }

    fn always(&mut self, line: &str) {
        self.push((true, line.into()));
    }
}

#[cfg(test)]
mod overrides_tests;
#[cfg(test)]
mod tests;
