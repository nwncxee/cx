//! The layered caster bake's per-flush recordings besides its chunks (C# `CasterPass.Vk.cs`: `VkCutBlocks`, `ClearRuns`
//! with `VkFlushTarget`'s clears, and `VkClearLayer`): the cut kinds' loose blocks written into the device's copy once
//! per flush, and a target's stale layers cleared by one transfer clear per contiguous run.
//!
//! Neither needs the device or the programs: each records into the shared encoder and answers its length, for the
//! shim to splice at its place in the list.

use bytemuck::{Pod, Zeroable};
use cx_core::alloy::pass::caster_layers::{CLEAR_GROW, CLEAR_SAME, CUT_KINDS, CUT_STRIDE_MAX, clear_step, cut_env};
use cx_vk::types::{BufferId, ClearDepthCmd, ImageId};

use crate::{encoded, status};

/// The cut blocks' inputs (C# mirror `RustAlloyCasterCuts`, 32 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct CasterCuts {
    /// The device's copy, `stride` bytes per kind.
    pub cuts: BufferId,
    pub stride: i32,
    /// Where the masked program's loose block holds its dither and `uEnvAlpha`; -1 when it declares none.
    pub at_dither: i32,
    pub at_env: i32,
    /// Each kind's dither (C# `DitherFor`), the knob's own rule kept by the shim.
    pub dither: [i32; CUT_KINDS as usize],
}

/// What a recording answers (C# mirror `RustAlloyCasterLayersOut`, 12 bytes).
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct LayersOut {
    /// `RECORDED`; `IDLE` with nothing to record; `FAILED` for a bad argument or a refused recording.
    pub status: u8,
    pub _pad: [u8; 3],
    /// The clears recorded (one per run).
    pub runs: i32,
    /// The bytes pending for `cxrs_alloy_take`.
    pub bytes: i32,
}

fn answered(recorded: Option<usize>, runs: i32, out: &mut LayersOut) {
    *out = match recorded.and_then(|n| i32::try_from(n).ok()) {
        Some(bytes) => LayersOut { status: status::RECORDED, runs, bytes, ..LayersOut::default() },
        None => LayersOut { status: status::FAILED, ..LayersOut::default() },
    };
}

/// Records the cut kinds' loose blocks into `c.cuts`: each kind's dither and its [`cut_env`] flag, at the masked program's offsets (the solid stage declares none and reads this block never); every other
/// byte zero. `FAILED` for a null buffer, a stride outside 16 ..= `CUT_STRIDE_MAX`, or a member past its block.
pub fn record_cuts(c: &CasterCuts, out: &mut LayersOut) {
    *out = LayersOut { status: status::FAILED, ..LayersOut::default() };
    let Ok(stride) = usize::try_from(c.stride) else { return };
    let fits = |at: i32| at < 0 || usize::try_from(at).is_ok_and(|at| at + 4 <= stride);
    if c.cuts.is_null() || !(16..=CUT_STRIDE_MAX as usize).contains(&stride) || !fits(c.at_dither) || !fits(c.at_env) {
        return;
    }
    let mut all = [0u8; CUT_KINDS as usize * CUT_STRIDE_MAX as usize];
    let all = &mut all[..stride * CUT_KINDS as usize];
    for (k, one) in all.chunks_exact_mut(stride).enumerate() {
        if let Ok(at) = usize::try_from(c.at_dither) {
            one[at..at + 4].copy_from_slice(&c.dither[k].to_le_bytes());
        }
        if let Ok(at) = usize::try_from(c.at_env) {
            one[at..at + 4].copy_from_slice(&cut_env(k as i32).to_le_bytes());
        }
    }
    let all: &[u8] = all;
    answered(encoded::record(|e| e.update_buffer(c.cuts, 0, all)), 0, out);
}

