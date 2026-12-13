//! Verus-verified pure `#![no_std]` core for `NullGl` (`managed/Graphics/NullGl*.cs`):
//! - Vulkan/Alloy present refusal classification (`alloy_present_refusal_code`)
//! - SDL window flag rewriting for Vulkan (`window_flags_for_vulkan`)
//! - GL integer query table (`int_query`)
//! - Wrapping GL object name generator (`NameGen`, `1..NAME_CEILING`)
//! - Pixel unpack stride, extent, and RGBA8 widening (`pixel_src_bpp`, `unpack_row_stride`,
//!   `unpack_src_extent`, `unpack_to_rgba8`)
//! - Active texture unit clamping, shader-status pname check, and bottom-up snapshot row packing.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// SDL window flags: GL requested by engine vs Vulkan taken by NullGl.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WINDOW_OPENGL: u32 = 0x0000_0002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_WINDOW_VULKAN: u32 = 0x1000_0000;

/// Non-null opaque token returned by `SDL_GL_CreateContext` when NullGl is active.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTEXT_TOKEN: usize = 0xC0DE;

/// Refusal codes returned by `alloy_present_refusal_code`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSAL_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSAL_RENDERER_OFF: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSAL_ALLOY_NOT_ARMED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSAL_GUI_NOT_ARMED: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSAL_SCREEN_NOT_ARMED: u8 = 4;

/// Maximum texture binding units tracked by the GL stubs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_UNITS: usize = 32;

/// First name handed out by `CX.Alloy.VkTextures`: stub names stay strictly below this.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NAME_CEILING: u32 = 0x4000_0000;

/// Aurora's `textureFormatTranslationTable` entry for `GL_RGB` unsigned-byte snapshots.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AURORA_RGB: i32 = 1;

/// `FramePhase::PrePresent` ordinal (`Start = 0`, `PrePresent = 1`, `PostPresent = 2`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_PHASE_PRE_PRESENT: usize = 1;

/// PrePresent priority for `NullGl.snapshot` (after every writer of the screen).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SNAPSHOT_PHASE: i32 = 95;

// GL enums handled by the stubs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_TEXTURE_2D: u32 = 0x0DE1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_TEXTURE0: u32 = 0x84C0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_UNSIGNED_BYTE: u32 = 0x1401;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_RED: u32 = 0x1903;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_ALPHA: u32 = 0x1906;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_RGB: u32 = 0x1907;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_RGBA: u32 = 0x1908;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_LUMINANCE: u32 = 0x1909;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_LUMINANCE_ALPHA: u32 = 0x190A;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_BGR: u32 = 0x80E0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_BGRA: u32 = 0x80E1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_RG: u32 = 0x8227;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_UNPACK_ALIGNMENT: u32 = 0x0CF5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_UNPACK_ROW_LENGTH: u32 = 0x0CF2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_TEXTURE_WRAP_S: u32 = 0x2802;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_TEXTURE_WRAP_T: u32 = 0x2803;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_NEAREST_MIPMAP_LINEAR: i32 = 0x2702;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_LINEAR: i32 = 0x2601;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_REPEAT: i32 = 0x2901;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_VENDOR: u32 = 0x1F00;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_RENDERER: u32 = 0x1F01;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_VERSION: u32 = 0x1F02;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_EXTENSIONS: u32 = 0x1F03;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_SHADING_LANGUAGE_VERSION: u32 = 0x8B8C;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_COMPILE_STATUS: u32 = 0x8B81;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_LINK_STATUS: u32 = 0x8B82;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_VALIDATE_STATUS: u32 = 0x8B83;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_ALREADY_SIGNALED: u32 = 0x911A;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_INVALID_INDEX: u32 = 0xFFFF_FFFF;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_COLOR_CLEAR_VALUE: u32 = 0x0C22;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_MAX_TEXTURE_MAX_ANISOTROPY: u32 = 0x84FF;

// Integer query enum keys (matching NullGl.Stubs.cs::IntQuery byte-for-byte).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_NUM_EXTENSIONS: u32 = 0x821D;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_MAJOR_VERSION: u32 = 0x821B;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_MINOR_VERSION: u32 = 0x821C;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_CONTEXT_PROFILE_MASK: u32 = 0x9126;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_MAX_SAMPLES: u32 = 0x8D57;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_MAX_TEXTURE_SIZE: u32 = 0x0D33;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_UNIFORM_BUFFER_OFFSET_ALIGNMENT: u32 = 0x8A34;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_STENCIL_BITS: u32 = 0x0D57;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_MAX_ELEMENTS_VERTICES: u32 = 0x80E8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_MAX_ELEMENTS_INDICES: u32 = 0x80E9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_MAX_TEXTURE_IMAGE_UNITS: u32 = 0x8872;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS: u32 = 0x8B4D;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_MAX_VERTEX_ATTRIBS: u32 = 0x8869;

// ---------------------------------------------------------------------------
// Data Types
// ---------------------------------------------------------------------------

