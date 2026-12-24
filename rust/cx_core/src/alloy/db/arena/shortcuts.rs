//! From a mesh in memory to its range: one instance after the first is a look at a number the mesh carries, no hash.
//!
//! The mesh keeps a [`Key`] and nothing of it is kept here, so a mesh that goes leaves nothing behind but a seat, which
//! goes with the last range that lists it.

use alloc::vec::Vec;

/// A seat of [`Shortcuts`] and its generation, 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct Key(pub u64);

/// A range and the generation it had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub seat: u32,
    pub generation: u32,
}

#[derive(Default)]
struct Seat {
    generation: u32,
    at: Option<At>,
    /// Ranges that list the key.
    lists: u32,
    used: bool,
}

#[derive(Default)]
pub struct Shortcuts {
    seats: Vec<Seat>,
    free: Vec<u32>,
}

impl Shortcuts {
    fn index(&self, key: Key) -> Option<usize> {
        let i = key.0 as u32 as usize;
        self.seats.get(i).filter(|s| s.used && u64::from(s.generation) == key.0 >> 32).map(|_| i)
    }

    /// `key`, or a new one where it is none, or one whose seat has gone.
    pub fn known(&mut self, key: Key) -> Key {
        if self.index(key).is_some() {
            return key;
        }
        let i = self.free.pop().unwrap_or_else(|| {
            self.seats.push(Seat::default());
            self.seats.len() as u32 - 1
        });
        let s = &mut self.seats[i as usize];
        *s = Seat { generation: s.generation + 1, used: true, ..Seat::default() };
        Key(u64::from(i) | u64::from(s.generation) << 32)
    }

    /// Where the mesh is.
    pub fn at(&self, key: Key) -> Option<At> {
        self.seats[self.index(key)?].at
    }
    pub fn set(&mut self, key: Key, at: At) {
        if let Some(i) = self.index(key) {
            self.seats[i].at = Some(at);
        }
    }
    /// Takes the way away, and says where it led.
    pub fn unmap(&mut self, key: Key) -> Option<At> {
        let i = self.index(key)?;
        let at = self.seats[i].at.take();
        self.tidy(i);
        at
    }

    /// One more range lists the key.
    pub fn listed(&mut self, key: Key) {
        if let Some(i) = self.index(key) {
            self.seats[i].lists += 1;
        }
    }
    /// One fewer does.
    pub fn unlisted(&mut self, key: Key) {
        if let Some(i) = self.index(key) {
            self.seats[i].lists -= 1;
            self.tidy(i);
        }
    }

    /// A seat nothing leads from and nothing lists is the next mesh's, unless its generations have run out.
    fn tidy(&mut self, i: usize) {
        let s = &mut self.seats[i];
        if s.at.is_none() && s.lists == 0 && s.used {
            s.used = false;
            if s.generation < u32::MAX {
                self.free.push(i as u32);
            }
        }
    }

    /// Seats in use.
    pub fn len(&self) -> usize {
        self.seats.iter().filter(|s| s.used).count()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every key leads nowhere from here on, also one a mesh still carries.
    pub fn clear(&mut self) {
        self.free.clear();
        for (i, s) in self.seats.iter_mut().enumerate() {
            *s = Seat { generation: s.generation, ..Seat::default() };
            if s.generation < u32::MAX {
                self.free.push(i as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seat_goes_with_its_last_list_and_its_old_key_leads_nowhere() {
        let (mut s, at) = (Shortcuts::default(), At { seat: 7, generation: 2 });
        assert_eq!(s.at(Key(0)), None);
        let a = s.known(Key(0));
        assert_eq!(s.known(a), a);
        s.set(a, at);
        s.listed(a);
        s.listed(a);
        assert_eq!((s.unmap(a), s.at(a), s.len()), (Some(at), None, 1));
        s.unlisted(a);
        assert_eq!(s.known(a), a, "one range lists it still");
        s.unlisted(a);
        assert_eq!(s.len(), 0);
        let b = s.known(a);
        assert!(b != a && b.0 as u32 == a.0 as u32);
        s.set(b, at);
        assert_eq!((s.at(a), s.at(b)), (None, Some(at)));
        s.clear();
        assert_eq!((s.at(b), s.len()), (None, 0));
        assert!(![a, b].contains(&s.known(b)));
    }
}
