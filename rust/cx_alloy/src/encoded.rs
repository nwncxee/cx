//! The bytes a Rust pass recorded, waiting for the shim to splice them into its command list.
//!
//! A pass records into the one [`Encoder`] here (cleared first) and answers its length; the shim reserves that
//! many bytes at the pass's place in its `CommandList` and calls [`take`], which copies them in and clears.
//! So a Rust pass's commands reach the GPU through the same decode, barrier and alias executor as every C#
//! command, in list order, for one copy per pass.
//!
//! Lock order: a pass's own state, then this. [`take`] takes only this.

use cx_host::platform::sync::SpinMutex;
use cx_vk::execute::encode::Encoder;

/// The lifetime owner of the shared recording: one per process, reused (no allocation once it reached its high
/// water mark).
pub struct EncodedState {
    pub enc: Encoder,
}

static ENCODED: SpinMutex<EncodedState> = SpinMutex::new(EncodedState { enc: Encoder::new() });

/// Clears the shared encoder and hands it to `f`; returns the byte count recorded, or `None` when a call was
/// refused (the recording is dropped whole: half a pass never reaches the list).
pub fn record(f: impl FnOnce(&mut Encoder)) -> Option<usize> {
    let mut g = ENCODED.lock();
    g.enc.clear();
    f(&mut g.enc);
    match g.enc.bytes() {
        Some(b) => Some(b.len()),
        None => {
            g.enc.clear();
            None
        }
    }
}

/// Copies the pending recording into `dst` and clears it. False (and nothing copied) when `dst` is not exactly
/// the pending length: the shim asked for another pass's bytes, or none are pending.
pub fn take(dst: &mut [u8]) -> bool {
    let mut g = ENCODED.lock();
    let ok = match g.enc.bytes() {
        Some(b) if !b.is_empty() && b.len() == dst.len() => {
            dst.copy_from_slice(b);
            true
        }
        _ => false,
    };
    g.enc.clear();
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_copies_once_and_only_at_the_pending_length() {
        let _serial = crate::TEST_SERIAL.lock();
        let n = record(|e| e.draw(3, 1, 0, 0)).unwrap();
        let mut short = alloc::vec![0u8; n - 8];
        assert!(!take(&mut short), "a wrong length copies nothing");
        let n = record(|e| e.draw(3, 1, 0, 0)).unwrap();
        let mut dst = alloc::vec![0u8; n];
        assert!(take(&mut dst));
        assert!(!take(&mut dst), "taken once");
    }

    #[test]
    fn a_refused_recording_is_dropped_whole() {
        let _serial = crate::TEST_SERIAL.lock();
        assert_eq!(record(|e| e.push_constants(120, &[0u8; 16])), None);
        let mut dst = [0u8; 8];
        assert!(!take(&mut dst));
    }
}
