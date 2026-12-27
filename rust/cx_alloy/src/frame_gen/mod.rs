//! Frame generation's half of the frame: the one command that hands the finished world, before any UI, to
//! `cx_vk::execute::frame_gen`, with the camera's terms and whether the history starts over. The present does the rest.

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::fsr::{frame_ms, resets};
use cx_host::platform::sync::SpinMutex;
use cx_vk::types::{FrameGenCmd, ImageId};

use crate::encoded;

/// The frame's terms (C# mirror `RustAlloyFrameGenFrame`, 48 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct FrameGenFrame {
    /// The spare screen, holding everything but the UI.
    pub screen: ImageId,
    /// The render-size depth and velocity the world was drawn with.
    pub depth: ImageId,
    pub motion: ImageId,
    pub render: [i32; 2],
    pub near: f32,
    pub far: f32,
    pub fov_y: f32,
    /// The game's frame delta in seconds, read when `clock_ready`.
    pub delta_s: f32,
    pub clock_ready: u8,
    /// `cx_vk::execute::frame_gen::VIEW_*`
    pub view: u8,
    pub _pad: [u8; 2],
    /// The shim's `AreaClock.Epoch` (never 0).
    pub epoch: u64,
}

/// The history's reset latch.
pub struct FrameGenState {
    /// The area epoch whose reset was taken; 0 (no epoch) after a revoke.
    taken: u64,
}

impl FrameGenState {
    pub const fn new() -> Self {
        Self { taken: 0 }
    }

    /// World edge, a camera cut or context loss: nothing is interpolated across it.
    pub fn revoke(&mut self) {
        self.taken = 0;
    }

    /// Records the frame's half; the bytes pending, or `None` when a term cannot be drawn from or the recording was
    /// refused.
    pub fn record(&mut self, f: &FrameGenFrame) -> Option<usize> {
        if f.screen.is_null() || f.depth.is_null() || f.motion.is_null() || f.render[0] <= 0 || f.render[1] <= 0 || f.fov_y <= 0.0 {
            return None;
        }
        let cmd = FrameGenCmd {
            screen: f.screen,
            depth: f.depth,
            motion: f.motion,
            render_w: f.render[0],
            render_h: f.render[1],
            frame_ms: frame_ms(f.clock_ready != 0, f.delta_s),
            near: f.near,
            far: f.far,
            fov_y: f.fov_y,
            reset: u8::from(resets(self.taken, f.epoch)),
            view: f.view,
            _pad: [0; 2],
        };
        let n = encoded::record(|e| {
            e.begin_label("frame gen prepare");
            e.frame_gen_prepare(cmd);
            e.end_label();
        })?;
        self.taken = f.epoch;
        Some(n)
    }
}

impl Default for FrameGenState {
    fn default() -> Self {
        Self::new()
    }
}

/// The lifetime owner: one latch per process.
pub static FRAME_GEN: SpinMutex<FrameGenState> = SpinMutex::new(FrameGenState::new());

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TEST_SERIAL;
    use alloc::vec;
    use cx_vk::execute::stream::{Cmd, Reader};

    fn recorded(s: &mut FrameGenState, f: &FrameGenFrame) -> Option<FrameGenCmd> {
        let n = s.record(f)?;
        let mut w = vec![0u64; n / 8];
        assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
        let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
        let mut got = None;
        while let Some(c) = r.next().unwrap() {
            if let Cmd::FrameGenPrepare(c) = c {
                got = Some(c);
            }
        }
        got
    }

    fn frame() -> FrameGenFrame {
        FrameGenFrame {
            screen: ImageId(1),
            depth: ImageId(2),
            motion: ImageId(3),
            render: [640, 360],
            near: 0.1,
            far: 100.0,
            fov_y: 1.0,
            delta_s: 0.02,
            clock_ready: 1,
            epoch: 5,
            ..FrameGenFrame::default()
        }
    }

    #[test]
    fn an_area_starts_over_once_and_a_revoke_again() {
        let _serial = TEST_SERIAL.lock();
        let mut s = FrameGenState::new();
        let f = frame();
        let c = recorded(&mut s, &f).unwrap();
        assert_eq!((c.screen, c.depth, c.motion, c.render_w, c.render_h), (ImageId(1), ImageId(2), ImageId(3), 640, 360));
        assert_eq!((c.reset, c.frame_ms), (1, 20.0));
        assert_eq!(recorded(&mut s, &f).unwrap().reset, 0);
        s.revoke();
        assert_eq!(recorded(&mut s, &f).unwrap().reset, 1);
    }

    #[test]
    fn a_frame_without_velocity_or_perspective_records_nothing() {
        let _serial = TEST_SERIAL.lock();
        let mut s = FrameGenState::new();
        assert!(s.record(&FrameGenFrame { motion: ImageId(0), ..frame() }).is_none());
        assert!(s.record(&FrameGenFrame { fov_y: 0.0, ..frame() }).is_none());
        assert_eq!(recorded(&mut s, &frame()).unwrap().reset, 1, "a refused record took no reset");
    }
}
