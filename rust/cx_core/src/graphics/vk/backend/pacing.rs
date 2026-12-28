//! When frame generation's frames are shown (`cx_vk::device::pacer`), in clock ticks: the made frame as soon as it is
//! ready, and the real one half a real frame behind it.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The time between real frames, averaged over about eight of them: `interval` moved towards `delta`, the time since the
/// last one was ready. 0, which is no average, after a gap of more than `longest` or a clock that did not advance: the
/// next frame starts it over. One slow frame counts as no more than twice the average.
///
/// `held`: the frame was drawn before the pacer came to it, so `delta` is the pacer's own time and the game's is shorter.
/// The average then goes half the way to half of `delta`. Taken as the game's, the pacer's time would hold the game to
/// one slow frame's pace for seconds, since the game waits for the pacer.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= interval <= longest,
        longest <= i64::MAX / 4,
    ensures
        0 <= r <= longest,
        (delta <= 0 || delta > longest) ==> r == 0,
        (0 < delta <= longest && interval == 0) ==> r == delta,
        (0 < delta <= longest && interval > 0 && held) ==> r <= interval,
        (0 < delta <= longest && delta <= interval && interval >= 4 && held) ==> r < interval,
))]
pub const fn vk_pace_interval(interval: i64, delta: i64, longest: i64, held: bool) -> i64 {
    if delta <= 0 || delta > longest {
        return 0;
    }
    if interval == 0 {
        return delta;
    }
    if held {
        let own = delta / 2;
        return if own < interval { interval - (interval - own) / 2 } else { interval };
    }
    if delta >= interval {
        let up = if delta - interval > interval { interval } else { delta - interval };
        let to = interval + up / 8;
        if to > longest { longest } else { to }
    } else {
        interval - (interval - delta) / 8
    }
}

/// When the made frame ready at `ready` is shown: at once, unless the real frame before it went out (`before`) less than
/// three eighths of a real frame ago. An even run leaves half, so a late frame is caught up with at a third more speed.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= interval <= i64::MAX / 4,
        0 <= before <= i64::MAX / 4,
        0 <= ready <= i64::MAX / 4,
    ensures
        r >= ready,
        r >= before + interval / 8 * 3,
        r == ready || r == before + interval / 8 * 3,
))]
pub const fn vk_pace_made(ready: i64, before: i64, interval: i64) -> i64 {
    let earliest = before + interval / 8 * 3;
    if ready > earliest { ready } else { earliest }
}

/// When the real frame is shown after its made one went out at `made`: half a real frame later, or three eighths when the
/// next pair is finished already (`behind`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= interval <= i64::MAX / 4,
        0 <= made <= i64::MAX / 4,
    ensures
        made <= r <= made + interval / 2,
        !behind ==> r == made + interval / 2,
))]
pub const fn vk_pace_real(made: i64, interval: i64, behind: bool) -> i64 {
    if behind { made + interval / 8 * 3 } else { made + interval / 2 }
}