/// Wrapping GL object name generator staying strictly in `1..NAME_CEILING`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct NameGen {
    pub next_name: u32,
}

impl Default for NameGen {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExNameGen(NameGen);

    pub open spec fn spec_name_gen_wf(g: &NameGen) -> bool {
        1u32 <= g.next_name && g.next_name < NAME_CEILING
    }

    pub open spec fn spec_int_query(pname: u32) -> i32 {
        if pname == GL_NUM_EXTENSIONS { 0 }
        else if pname == GL_MAJOR_VERSION { 4 }
        else if pname == GL_MINOR_VERSION { 6 }
        else if pname == GL_CONTEXT_PROFILE_MASK { 1 }
        else if pname == GL_MAX_SAMPLES { 8 }
        else if pname == GL_MAX_TEXTURE_SIZE { 16384 }
        else if pname == GL_UNIFORM_BUFFER_OFFSET_ALIGNMENT { 256 }
        else if pname == GL_STENCIL_BITS { 8 }
        else if pname == GL_MAX_ELEMENTS_VERTICES { 1_048_576 }
        else if pname == GL_MAX_ELEMENTS_INDICES { 1_048_576 }
        else if pname == GL_MAX_TEXTURE_IMAGE_UNITS { 32 }
        else if pname == GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS { 192 }
        else if pname == GL_MAX_VERTEX_ATTRIBS { 16 }
        else { 0 }
    }

    pub open spec fn spec_pixel_src_bpp(format: u32) -> usize {
        if format == GL_RGBA || format == GL_BGRA { 4usize }
        else if format == GL_RGB || format == GL_BGR { 3usize }
        else if format == GL_RG || format == GL_LUMINANCE_ALPHA { 2usize }
        else if format == GL_RED || format == GL_ALPHA || format == GL_LUMINANCE { 1usize }
        else { 0usize }
    }

    pub open spec fn spec_effective_row_texels(width: usize, row_len: usize) -> usize {
        if row_len > 0 { row_len } else { width }
    }

    pub open spec fn spec_unpack_row_stride(
        width: usize,
        bpp: usize,
        align: usize,
        row_len: usize,
    ) -> int {
        (((spec_effective_row_texels(width, row_len) as int) * (bpp as int) + (align as int) - 1)
            / (align as int))
            * (align as int)
    }
}

// ---------------------------------------------------------------------------
// 1. Present Refusal & Window Flags
// ---------------------------------------------------------------------------

/// Classify why Alloy cannot own Vulkan presentation for this session (`0 = Ok`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= REFUSAL_SCREEN_NOT_ARMED,
        (r == REFUSAL_OK) <==> (renderer_on && alloy_armed && gui_armed && screen_armed),
        !renderer_on ==> r == REFUSAL_RENDERER_OFF,
        (renderer_on && !alloy_armed) ==> r == REFUSAL_ALLOY_NOT_ARMED,
        (renderer_on && alloy_armed && !gui_armed) ==> r == REFUSAL_GUI_NOT_ARMED,
        (renderer_on && alloy_armed && gui_armed && !screen_armed) ==> r == REFUSAL_SCREEN_NOT_ARMED,
))]
pub const fn alloy_present_refusal_code(
    renderer_on: bool,
    alloy_armed: bool,
    gui_armed: bool,
    screen_armed: bool,
) -> u8 {
    if !renderer_on {
        REFUSAL_RENDERER_OFF
    } else if !alloy_armed {
        REFUSAL_ALLOY_NOT_ARMED
    } else if !gui_armed {
        REFUSAL_GUI_NOT_ARMED
    } else if !screen_armed {
        REFUSAL_SCREEN_NOT_ARMED
    } else {
        REFUSAL_OK
    }
}

/// Rewrite SDL window creation flags: strip `SDL_WINDOW_OPENGL` and set `SDL_WINDOW_VULKAN`
/// when NullGl is active; leave unchanged otherwise.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !active ==> r == flags,
        active ==> r == ((flags & !SDL_WINDOW_OPENGL) | SDL_WINDOW_VULKAN),
        active ==> (r & SDL_WINDOW_OPENGL) == 0u32,
        active ==> (r & SDL_WINDOW_VULKAN) == SDL_WINDOW_VULKAN,
))]
pub const fn window_flags_for_vulkan(flags: u32, active: bool) -> u32 {
    if active {
        let out = (flags & !SDL_WINDOW_OPENGL) | SDL_WINDOW_VULKAN;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(SDL_WINDOW_OPENGL == 0x0000_0002u32);
            assert(SDL_WINDOW_VULKAN == 0x1000_0000u32);
            assert(!0x0000_0002u32 == 0xFFFF_FFFDu32) by (bit_vector);
            assert((((flags & 0xFFFF_FFFDu32) | 0x1000_0000u32) & 0x0000_0002u32) == 0u32)
                by (bit_vector);
            assert((((flags & 0xFFFF_FFFDu32) | 0x1000_0000u32) & 0x1000_0000u32) == 0x1000_0000u32)
                by (bit_vector);
        }
        out
    } else {
        flags
    }
}

