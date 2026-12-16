//! Frame holds: while a frame's command list is being recorded on the CPU, the backend cannot see which
//! buffers it already names. A resource destroyed during that recording is stamped with the next graphics
//! submit, which is meant to be the frame -- but any other graphics submit made before the frame goes out
//! (an upload flush, a readback) takes that value instead, and the resource would be freed under the frame
//! still queued behind it.
//!
//! A hold is the half-open range of graphics values `(floor, end)` such a frame covers: `floor` is the submit
//! count when its recording opened, `end` the value of the submit that finally carried it. The completed
//! counter every lifetime reads is shown no value inside a hold: it stays at `floor` until the GPU reaches
//! `end`. Every stamp given out during the recording is above `floor`, so none passes before the frame does.

/// Holds kept: frames recorded but not yet finished by the GPU. The present paces to two frames in flight.
pub const FRAME_HOLDS: usize = 8;

/// `end` of a hold whose frame has not been submitted yet.
pub const FRAME_OPEN: i64 = i64::MAX;

#[derive(Clone, Debug)]
pub struct FrameHold {
    floors: [i64; FRAME_HOLDS],
    ends: [i64; FRAME_HOLDS],
    len: usize,
}

impl Default for FrameHold {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameHold {
    pub const fn new() -> Self {
        Self { floors: [0; FRAME_HOLDS], ends: [0; FRAME_HOLDS], len: 0 }
    }

    /// Is a frame's recording open: begun and not yet submitted or abandoned?
    pub fn is_open(&self) -> bool {
        self.len > 0 && self.ends[self.len - 1] == FRAME_OPEN
    }

    /// A frame's recording begins with `submits` graphics submits made. A recording still open is abandoned
    /// first; with every hold in use the oldest goes, which the pacing makes a finished frame.
    pub fn open(&mut self, submits: i64) {
        if self.is_open() {
            self.len -= 1;
        }
        if self.len == FRAME_HOLDS {
            self.drop_oldest();
        }
        self.floors[self.len] = submits;
        self.ends[self.len] = FRAME_OPEN;
        self.len += 1;
    }

    /// The open recording went out in the graphics submit that signals `end`, or was abandoned (`end` at or
    /// below its floor). A frame with no other submit inside it covers no value and keeps no hold.
    pub fn close(&mut self, end: i64) {
        if !self.is_open() {
            return;
        }
        let last = self.len - 1;
        if end <= self.floors[last].saturating_add(1) {
            self.len -= 1;
        } else {
            self.ends[last] = end;
        }
    }

    /// The completed value lifetimes may see for the counter's reading `completed`: holds the GPU has
    /// finished are retired, and a reading inside the oldest remaining hold shows as that hold's floor.
    pub fn visible(&mut self, completed: i64) -> i64 {
        while self.len > 0 && completed >= self.ends[0] {
            self.drop_oldest();
        }
        if self.len > 0 && completed > self.floors[0] {
            self.floors[0]
        } else {
            completed
        }
    }

    fn drop_oldest(&mut self) {
        let mut i = 1;
        while i < self.len {
            self.floors[i - 1] = self.floors[i];
            self.ends[i - 1] = self.ends[i];
            i += 1;
        }
        self.len -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_hold_shows_the_reading() {
        let mut h = FrameHold::new();
        assert!(!h.is_open());
        assert_eq!(h.visible(0), 0);
        assert_eq!(h.visible(7), 7);
    }

    #[test]
    fn a_side_submit_inside_a_frame_stays_hidden_until_the_frame_finishes() {
        let mut h = FrameHold::new();
        h.open(10); // stamps given now are 11
        assert!(h.is_open());
        assert_eq!(h.visible(10), 10);
        assert_eq!(h.visible(11), 10, "the side submit (11) finished while the frame records");
        h.close(12); // the frame went out as 12
        assert!(!h.is_open());
        assert_eq!(h.visible(11), 10, "...and while the frame is queued");
        assert_eq!(h.visible(12), 12, "the frame finished: everything stamped inside it may go");
        assert_eq!(h.visible(11), 11, "the hold is retired");
    }

    #[test]
    fn a_frame_with_no_side_submit_keeps_no_hold() {
        let mut h = FrameHold::new();
        h.open(4);
        h.close(5);
        assert_eq!(h.len, 0);
        assert_eq!(h.visible(5), 5);
    }

    #[test]
    fn an_abandoned_frame_keeps_no_hold() {
        let mut h = FrameHold::new();
        h.open(4);
        h.close(-1);
        assert_eq!(h.len, 0);
        h.open(6);
        h.open(9); // the first was never closed
        assert_eq!(h.len, 1);
        assert_eq!(h.visible(8), 8);
        assert_eq!(h.visible(10), 9);
    }

    #[test]
    fn two_frames_in_flight_hold_in_order() {
        let mut h = FrameHold::new();
        h.open(10);
        h.close(13); // side submits 11, 12
        h.open(13);
        h.close(16); // side submits 14, 15
        assert_eq!(h.visible(12), 10);
        assert_eq!(h.visible(13), 13);
        assert_eq!(h.visible(15), 13);
        assert_eq!(h.visible(16), 16);
        assert_eq!(h.len, 0);
    }

    #[test]
    fn close_without_an_open_recording_is_ignored() {
        let mut h = FrameHold::new();
        h.close(9);
        h.open(3);
        h.close(6);
        h.close(99);
        assert_eq!(h.visible(5), 3);
    }

    #[test]
    fn a_full_table_drops_the_oldest() {
        let mut h = FrameHold::new();
        for k in 0..(FRAME_HOLDS as i64 + 2) {
            h.open(k * 10);
            h.close(k * 10 + 5);
        }
        assert_eq!(h.len, FRAME_HOLDS);
        assert_eq!(h.floors[0], 20);
    }

    #[test]
    fn visible_never_passes_a_stamp_given_inside_a_frame_before_the_frame() {
        // every (floor, sides) shape: a stamp s in (floor, end] must not show as passed for any reading below end
        for floor in 0..4i64 {
            for sides in 0..4i64 {
                let end = floor + sides + 1;
                for reading in 0..=end + 1 {
                    let mut h = FrameHold::new();
                    h.open(floor);
                    h.close(end);
                    let v = h.visible(reading);
                    for s in floor + 1..=end {
                        assert_eq!(s <= v, reading >= end, "floor {floor} sides {sides} reading {reading} stamp {s}");
                    }
                }
            }
        }
    }
}
