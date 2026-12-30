//! Which character a login message plays, read off the message the client sends.
//!
//! A character on a server's vault is picked by its file name there. A disguise or a server's rename changes the
//! name everyone sees and leaves the file alone, so the file is what tells the character from the others.

/// The message group all character logins are sent in.
pub const LOGIN_MAJOR: u8 = 2;

const LOCAL_CHARACTER: u8 = 0x01;
const SERVER_VAULT: u8 = 0x02;
const DUNGEON_MASTER: u8 = 0x04;
/// Carries a save slot number where the vault logins carry the file.
const SAVED_CHARACTER: u8 = 0x0e;
/// The server vault again, for a character in the player's own folder on it.
const SERVER_VAULT_OWN_FOLDER: u8 = 0x11;
const NEW_CHARACTER: u8 = 0x13;

/// Longest file name: the engine writes this many bytes and pads a shorter name with zeros.
pub const MAX_FILE: usize = 16;
/// Three reserved bytes, then the offset the data ends at.
const HEADER: usize = 7;
/// The engine may put one byte naming the data's type before it.
const TYPE_BYTE: usize = 1;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Login<'a> {
    /// No character is picked by it. Going back in with the one already playing, after a module change, is here too.
    Unchanged,
    /// A character of the server's vault, by its file name there.
    Vault(&'a [u8]),
    /// A character with no vault file to know it by.
    Other,
}

/// Reads a message of group [`LOGIN_MAJOR`].
pub fn read(minor: u8, msg: &[u8]) -> Login<'_> {
    match minor {
        SERVER_VAULT | SERVER_VAULT_OWN_FOLDER => vault_file(msg).map_or(Login::Other, Login::Vault),
        LOCAL_CHARACTER | DUNGEON_MASTER | SAVED_CHARACTER | NEW_CHARACTER => Login::Other,
        _ => Login::Unchanged,
    }
}

fn vault_file(msg: &[u8]) -> Option<&[u8]> {
    let end = msg.get(3..HEADER)?;
    let end = u32::from_le_bytes([end[0], end[1], end[2], end[3]]) as usize;
    let start = end.checked_sub(MAX_FILE)?;
    if !(HEADER..=HEADER + TYPE_BYTE).contains(&start) {
        return None;
    }
    let field = msg.get(start..end)?;
    let len = field.iter().position(|&b| b == 0).unwrap_or(MAX_FILE);
    if len == 0 { None } else { Some(&field[..len]) }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::vec::Vec;

    /// A message as the engine lays it out: header, optional type byte, the padded name, one byte of spare bits.
    fn message(file: &[u8], type_byte: Option<u8>) -> Vec<u8> {
        let mut m = std::vec![0u8; 3];
        let end = HEADER + usize::from(type_byte.is_some()) + MAX_FILE;
        m.extend_from_slice(&(end as u32).to_le_bytes());
        m.extend(type_byte);
        let mut field = [0u8; MAX_FILE];
        field[..file.len()].copy_from_slice(file);
        m.extend_from_slice(&field);
        m.push(0x60);
        m
    }

    #[test]
    fn a_vault_login_names_its_file() {
        assert_eq!(read(0x02, &message(b"annasmith", None)), Login::Vault(b"annasmith"));
        assert_eq!(read(0x11, &message(b"annasmith1", None)), Login::Vault(b"annasmith1"));
    }

    #[test]
    fn a_type_byte_before_the_name_is_not_part_of_it() {
        assert_eq!(read(0x02, &message(b"annasmith", Some(0x0d))), Login::Vault(b"annasmith"));
    }

    #[test]
    fn a_name_that_fills_the_field_has_no_terminator() {
        assert_eq!(read(0x02, &message(b"alexanderjohnson", None)), Login::Vault(b"alexanderjohnson"));
    }

    #[test]
    fn every_other_character_login_forgets_the_file() {
        for minor in [0x01, 0x04, 0x0e, 0x13] {
            assert_eq!(read(minor, &message(b"000003", None)), Login::Other, "minor {minor:#x}");
        }
    }

    #[test]
    fn messages_that_pick_no_character_change_nothing() {
        for minor in [0x03, 0x05, 0x0b, 0x0d, 0x0f] {
            assert_eq!(read(minor, &[]), Login::Unchanged, "minor {minor:#x}");
        }
    }

    #[test]
    fn a_vault_login_that_does_not_read_is_a_character_without_a_file() {
        let whole = message(b"annasmith", None);
        assert_eq!(read(0x02, &[]), Login::Other);
        assert_eq!(read(0x02, &whole[..HEADER]), Login::Other);
        assert_eq!(read(0x02, &whole[..20]), Login::Other, "cut short");
        assert_eq!(read(0x02, &message(b"", None)), Login::Other, "no name");
        for end in [0u32, 7, 22, 25, u32::MAX] {
            let mut m = whole.clone();
            m[3..7].copy_from_slice(&end.to_le_bytes());
            assert_eq!(read(0x02, &m), Login::Other, "end {end}");
        }
    }
}