// ---------------------------------------------------------------------------
// 2. GL Integer Queries & Wrapping Name Generator
// ---------------------------------------------------------------------------

/// Integer queries answered by the GL stubs (`NullGl.Stubs.cs::IntQuery`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_int_query(pname),
        r >= 0,
))]
pub const fn int_query(pname: u32) -> i32 {
    match pname {
        GL_NUM_EXTENSIONS => 0,
        GL_MAJOR_VERSION => 4,
        GL_MINOR_VERSION => 6,
        GL_CONTEXT_PROFILE_MASK => 1,
        GL_MAX_SAMPLES => 8,
        GL_MAX_TEXTURE_SIZE => 16384,
        GL_UNIFORM_BUFFER_OFFSET_ALIGNMENT => 256,
        GL_STENCIL_BITS => 8,
        GL_MAX_ELEMENTS_VERTICES => 1_048_576,
        GL_MAX_ELEMENTS_INDICES => 1_048_576,
        GL_MAX_TEXTURE_IMAGE_UNITS => 32,
        GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS => 192,
        GL_MAX_VERTEX_ATTRIBS => 16,
        _ => 0,
    }
}

/// Start a new GL stub name generator at `1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_name_gen_wf(&r),
        r.next_name == 1u32,
))]
pub fn new_name_gen() -> NameGen {
    NameGen { next_name: 1 }
}

impl NameGen {
    /// Start a new GL stub name generator at `1`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self { next_name: 1 }
    }

    /// Issue the next GL stub name in `1..NAME_CEILING` and report whether it hit `NAME_CEILING - 1`
    /// and wrapped back to `1`. Self-heals out-of-range inputs so `0` and `>= NAME_CEILING` are never returned.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            1u32 <= r.0 && r.0 < NAME_CEILING,
            spec_name_gen_wf(final(self)),
            r.1 <==> (r.0 == NAME_CEILING - 1u32),
            spec_name_gen_wf(old(self)) ==> r.0 == old(self).next_name,
            r.1 ==> final(self).next_name == 1u32,
            !r.1 ==> final(self).next_name == r.0 + 1u32,
    ))]
    pub fn next_with_wrap(&mut self) -> (u32, bool) {
        let n = if self.next_name == 0 || self.next_name >= NAME_CEILING {
            1
        } else {
            self.next_name
        };
        let wrapped = n == NAME_CEILING - 1;
        self.next_name = if wrapped { 1 } else { n + 1 };
        (n, wrapped)
    }

    /// Issue the next GL stub name in `1..NAME_CEILING`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            1u32 <= r && r < NAME_CEILING,
            spec_name_gen_wf(final(self)),
            spec_name_gen_wf(old(self)) ==> r == old(self).next_name,
    ))]
    pub fn next_name(&mut self) -> u32 {
        self.next_with_wrap().0
    }
}

// ---------------------------------------------------------------------------
// 3. Texture Unit, Shader Query, Bounds & Snapshot Row Helpers
// ---------------------------------------------------------------------------

/// Map a `GL_TEXTUREi` enum into unit index `0..MAX_UNITS`, or `None` if out of range.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() <==> (GL_TEXTURE0 <= tex_enum && tex_enum < GL_TEXTURE0 + (MAX_UNITS as u32)),
        r.is_some() ==> (r.unwrap() < MAX_UNITS && r.unwrap() == (tex_enum - GL_TEXTURE0) as usize),
))]
pub const fn clamp_active_unit(tex_enum: u32) -> Option<usize> {
    if tex_enum >= GL_TEXTURE0 {
        let delta = tex_enum - GL_TEXTURE0;
        if delta < MAX_UNITS as u32 {
            Some(delta as usize)
        } else {
            None
        }
    } else {
        None
    }
}

/// True iff `glGetShaderiv` / `glGetProgramiv` should answer `1` (GL_TRUE) for `pname`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (pname == GL_COMPILE_STATUS || pname == GL_LINK_STATUS || pname == GL_VALIDATE_STATUS),
))]
pub const fn is_shader_ok_pname(pname: u32) -> bool {
    pname == GL_COMPILE_STATUS || pname == GL_LINK_STATUS || pname == GL_VALIDATE_STATUS
}

/// Normalize `GL_UNPACK_ALIGNMENT` to `{1, 2, 4, 8}` (defaulting to `4` for any other value).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 1 || r == 2 || r == 4 || r == 8,
        (v == 1 || v == 2 || v == 4 || v == 8) ==> r == (v as usize),
        !(v == 1 || v == 2 || v == 4 || v == 8) ==> r == 4,
))]
pub const fn normalize_unpack_align(v: i32) -> usize {
    if v == 1 || v == 2 || v == 4 || v == 8 {
        v as usize
    } else {
        4
    }
}