/// Records `image`'s queued `layers` cleared to `depth`: sorted in place, duplicates dropped, one transfer
/// clear per contiguous run (a layered attachment would clear every layer, fresh ones too, so these cannot be a
/// pass's own clear -- but they need as many clears as they have gaps, not one per layer). `IDLE` with no layer;
/// `FAILED` for a null image or a negative layer.
pub fn record_clears(image: ImageId, layers: &mut [i32], depth: f32, out: &mut LayersOut) {
    *out = LayersOut { status: status::FAILED, ..LayersOut::default() };
    if image.is_null() || layers.iter().any(|&l| l < 0) {
        return;
    }
    if layers.is_empty() {
        out.status = status::IDLE;
        return;
    }
    layers.sort_unstable();
    let layers: &[i32] = layers;
    let mut runs = 0i32;
    let recorded = encoded::record(|e| {
        let mut open: Option<(i32, i32)> = None;
        for &l in layers {
            let (first, count) = open.unwrap_or((0, 0));
            match clear_step(open.is_some(), first, count, l) {
                CLEAR_SAME => {}
                CLEAR_GROW => open = Some((first, count + 1)),
                _ => {
                    if open.is_some() {
                        e.clear_depth_layers(ClearDepthCmd { image, first, layers: count, depth });
                        runs += 1;
                    }
                    open = Some((l, 1));
                }
            }
        }
        if let Some((first, count)) = open {
            e.clear_depth_layers(ClearDepthCmd { image, first, layers: count, depth });
            runs += 1;
        }
    });
    answered(recorded, runs, out);
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use cx_vk::execute::stream::{Cmd, Reader};

    use super::*;
    use crate::TEST_SERIAL;

    fn taken(out: &LayersOut) -> Vec<u64> {
        let mut words = vec![0u64; out.bytes as usize / 8];
        if out.bytes > 0 {
            assert!(encoded::take(bytemuck::cast_slice_mut(&mut words)));
        }
        words
    }

    fn clears(words: &[u64]) -> Vec<(u32, i32, i32, f32)> {
        let mut r = Reader::new(bytemuck::cast_slice(words)).unwrap();
        let mut v = Vec::new();
        while let Some(c) = r.next().unwrap() {
            match c {
                Cmd::ClearDepthLayers(c) => v.push((c.image.0, c.first, c.layers, c.depth)),
                other => panic!("only clears are recorded, got {other:?}"),
            }
        }
        v
    }

    #[test]
    fn stale_layers_clear_once_per_contiguous_run() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let mut layers = [9, 1, 0, 5, 2, 6, 5];
        let mut out = LayersOut::default();
        record_clears(ImageId(7), &mut layers, 1.0, &mut out);
        assert_eq!((out.status, out.runs), (status::RECORDED, 3));
        assert_eq!(clears(&taken(&out)), [(7, 0, 3, 1.0), (7, 5, 2, 1.0), (7, 9, 1, 1.0)]);
    }

    #[test]
    fn one_layer_is_one_clear() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = LayersOut::default();
        record_clears(ImageId(3), &mut [4], 1.0, &mut out);
        assert_eq!(clears(&taken(&out)), [(3, 4, 1, 1.0)]);
    }

    #[test]
    fn no_layer_records_nothing_and_a_bad_one_fails() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = LayersOut::default();
        record_clears(ImageId(3), &mut [], 1.0, &mut out);
        assert_eq!((out.status, out.bytes), (status::IDLE, 0));
        record_clears(ImageId(3), &mut [2, -1], 1.0, &mut out);
        assert_eq!((out.status, out.bytes), (status::FAILED, 0));
        record_clears(ImageId::NULL, &mut [2], 1.0, &mut out);
        assert_eq!(out.status, status::FAILED);
    }

    #[test]
    fn cut_blocks_carry_each_kinds_dither_and_the_env_flag() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let c = CasterCuts { cuts: BufferId(40), stride: 32, at_dither: 4, at_env: 12, dither: [2, 3, 4, 5] };
        let mut out = LayersOut::default();
        record_cuts(&c, &mut out);
        assert_eq!(out.status, status::RECORDED);
        let words = taken(&out);
        let mut r = Reader::new(bytemuck::cast_slice(&words)).unwrap();
        let Some(Cmd::UpdateBuffer { head, bytes }) = r.next().unwrap() else { panic!("one update") };
        assert!(r.next().unwrap().is_none());
        assert_eq!((head.buffer, head.offset), (BufferId(40), 0));
        let mut want = [0u8; 128];
        for (k, d) in [2i32, 3, 4, 5].into_iter().enumerate() {
            want[k * 32 + 4..k * 32 + 8].copy_from_slice(&d.to_le_bytes());
        }
        for k in [0, 1] {
            want[k * 32 + 12..k * 32 + 16].copy_from_slice(&1i32.to_le_bytes());
        }
        assert_eq!(&bytes[..128], &want);
    }

    #[test]
    fn a_solid_only_block_is_zero_and_a_bad_layout_fails() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = LayersOut::default();
        record_cuts(&CasterCuts { cuts: BufferId(40), stride: 16, at_dither: -1, at_env: -1, dither: [1; 4] }, &mut out);
        let words = taken(&out);
        let mut r = Reader::new(bytemuck::cast_slice(&words)).unwrap();
        let Some(Cmd::UpdateBuffer { bytes, .. }) = r.next().unwrap() else { panic!("one update") };
        assert!(bytes[..64].iter().all(|&b| b == 0));
        for bad in [
            CasterCuts { cuts: BufferId::NULL, stride: 16, at_dither: -1, at_env: -1, dither: [0; 4] },
            CasterCuts { cuts: BufferId(40), stride: 8, at_dither: -1, at_env: -1, dither: [0; 4] },
            CasterCuts { cuts: BufferId(40), stride: 8192, at_dither: -1, at_env: -1, dither: [0; 4] },
            CasterCuts { cuts: BufferId(40), stride: 16, at_dither: 13, at_env: -1, dither: [0; 4] },
        ] {
            record_cuts(&bad, &mut out);
            assert_eq!((out.status, out.bytes), (status::FAILED, 0), "{bad:?}");
        }
    }

    #[test]
    fn the_clears_cover_exactly_the_queued_layers_once_with_a_gap_between_runs() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        const SPAN: usize = 24;
        // out of order, duplicated, a gap, and a run reaching the last layer: the shapes a cube pool queues
        let cases: [&[i32]; 6] = [&[], &[5], &[3, 1, 2, 0], &[7, 7, 8], &[0, 1, 4, 5, 6, 23], &[23, 0, 12, 11, 13]];
        for input in cases {
            let mut layers = input.to_vec();
            let mut out = LayersOut::default();
            record_clears(ImageId(9), &mut layers, 1.0, &mut out);
            let runs = clears(&taken(&out));
            assert_eq!(out.runs as usize, runs.len());
            let mut cleared = [false; SPAN];
            let mut end = -1i32;
            for &(_, first, count, _) in &runs {
                assert!(count > 0 && first > end, "{input:?}: runs ascend with a gap between them");
                for l in first..first + count {
                    assert!(!core::mem::replace(&mut cleared[l as usize], true), "{input:?}: layer {l} cleared twice");
                }
                end = first + count;
            }
            for (l, &c) in cleared.iter().enumerate() {
                assert_eq!(c, input.contains(&(l as i32)), "{input:?}: layer {l}");
            }
        }
    }
}
