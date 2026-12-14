//! Engine C ABI value types mirroring `managed/Framework/Engine/*.cs`.

/// Translate a raw vtable symbol address into the vtable pointer stored at offset `+0` of C++ instances
/// (`EngineAbi.Vtbl` in `managed/Framework/Engine/EngineAbi.cs`).
#[inline]
pub fn vtbl(sym: isize) -> isize {
    if sym == 0 {
        0
    } else {
        sym + crate::engine::builds::offset(crate::engine::engine_gen::LayoutId::VtblSymbolHeader)
    }
}

/// Three-float engine `Vector` (`Vec3` in `managed/Framework/Engine/VectorArg.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Engine quaternion in `(w, x, y, z)` layout (`Quat` in `managed/Framework/Engine/Quat.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Quat {
    pub w: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// Engine `Plane` (`AurPlane` in `managed/Framework/Engine/Quat.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AurPlane {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub d: f32,
}

/// Row-major 4x4 float matrix matching `System.Numerics.Matrix4x4` memory layout.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Matrix4x4 {
    pub m: [f32; 16],
}

/// Nuklear `nk_color` (`NkColor` in `managed/Framework/Engine/NuiNkExt.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct NkColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// Nuklear `nk_rect` (`NkRect` in `managed/Framework/Engine/NuiNkExt.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct NkRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Engine `CExoArrayList` header (`ExoArrayRec` in `managed/Framework/Engine/ExoArrayRec.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ExoArrayRec {
    pub items: isize,
    pub count: i32,
    pub alloc: i32,
}

/// Engine 17-byte `CResRef` (`ResRef` in `managed/Framework/Engine/ResRef.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ResRef {
    pub bytes: [u8; 17],
}

impl ResRef {
    pub const CHARS: usize = 16;

    /// Construct from bytes up to first NUL or 16 bytes, optionally ASCII-lowercased.
    pub fn of_bytes(src: &[u8], lower: bool) -> Self {
        let mut r = Self::default();
        let mut i = 0;
        while i < Self::CHARS && i < src.len() && src[i] != 0 {
            let b = src[i];
            r.bytes[i] = if lower && b.is_ascii_uppercase() {
                b + 32
            } else {
                b
            };
            i += 1;
        }
        r
    }

    /// Length before the first NUL terminator, capped at `CHARS`.
    pub fn len(&self) -> usize {
        let mut n = 0;
        while n < Self::CHARS && self.bytes[n] != 0 {
            n += 1;
        }
        n
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// By-value `Vector` ABI wrapper matching Win64 hidden pointer vs SysV SSE lowering.
#[repr(C)]
#[derive(Copy, Clone)]
#[cfg(target_os = "windows")]
pub struct VectorArg {
    pub p: *const Vec3,
}

/// By-value `Vector` ABI wrapper matching Win64 hidden pointer vs SysV SSE lowering.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
#[cfg(not(target_os = "windows"))]
pub struct VectorArg {
    pub v: Vec3,
}

impl VectorArg {
    /// Wrap a caller-owned `Vec3` for an engine call.
    ///
    /// # Safety
    /// On Windows, `p` must remain valid and readable for the call duration. On non-Windows, `p` must be valid for read.
    #[inline]
    pub unsafe fn of(p: *const Vec3) -> Self {
        #[cfg(target_os = "windows")]
        {
            Self { p }
        }
        #[cfg(not(target_os = "windows"))]
        {
            Self { v: unsafe { *p } }
        }
    }

    /// Read the underlying vector value.
    ///
    /// # Safety
    /// On Windows, `self.p` must point to a readable `Vec3`.
    #[inline]
    pub unsafe fn value(&self) -> Vec3 {
        #[cfg(target_os = "windows")]
        {
            unsafe { *self.p }
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.v
        }
    }
}

/// By-value `CResRef` ABI wrapper matching Win64 pointer vs SysV 17-byte stack copy.
#[repr(C)]
#[derive(Copy, Clone)]
#[cfg(target_os = "windows")]
pub struct ResRefArg {
    pub p: *const ResRef,
}

/// By-value `CResRef` ABI wrapper matching Win64 pointer vs SysV 17-byte stack copy.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
#[cfg(not(target_os = "windows"))]
pub struct ResRefArg {
    pub v: ResRef,
}

impl ResRefArg {
    /// Wrap a caller-owned `ResRef` for an engine call.
    ///
    /// # Safety
    /// `p` must be valid to read (and outlive the call on Windows).
    #[inline]
    pub unsafe fn of(p: *const ResRef) -> Self {
        #[cfg(target_os = "windows")]
        {
            Self { p }
        }
        #[cfg(not(target_os = "windows"))]
        {
            Self { v: unsafe { *p } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::size_of;

    #[test]
    fn abi_struct_sizes_match_csharp() {
        assert_eq!(size_of::<Vec3>(), 12);
        assert_eq!(size_of::<Quat>(), 16);
        assert_eq!(size_of::<AurPlane>(), 16);
        assert_eq!(size_of::<Matrix4x4>(), 64);
        assert_eq!(size_of::<NkColor>(), 4);
        assert_eq!(size_of::<NkRect>(), 16);
        assert_eq!(size_of::<ExoArrayRec>(), 16);
        assert_eq!(size_of::<ResRef>(), 17);
        let r = ResRef::of_bytes(b"NWN_Tile_01\0garbage", true);
        assert_eq!(r.len(), 11);
        assert_eq!(&r.bytes[..11], b"nwn_tile_01");
    }
}
