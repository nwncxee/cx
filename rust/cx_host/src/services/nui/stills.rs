//! The still model views' book (`cx_core::nui::stills`), kept for `managed/Services/Nui/NuiModelView.Still.cs`.

use cx_core::nui::stills::StillBook;

use crate::platform::clock::monotonic_ms;
use crate::platform::sync::SpinMutex;

struct StillsState {
    book: StillBook,
}

static STATE: SpinMutex<StillsState> = SpinMutex::new(StillsState { book: StillBook::new() });

/// Runs `f` on the book with the time it counts its waits in.
pub fn book<R>(f: impl FnOnce(&mut StillBook, u64) -> R) -> R {
    let now = monotonic_ms();
    f(&mut STATE.lock().book, now)
}