/// Overflow-safe range test `[at, at + n) <= size` matching `CX.Rhi.Bounds.Inside`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (at >= 0 && n >= 0 && at <= size && n <= size - at),
))]
pub const fn bounds_inside(at: i32, n: i32, size: i32) -> bool {
    at >= 0 && n >= 0 && at <= size && n <= size - at
}

/// Flip vertical row index `y` in an image of height `h` (`h - 1 - y` when `y < h`, else `0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        y < h ==> (r == h - 1 - y && r < h && (h - 1 - r) == y),
        y >= h ==> r == 0,
))]
pub const fn snapshot_flip_row_index(y: usize, h: usize) -> usize {
    if y < h {
        h - 1 - y
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// 4. Pixel Unpack Math & RGBA8 Widening
// ---------------------------------------------------------------------------

/// Source bytes per texel for supported unsigned-byte GL formats (`0` for unsupported formats).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_pixel_src_bpp(format),
        r <= 4,
))]
pub const fn pixel_src_bpp(format: u32) -> usize {
    match format {
        GL_RGBA | GL_BGRA => 4,
        GL_RGB | GL_BGR => 3,
        GL_RG | GL_LUMINANCE_ALPHA => 2,
        GL_RED | GL_ALPHA | GL_LUMINANCE => 1,
        _ => 0,
    }
}

/// Source bytes per texel for an upload `(format, type)` pair; `0` unless `type == GL_UNSIGNED_BYTE`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 4,
        ty != GL_UNSIGNED_BYTE ==> r == 0,
        ty == GL_UNSIGNED_BYTE ==> r == spec_pixel_src_bpp(format),
))]
pub const fn pixel_upload_bpp(format: u32, ty: u32) -> usize {
    if ty != GL_UNSIGNED_BYTE {
        0
    } else {
        pixel_src_bpp(format)
    }
}

/// Overflow-safe GL unpack row stride: `((row_len > 0 ? row_len : width) * bpp + align - 1) / align * align`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (bpp == 0 || align == 0) ==> r.is_none(),
        r.is_some() ==> (
            bpp >= 1
            && align >= 1
            && r.unwrap() % align == 0
            && (r.unwrap() as int) >= (spec_effective_row_texels(width, row_len) as int) * (bpp as int)
            && (r.unwrap() as int) == spec_unpack_row_stride(width, bpp, align, row_len)
        ),
))]
pub const fn unpack_row_stride(
    width: usize,
    bpp: usize,
    align: usize,
    row_len: usize,
) -> Option<usize> {
    if bpp == 0 || align == 0 {
        return None;
    }
    let texels = if row_len > 0 { row_len } else { width };
    if texels > usize::MAX / bpp {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((texels as int) * (bpp as int) <= (usize::MAX as int)) by (nonlinear_arith)
            requires bpp >= 1, texels <= usize::MAX / bpp;
    }
    let raw = texels * bpp;
    let pad = align - 1;
    if raw > usize::MAX - pad {
        return None;
    }
    let padded = raw + pad;
    let blocks = padded / align;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((blocks as int) * (align as int) <= (padded as int)) by (nonlinear_arith)
            requires align >= 1, blocks == padded / align;
        assert((blocks as int) * (align as int) >= (raw as int)) by (nonlinear_arith)
            requires align >= 1, pad == align - 1, padded == raw + pad, blocks == padded / align;
        vstd::arithmetic::div_mod::lemma_mod_multiples_basic(blocks as int, align as int);
    }
    Some(blocks * align)
}

/// Overflow-safe total byte extent read by a `width x height` upload:
/// `(height - 1) * unpack_row_stride(width, bpp, align, row_len) + width * bpp` (or `0` when empty).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (bpp == 0 || align == 0) ==> r.is_none(),
        (bpp >= 1 && align >= 1 && (width == 0 || height == 0)) ==> r == Some(0usize),
        (r.is_some() && width > 0 && height > 0) ==> (
            bpp >= 1
            && align >= 1
            && (r.unwrap() as int) == ((height - 1) as int) * spec_unpack_row_stride(width, bpp, align, row_len) + (width as int) * (bpp as int)
        ),
))]
pub const fn unpack_src_extent(
    width: usize,
    height: usize,
    bpp: usize,
    align: usize,
    row_len: usize,
) -> Option<usize> {
    if bpp == 0 || align == 0 {
        return None;
    }
    if width == 0 || height == 0 {
        return Some(0);
    }
    let stride = match unpack_row_stride(width, bpp, align, row_len) {
        Some(s) => s,
        None => return None,
    };
    if width > usize::MAX / bpp {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((width as int) * (bpp as int) <= (usize::MAX as int)) by (nonlinear_arith)
            requires bpp >= 1, width <= usize::MAX / bpp;
    }
    let last_row = width * bpp;
    let prev_rows = height - 1;
    if stride > 0 && prev_rows > usize::MAX / stride {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((prev_rows as int) * (stride as int) <= (usize::MAX as int)) by (nonlinear_arith)
            requires stride == 0 || (stride >= 1 && prev_rows <= usize::MAX / stride);
    }
    let head = prev_rows * stride;
    if head > usize::MAX - last_row {
        return None;
    }
    Some(head + last_row)
}

