//! The frame's uniform arena, borrowed: the shim owns the bytes and the buffer (`VkColourState.ArenaBytes`,
//! `Arena`) and every pass, C# or Rust, appends blocks at the device's alignment. A Rust pass stages its blocks
//! here and uploads the range staged since the call began ahead of the render pass that reads it, as the C#
//! `VkFlushPass` does for a C# pass.

use cx_host::runtime::log::global_always;
use cx_vk::execute::encode::Encoder;
use cx_vk::types::{BufferBinding, BufferId};

/// The arena as the shim lends it for one call (C# mirror `RustAlloyArena`, 32 bytes). `from` is where this
/// call's range starts (blocks the shim staged for it just before, the pass and engine blocks, sit inside it);
/// `used` comes back advanced past what the call staged.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct ArenaView {
    pub bytes: *mut u8,
    pub cap: i32,
    pub from: i32,
    pub used: i32,
    /// The device's uniform offset alignment, a power of two.
    pub align: i32,
    pub buffer: BufferId,
    pub _pad: u32,
}

/// A borrowed arena (see the module docs).
pub struct Arena<'a> {
    bytes: &'a mut [u8],
    from: usize,
    used: usize,
    align: usize,
    buffer: BufferId,
    /// The last block staged: an identical next one reuses it.
    last: Option<(usize, usize)>,
}

impl<'a> Arena<'a> {
    /// `None` when the numbers do not describe an arena: an alignment that is not a power of two, or
    /// `from <= used <= bytes.len()` not holding.
    pub fn new(bytes: &'a mut [u8], from: i32, used: i32, align: i32, buffer: BufferId) -> Option<Self> {
        let (from, used, align) = (usize::try_from(from).ok()?, usize::try_from(used).ok()?, usize::try_from(align).ok()?);
        if !align.is_power_of_two() || from > used || used > bytes.len() || buffer.is_null() {
            return None;
        }
        Some(Self { bytes, from, used, align, buffer, last: None })
    }

    /// Appends `src` at the alignment; its binding on slot 0 (the plan places it on the declaration's), or `None`
    /// (said) when the arena is full. A block equal to the one staged last is that one again.
    pub fn stage(&mut self, src: &[u8]) -> Option<BufferBinding> {
        let at = match self.last {
            Some((at, n)) if n == src.len() && self.bytes[at..at + n] == *src => at,
            _ => {
                let at = self.used.next_multiple_of(self.align);
                let Some(end) = at.checked_add(src.len()).filter(|&e| e <= self.bytes.len()) else {
                    global_always(&alloc::format!(
                        "AlloyRenderer: the Vulkan uniform arena is full at {} bytes -- the draw sits out",
                        self.bytes.len()
                    ));
                    return None;
                };
                self.bytes[at..end].copy_from_slice(src);
                self.used = end;
                self.last = Some((at, src.len()));
                at
            }
        };
        Some(BufferBinding { slot: 0, buffer: self.buffer, offset: at as i64, bytes: src.len() as i64 })
    }

    /// The arena's buffer, for a block the shim staged before the call.
    pub fn buffer(&self) -> BufferId {
        self.buffer
    }

    /// The end of what is staged, for the shim's `ArenaUsed`.
    pub fn used(&self) -> usize {
        self.used
    }

    /// Records the upload of everything staged since the call began, rounded up to whole words inside the
    /// arena. Outside a render pass: the caller records it before the pass that reads the blocks.
    pub fn upload(&self, e: &mut Encoder) {
        let len = (self.used - self.from).next_multiple_of(4).min(self.bytes.len() - self.from);
        if len > 0 {
            e.update_buffer(self.buffer, self.from as i64, &self.bytes[self.from..self.from + len]);
        }
    }
}
