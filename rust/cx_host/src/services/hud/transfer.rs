//! The server's answer to the inventory move the transfer queue has in flight (`cx_core::services::transfer`), and the pace
//! it sends at.

use cx_core::services::inventory::INVALID_OID;
use cx_core::services::transfer::{ANSWER_NONE, classify_move_answer};

use crate::platform::sync::SpinMutex;

/// The item whose move is in flight, `INVALID_OID` once answered, and the answer.
struct MoveAnswerState {
    watched: u32,
    answer: u8,
}

static STATE: SpinMutex<MoveAnswerState> = SpinMutex::new(MoveAnswerState { watched: INVALID_OID, answer: ANSWER_NONE });

/// Listen for the answer to a move of `oid`, forgetting the last one. Called before the move is sent.
pub fn watch_move(oid: u32) {
    *STATE.lock() = MoveAnswerState { watched: oid, answer: ANSWER_NONE };
}

/// The answer to the watched move, `ANSWER_NONE` until one came.
pub fn move_answer() -> u8 {
    STATE.lock().answer
}

/// From `server_link::on_inbound`, for every server frame: any but a move's answer returns at the header.
#[inline]
pub fn observe_inbound_packet(bytes: &[u8]) {
    let (answer, oid) = classify_move_answer(bytes);
    if answer == ANSWER_NONE {
        return;
    }
    {
        let mut st = STATE.lock();
        if st.watched != oid {
            return;
        }
        *st = MoveAnswerState { watched: INVALID_OID, answer };
    }
    crate::runtime::log::global_info(&alloc::format!("[inv] move of 0x{oid:x} answered {answer}"));
}

/// The least time between two moves, when `inventory.movepace` asks for `asked_ms`: never less than that of the other server
/// requests CX makes in a row (`trade_pace_ms`), and none at all where that is none, on the player's own machine.
pub fn move_pace_ms(asked_ms: i64) -> i64 {
    match super::store::trade_pace_ms() {
        0 => 0,
        least => least.max(asked_ms),
    }
}

#[cfg(test)]
mod tests {
    use cx_core::services::transfer::{ANSWER_MOVED, ANSWER_REFUSED};

    use super::*;

    #[test]
    fn only_the_watched_move_is_answered_and_a_new_watch_forgets() {
        let frame = |minor: u8, oid: u32| {
            let mut v = [b'P', 0x0c, minor, 11, 0, 0, 0, 0, 0, 0, 0, 0x60];
            v[7..11].copy_from_slice(&oid.to_le_bytes());
            v
        };
        watch_move(0x8000_0010);
        observe_inbound_packet(&frame(9, 0x8000_0011));
        assert_eq!(move_answer(), ANSWER_NONE);
        observe_inbound_packet(&frame(10, 0x8000_0010));
        assert_eq!(move_answer(), ANSWER_REFUSED);
        observe_inbound_packet(&frame(9, 0x8000_0010));
        assert_eq!(move_answer(), ANSWER_REFUSED, "answered once");
        watch_move(0x8000_0010);
        assert_eq!(move_answer(), ANSWER_NONE);
        observe_inbound_packet(&frame(9, 0x8000_0010));
        assert_eq!(move_answer(), ANSWER_MOVED);
    }
}
