//! The skies the player saved in photo mode: one file each in one folder, named as the player named it
//! (`cx_core::alloy::sky::photo::saved` has the format). A sky saved here is a file like any other: copied to another
//! player's folder, it is in their list.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use cx_core::alloy::sky::photo::saved::name_refusal;

use crate::platform::fs_os;

const EXT: &str = ".json";
/// The most a file may hold: a full timeline of keys that change every field is under half of it.
const MAX_BYTES: usize = 4 << 20;
/// The most skies listed.
const MAX_LISTED: usize = 1000;

/// What [`sky_engine::photo_saved_do`](super::sky_engine::photo_saved_do) does with a name.
pub const DO_SAVE: u8 = 0;
pub const DO_LOAD: u8 = 1;
pub const DO_DELETE: u8 = 2;

/// Its answers: refused, done, or asked for a second press (something would be lost).
pub const REFUSED: u8 = 0;
pub const DONE: u8 = 1;
pub const ASKS: u8 = 2;

/// The folder, what it held when last read, and what the last command has to say.
#[derive(Default)]
pub struct SavedSkies {
    pub dir: String,
    pub names: Vec<String>,
    pub said: String,
}

impl SavedSkies {
    /// The listed name `name` is, whatever its case: on Windows the two are one file, so they are here too.
    pub fn listed(&self, name: &str) -> Option<&str> {
        let low = name.to_lowercase();
        self.names.iter().find(|n| n.to_lowercase() == low).map(String::as_str)
    }
}

fn path(dir: &str, name: &str) -> String {
    format!("{dir}{}{name}{EXT}", if cfg!(windows) { '\\' } else { '/' })
}

/// The saved skies in `dir`, by name. None while there is no folder: the first save makes it.
pub fn list(dir: &str) -> Vec<String> {
    let entries = fs_os::read_dir(dir).unwrap_or_default();
    let named = entries.iter().filter(|e| !e.is_dir).filter_map(|e| e.name.strip_suffix(EXT));
    let mut names: Vec<String> = named.filter(|n| name_refusal(n).is_none()).map(ToString::to_string).collect();
    names.sort_by_cached_key(|n| (n.to_lowercase(), n.clone()));
    names.truncate(MAX_LISTED);
    names
}

pub fn write(dir: &str, name: &str, text: &str) -> bool {
    fs_os::create_dir_all(dir) && fs_os::write_file_atomic(&path(dir, name), text.as_bytes())
}

pub fn read(dir: &str, name: &str) -> Option<String> {
    let at = path(dir, name);
    let (_, size) = fs_os::file_stat(&at)?;
    if size > MAX_BYTES as u64 {
        return None;
    }
    String::from_utf8(fs_os::read_file_bytes(&at, MAX_BYTES)?).ok()
}

pub fn delete(dir: &str, name: &str) -> bool {
    fs_os::remove_file(&path(dir, name)).is_ok()
}

#[cfg(all(test, not(miri)))]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_skies_is_written_listed_read_and_emptied() {
        let tmp = std::env::temp_dir().join(format!("cx-photo-saved-{}", std::process::id()));
        let dir = tmp.join("new").join("cx-photo").to_string_lossy().into_owned();
        assert!(list(&dir).is_empty(), "no folder yet");
        assert!(read(&dir, "Dawn").is_none() && !delete(&dir, "Dawn"));
        for (name, text) in [("dusk", "1"), ("Dawn", "2"), ("Selûne's rise", "3"), ("Dawn", "4")] {
            assert!(write(&dir, name, text), "{name}");
        }
        std::fs::write(path(&dir, "a.b"), "x").unwrap();
        std::fs::write(format!("{dir}/notes.txt"), "x").unwrap();
        std::fs::create_dir(path(&dir, "folder")).unwrap();
        assert_eq!(list(&dir), ["Dawn", "dusk", "Selûne's rise"]);
        assert_eq!(read(&dir, "Dawn").as_deref(), Some("4"));
        assert_eq!(read(&dir, "Selûne's rise").as_deref(), Some("3"));
        std::fs::write(path(&dir, "big"), alloc::vec![b' '; MAX_BYTES + 1]).unwrap();
        std::fs::write(path(&dir, "bytes"), [0xff, 0xfe]).unwrap();
        assert!(read(&dir, "big").is_none() && read(&dir, "bytes").is_none());
        assert!(delete(&dir, "Dawn") && !list(&dir).contains(&"Dawn".to_string()));
        let held = SavedSkies { names: list(&dir), ..SavedSkies::default() };
        assert_eq!((held.listed("DUSK"), held.listed("noon")), (Some("dusk"), None));
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