/// Unpack a `w x h` unsigned-byte GL pixel rectangle with unpack `align`/`row_len` into a
/// tightly packed `dst_w x dst_h` RGBA8 buffer at `(x, y)`. Returns `false` if format, alignment,
/// sub-rect bounds, or buffer lengths are invalid (leaving `dst` untouched on refusal).
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        final(dst).len() == old(dst).len(),
        !ok ==> final(dst)@ == old(dst)@,
        (spec_pixel_src_bpp(format) == 0 || align == 0) ==> !ok,
        (x > dst_w || w > dst_w - x || y > dst_h || h > dst_h - y) ==> !ok,
))]
pub fn unpack_to_rgba8(
    src: &[u8],
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    dst_w: usize,
    dst_h: usize,
    format: u32,
    align: usize,
    row_len: usize,
    dst: &mut [u8],
) -> bool {
    let bpp = pixel_src_bpp(format);
    if bpp == 0 || align == 0 {
        return false;
    }
    if x > dst_w || w > dst_w - x || y > dst_h || h > dst_h - y {
        return false;
    }
    if dst_w > usize::MAX / 4 {
        return false;
    }
    let dst_row_bytes = dst_w * 4;
    if dst_row_bytes > 0 && dst_h > usize::MAX / dst_row_bytes {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((dst_h as int) * (dst_row_bytes as int) <= (usize::MAX as int)) by (nonlinear_arith)
            requires dst_row_bytes == 0 || (dst_row_bytes >= 1 && dst_h <= usize::MAX / dst_row_bytes);
    }
    let dst_total = dst_h * dst_row_bytes;
    if dst.len() < dst_total {
        return false;
    }
    if w == 0 || h == 0 {
        return true;
    }
    let stride = match unpack_row_stride(w, bpp, align, row_len) {
        Some(s) => s,
        None => return false,
    };
    let extent = match unpack_src_extent(w, h, bpp, align, row_len) {
        Some(e) => e,
        None => return false,
    };
    if src.len() < extent {
        return false;
    }

    let mut j: usize = 0;
    while j < h {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= h,
                w >= 1,
                h >= 1,
                1 <= bpp && bpp <= 4,
                bpp == spec_pixel_src_bpp(format),
                x <= dst_w && w <= dst_w - x,
                y <= dst_h && h <= dst_h - y,
                dst_row_bytes == dst_w * 4,
                dst_total == dst_h * dst_row_bytes,
                dst.len() == old(dst).len(),
                dst_total <= dst.len(),
                (extent as int) == ((h - 1) as int) * (stride as int) + (w as int) * (bpp as int),
                extent <= src.len(),
            ]);
            verus_builtin::decreases(h - j);
        });

        #[cfg(verus_keep_ghost)]
        proof! {
            assert((j as int) * (stride as int) <= ((h - 1) as int) * (stride as int)) by (nonlinear_arith)
                requires j < h, stride >= 0;
            assert((j as int) * (stride as int) + (w as int) * (bpp as int) <= (extent as int)) by (nonlinear_arith)
                requires
                    (j as int) * (stride as int) <= ((h - 1) as int) * (stride as int),
                    (extent as int) == ((h - 1) as int) * (stride as int) + (w as int) * (bpp as int);
            assert(((y + j) as int) * (dst_row_bytes as int) + (dst_row_bytes as int) <= (dst_total as int)) by (nonlinear_arith)
                requires
                    y + j < dst_h,
                    dst_row_bytes >= 0,
                    dst_total == dst_h * dst_row_bytes;
        }
        let s_row = j * stride;
        let d_row = (y + j) * dst_row_bytes + x * 4;

        let mut i: usize = 0;
        while i < w {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= w,
                    j < h,
                    w >= 1,
                    1 <= bpp && bpp <= 4,
                    bpp == spec_pixel_src_bpp(format),
                    dst.len() == old(dst).len(),
                    (s_row as int) + (w as int) * (bpp as int) <= (src.len() as int),
                    (d_row as int) + (w as int) * 4 <= (dst.len() as int),
                ]);
                verus_builtin::decreases(w - i);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                assert((i as int) * (bpp as int) + (bpp as int) <= (w as int) * (bpp as int)) by (nonlinear_arith)
                    requires i < w, bpp >= 1;
                assert((s_row as int) + (i as int) * (bpp as int) + (bpp as int) <= (src.len() as int));
            }
            let s = s_row + i * bpp;
            let d = d_row + i * 4;
            let (r, g, b, a): (u8, u8, u8, u8) = match format {
                GL_RGBA => (src[s], src[s + 1], src[s + 2], src[s + 3]),
                GL_BGRA => (src[s + 2], src[s + 1], src[s], src[s + 3]),
                GL_RGB => (src[s], src[s + 1], src[s + 2], 255),
                GL_BGR => (src[s + 2], src[s + 1], src[s], 255),
                GL_RG => (src[s], src[s + 1], 0, 255),
                GL_LUMINANCE_ALPHA => {
                    let l = src[s];
                    (l, l, l, src[s + 1])
                }
                GL_LUMINANCE => {
                    let l = src[s];
                    (l, l, l, 255)
                }
                GL_ALPHA => (0, 0, 0, src[s]),
                _ => (src[s], 0, 0, 255),
            };
            dst[d] = r;
            dst[d + 1] = g;
            dst[d + 2] = b;
            dst[d + 3] = a;
            i += 1;
        }
        j += 1;
    }
    true
}

