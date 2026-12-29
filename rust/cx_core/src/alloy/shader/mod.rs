//! The text a shader program is built from: the embedded stages and libraries ([`texts`]), the include expansion and
//! library swap over them ([`source`]), which override wins ([`overrides`]), the engine's and a server's own text spliced
//! into it ([`splice`]) and the sizes a stage is told ([`tokens`]); and which of them each program is made of
//! ([`program`], the passes' own [`slots`], the compute [`dispatch`]es, a native stage's own ([`stage_pass`]), a server's
//! hosted [`pairs`] from its translated stages ([`content`]), [`edits`], what a frame's [`surfaces`] need of it, [`units`]).
//! Pure text: what the resource chain holds comes in through [`overrides::Source`], and what is worth a log line goes out
//! through [`Log`].

use alloc::string::String;
use alloc::vec::Vec;

pub mod authored;
pub mod content;
pub mod dispatch;
pub mod edits;
pub mod overrides;
pub mod pairs;
pub mod program;
mod scan;
pub mod slots;
pub mod source;
pub mod splice;
pub mod stage_pass;
pub mod stages;
pub mod surfaces;
pub mod texts;
pub mod tokens;
pub mod units;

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
mod authored_tests;
#[cfg(test)]
mod content_tests;
#[cfg(test)]
mod dispatch_tests;
#[cfg(test)]
mod overrides_tests;
#[cfg(test)]
mod pairs_tests;
#[cfg(test)]
mod program_tests;
#[cfg(test)]
mod scan_tests;
#[cfg(test)]
mod slots_tests;
#[cfg(test)]
mod splice_tests;
#[cfg(test)]
mod stage_pass_tests;
#[cfg(test)]
mod surfaces_tests;
#[cfg(test)]
mod tests;
