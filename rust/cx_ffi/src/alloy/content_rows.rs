//! Content rows for C#: names and values come as places in one run of UTF-16, so a fill is one call.

use cx_core::alloy::db::content_rows::{Override, Uniform, fill};
use cx_core::formats::mtr::Material;

/// What one fill reads beside the material.
pub(crate) struct Words {
    /// Four words a uniform: its name's place and length in the text, its kind and lane. Then four a value an object set: its
    /// name's place and length, and its text's.
    pub head: *const [u32; 4],
    pub uniforms: u32,
    pub overs: u32,
    pub text: *const u16,
    pub text_len: u32,
}

impl Words {
    /// # Safety
    /// `head` must be null or valid for `uniforms + overs` elements for `'a`, `text` null or valid for `text_len`.
    pub unsafe fn read<'a>(self) -> (impl Iterator<Item = Uniform<'a>> + Clone + use<'a>, impl Iterator<Item = Override<'a>> + Clone + use<'a>) {
        unsafe fn list<'a, T>(at: *const T, n: usize) -> &'a [T] {
            if at.is_null() || n == 0 { &[] } else { unsafe { core::slice::from_raw_parts(at, n) } }
        }
        let text: &'a [u16] = unsafe { list(self.text, self.text_len as usize) };
        let word = |at: u32, len: u32| text.get(at as usize..).and_then(|t| t.get(..len as usize)).unwrap_or(&[]);
        let all: &'a [[u32; 4]] = unsafe { list(self.head, self.uniforms as usize + self.overs as usize) };
        let (uniforms, overs) = all.split_at((self.uniforms as usize).min(all.len()));
        (
            uniforms.iter().map(move |&[at, len, kind, lane]| Uniform { name: word(at, len), kind: kind as u8, lane: lane as i32 }),
            overs.iter().map(move |&[at, len, to, n]| Override { name: word(at, len), value: word(to, n) }),
        )
    }
}

/// Fills `lane_count` lanes at `lanes` and the `on_count` entries of their mask at `on` ([`fill`]).
///
/// # Safety
/// `on` and `lanes` must be valid for writes of their counts and apart from each other; `mtr` null or a material that is not
/// given back while this runs; the rest as [`Words::read`] says.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_content_fill(
    on: *mut [u32; 4],
    on_count: u32,
    lanes: *mut [u32; 4],
    lane_count: u32,
    mtr: *const Material,
    head: *const [u32; 4],
    uniforms: u32,
    overs: u32,
    text: *const u16,
    text_len: u32,
) {
    if on.is_null() || lanes.is_null() || on_count == 0 || lane_count == 0 {
        return;
    }
    let (on, lanes) = unsafe {
        (core::slice::from_raw_parts_mut(on, on_count as usize), core::slice::from_raw_parts_mut(lanes, lane_count as usize))
    };
    let (uniforms, overs) = unsafe { Words { head, uniforms, overs, text, text_len }.read() };
    fill(on, lanes, unsafe { mtr.as_ref() }, uniforms, overs);
}