/// 4-byte aligned GL_RGB row stride for snapshot readback: `(w * 3 + 3) & !3`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (r.unwrap() % 4 == 0 && (r.unwrap() as int) >= (w as int) * 3),
))]
pub const fn snapshot_rgb_row_stride(w: usize) -> Option<usize> {
    unpack_row_stride(w, 3, 4, 0)
}

/// Pack a top-down `cw x ch` RGBA8/BGRA8 readback into bottom-up 4-byte-padded `GL_RGB` rows
/// of width `dst_w` and height `dst_h` (`NullGl.Snapshot.cs::ReadScreen`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        final(dst).len() == old(dst).len(),
        !ok ==> final(dst)@ == old(dst)@,
        (cw > dst_w || ch > dst_h) ==> !ok,
))]
pub fn snapshot_pack_rgb_bottom_up(
    rgba: &[u8],
    cw: usize,
    ch: usize,
    dst_w: usize,
    dst_h: usize,
    bgra_src: bool,
    dst: &mut [u8],
) -> bool {
    if cw > dst_w || ch > dst_h {
        return false;
    }
    let stride = match snapshot_rgb_row_stride(dst_w) {
        Some(s) => s,
        None => return false,
    };
    if stride > 0 && dst_h > usize::MAX / stride {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((dst_h as int) * (stride as int) <= (usize::MAX as int)) by (nonlinear_arith)
            requires stride == 0 || (stride >= 1 && dst_h <= usize::MAX / stride);
    }
    let dst_total = dst_h * stride;
    if dst.len() < dst_total {
        return false;
    }
    if cw > usize::MAX / 4 {
        return false;
    }
    let src_row_bytes = cw * 4;
    if src_row_bytes > 0 && ch > usize::MAX / src_row_bytes {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((ch as int) * (src_row_bytes as int) <= (usize::MAX as int)) by (nonlinear_arith)
            requires src_row_bytes == 0 || (src_row_bytes >= 1 && ch <= usize::MAX / src_row_bytes);
    }
    let src_total = ch * src_row_bytes;
    if rgba.len() < src_total {
        return false;
    }
    if cw == 0 || ch == 0 {
        return true;
    }

    let r_off: usize = if bgra_src { 2 } else { 0 };
    let b_off: usize = if bgra_src { 0 } else { 2 };

    let mut j: usize = 0;
    while j < ch {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= ch,
                cw >= 1 && ch >= 1,
                cw <= dst_w && ch <= dst_h,
                stride >= dst_w * 3,
                dst_total == dst_h * stride,
                dst.len() == old(dst).len(),
                dst_total <= dst.len(),
                src_row_bytes == cw * 4,
                src_total == ch * src_row_bytes,
                src_total <= rgba.len(),
                r_off <= 2 && b_off <= 2,
            ]);
            verus_builtin::decreases(ch - j);
        });
        let src_y = snapshot_flip_row_index(j, ch);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((j as int) * (stride as int) + (stride as int) <= (dst_total as int)) by (nonlinear_arith)
                requires j < dst_h, stride >= 0, dst_total == dst_h * stride;
            assert((src_y as int) * (src_row_bytes as int) + (src_row_bytes as int) <= (src_total as int)) by (nonlinear_arith)
                requires src_y < ch, src_row_bytes >= 0, src_total == ch * src_row_bytes;
        }
        let d_row = j * stride;
        let s_row = src_y * src_row_bytes;

        let mut i: usize = 0;
        while i < cw {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= cw,
                    cw >= 1,
                    dst.len() == old(dst).len(),
                    (d_row as int) + (cw as int) * 3 <= (dst.len() as int),
                    (s_row as int) + (cw as int) * 4 <= (rgba.len() as int),
                    r_off <= 2 && b_off <= 2,
                ]);
                verus_builtin::decreases(cw - i);
            });
            let s = s_row + i * 4;
            let d = d_row + i * 3;
            dst[d] = rgba[s + r_off];
            dst[d + 1] = rgba[s + 1];
            dst[d + 2] = rgba[s + b_off];
            i += 1;
        }
        j += 1;
    }
    true
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusal_codes_match_precedence() {
        assert_eq!(alloy_present_refusal_code(true, true, true, true), REFUSAL_OK);
        assert_eq!(alloy_present_refusal_code(false, false, false, false), REFUSAL_RENDERER_OFF);
        assert_eq!(alloy_present_refusal_code(false, true, true, true), REFUSAL_RENDERER_OFF);
        assert_eq!(alloy_present_refusal_code(true, false, true, true), REFUSAL_ALLOY_NOT_ARMED);
        assert_eq!(alloy_present_refusal_code(true, true, false, true), REFUSAL_GUI_NOT_ARMED);
        assert_eq!(alloy_present_refusal_code(true, true, true, false), REFUSAL_SCREEN_NOT_ARMED);
    }

    #[test]
    fn window_flags_strip_gl_and_set_vulkan_only_when_active() {
        let base = 0x0000_0020 | SDL_WINDOW_OPENGL;
        assert_eq!(window_flags_for_vulkan(base, false), base);
        let vk = window_flags_for_vulkan(base, true);
        assert_eq!(vk & SDL_WINDOW_OPENGL, 0);
        assert_eq!(vk & SDL_WINDOW_VULKAN, SDL_WINDOW_VULKAN);
        assert_eq!(vk & 0x0000_0020, 0x0000_0020);
    }

    #[test]
    fn int_query_table_matches_stubs() {
        assert_eq!(int_query(GL_NUM_EXTENSIONS), 0);
        assert_eq!(int_query(GL_MAJOR_VERSION), 4);
        assert_eq!(int_query(GL_MINOR_VERSION), 6);
        assert_eq!(int_query(GL_CONTEXT_PROFILE_MASK), 1);
        assert_eq!(int_query(GL_MAX_SAMPLES), 8);
        assert_eq!(int_query(GL_MAX_TEXTURE_SIZE), 16384);
        assert_eq!(int_query(GL_UNIFORM_BUFFER_OFFSET_ALIGNMENT), 256);
        assert_eq!(int_query(GL_STENCIL_BITS), 8);
        assert_eq!(int_query(GL_MAX_ELEMENTS_VERTICES), 1 << 20);
        assert_eq!(int_query(GL_MAX_ELEMENTS_INDICES), 1 << 20);
        assert_eq!(int_query(GL_MAX_TEXTURE_IMAGE_UNITS), 32);
        assert_eq!(int_query(GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS), 192);
        assert_eq!(int_query(GL_MAX_VERTEX_ATTRIBS), 16);
        assert_eq!(int_query(0xDEAD_BEEF), 0);
    }

    #[test]
    fn name_gen_wraps_below_ceiling_and_never_returns_zero() {
        let mut g = NameGen::new();
        assert_eq!(g.next_with_wrap(), (1, false));
        assert_eq!(g.next_with_wrap(), (2, false));
        g.next_name = NAME_CEILING - 1;
        assert_eq!(g.next_with_wrap(), (NAME_CEILING - 1, true));
        assert_eq!(g.next_with_wrap(), (1, false));
        g.next_name = 0;
        assert_eq!(g.next_name(), 1);
        g.next_name = NAME_CEILING;
        assert_eq!(g.next_name(), 1);
    }

    #[test]
    fn unpack_stride_extent_and_rgba8_formats() {
        assert_eq!(pixel_src_bpp(GL_RGBA), 4);
        assert_eq!(pixel_src_bpp(GL_BGRA), 4);
        assert_eq!(pixel_src_bpp(GL_RGB), 3);
        assert_eq!(pixel_src_bpp(GL_BGR), 3);
        assert_eq!(pixel_src_bpp(GL_RG), 2);
        assert_eq!(pixel_src_bpp(GL_LUMINANCE_ALPHA), 2);
        assert_eq!(pixel_src_bpp(GL_RED), 1);
        assert_eq!(pixel_src_bpp(GL_ALPHA), 1);
        assert_eq!(pixel_src_bpp(GL_LUMINANCE), 1);
        assert_eq!(pixel_src_bpp(0x1234), 0);
        assert_eq!(pixel_upload_bpp(GL_RGBA, GL_UNSIGNED_BYTE), 4);
        assert_eq!(pixel_upload_bpp(GL_RGBA, 0x1406), 0);

        assert_eq!(unpack_row_stride(2, 3, 4, 0), Some(8));
        assert_eq!(unpack_row_stride(2, 3, 1, 0), Some(6));
        assert_eq!(unpack_row_stride(2, 3, 4, 5), Some(16));
        assert_eq!(unpack_row_stride(2, 0, 4, 0), None);
        assert_eq!(unpack_row_stride(2, 3, 0, 0), None);
        assert_eq!(unpack_row_stride(usize::MAX, 4, 4, 0), None);
        assert_eq!(unpack_src_extent(2, 2, 3, 4, 0), Some(14));

        // Matches NullGl.SelfCheck.cs exact cases:
        let rgb = [1u8, 2, 3, 4, 5, 6, 0xEE, 0xEE, 7, 8, 9, 10, 11, 12, 0xEE, 0xEE];
        let mut out4 = [0u8; 16];
        assert!(unpack_to_rgba8(&rgb, 0, 0, 2, 2, 2, 2, GL_RGB, 4, 0, &mut out4));
        assert_eq!(
            out4,
            [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255]
        );

        let bgra = [30u8, 20, 10, 40];
        let mut one = [0u8; 8];
        assert!(unpack_to_rgba8(&bgra, 1, 0, 1, 1, 2, 1, GL_BGRA, 4, 0, &mut one));
        assert_eq!(one, [0, 0, 0, 0, 10, 20, 30, 40]);

        let alpha = [77u8];
        assert!(unpack_to_rgba8(&alpha, 0, 0, 1, 1, 1, 1, GL_ALPHA, 1, 0, &mut one));
        assert_eq!(&one[0..4], &[0, 0, 0, 77]);

        // BGR, RG, LUMINANCE_ALPHA, LUMINANCE, RED:
        let bgr = [9u8, 8, 7];
        let mut px = [0u8; 4];
        assert!(unpack_to_rgba8(&bgr, 0, 0, 1, 1, 1, 1, GL_BGR, 1, 0, &mut px));
        assert_eq!(px, [7, 8, 9, 255]);

        let rg = [11u8, 22];
        assert!(unpack_to_rgba8(&rg, 0, 0, 1, 1, 1, 1, GL_RG, 1, 0, &mut px));
        assert_eq!(px, [11, 22, 0, 255]);

        let la = [55u8, 99];
        assert!(unpack_to_rgba8(&la, 0, 0, 1, 1, 1, 1, GL_LUMINANCE_ALPHA, 1, 0, &mut px));
        assert_eq!(px, [55, 55, 55, 99]);

        let lum = [44u8];
        assert!(unpack_to_rgba8(&lum, 0, 0, 1, 1, 1, 1, GL_LUMINANCE, 1, 0, &mut px));
        assert_eq!(px, [44, 44, 44, 255]);

        let red = [66u8];
        assert!(unpack_to_rgba8(&red, 0, 0, 1, 1, 1, 1, GL_RED, 1, 0, &mut px));
        assert_eq!(px, [66, 0, 0, 255]);

        // Out-of-bounds subrect rejected without mutating dst:
        let saved = px;
        assert!(!unpack_to_rgba8(&red, 1, 0, 1, 1, 1, 1, GL_RED, 1, 0, &mut px));
        assert_eq!(px, saved);
    }

    #[test]
    fn units_shader_pnames_and_snapshot_pack() {
        assert_eq!(clamp_active_unit(GL_TEXTURE0), Some(0));
        assert_eq!(clamp_active_unit(GL_TEXTURE0 + 31), Some(31));
        assert_eq!(clamp_active_unit(GL_TEXTURE0 + 32), None);
        assert_eq!(clamp_active_unit(GL_TEXTURE0 - 1), None);

        assert!(is_shader_ok_pname(GL_COMPILE_STATUS));
        assert!(is_shader_ok_pname(GL_LINK_STATUS));
        assert!(is_shader_ok_pname(GL_VALIDATE_STATUS));
        assert!(!is_shader_ok_pname(0x1234));

        assert_eq!(normalize_unpack_align(1), 1);
        assert_eq!(normalize_unpack_align(2), 2);
        assert_eq!(normalize_unpack_align(4), 4);
        assert_eq!(normalize_unpack_align(8), 8);
        assert_eq!(normalize_unpack_align(3), 4);
        assert_eq!(normalize_unpack_align(-1), 4);

        assert_eq!(snapshot_flip_row_index(0, 4), 3);
        assert_eq!(snapshot_flip_row_index(3, 4), 0);
        assert_eq!(snapshot_flip_row_index(4, 4), 0);

        // 2x2 BGRA top-down -> bottom-up 4-byte padded GL_RGB (stride = 8).
        let src = [
            // top row (y=0): px(0,0)=(B=3,G=2,R=1,A=255), px(1,0)=(B=6,G=5,R=4,A=255)
            3u8, 2, 1, 255, 6, 5, 4, 255,
            // bot row (y=1): px(0,1)=(B=9,G=8,R=7,A=255), px(1,1)=(B=12,G=11,R=10,A=255)
            9, 8, 7, 255, 12, 11, 10, 255,
        ];
        let mut dst = [0u8; 16];
        assert!(snapshot_pack_rgb_bottom_up(&src, 2, 2, 2, 2, true, &mut dst));
        // Row 0 of GL_RGB is bottom row of src: (7,8,9), (10,11,12), pad 0, 0
        // Row 1 of GL_RGB is top row of src:    (1,2,3), (4,5,6), pad 0, 0
        assert_eq!(dst, [7, 8, 9, 10, 11, 12, 0, 0, 1, 2, 3, 4, 5, 6, 0, 0]);
    }
}
