//! Pure-Rust `CNWCObject::ShowFloatyText` hook capturing damage numbers and
//! combat-text banners into `CombatTextService` (`managed/Services/CombatText/CombatTextService.cs`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::services::combat_text::{FloatyKind, is_damage_font};

use crate::engine::abi::VectorArg;
use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::ShowFloatyTextFn;
use crate::engine::engine_gen::views::CNWCObject;
use crate::runtime::knobs::KnobRef;
use crate::platform::native::{MAX_EXO_LEN, read_exo_bytes};
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, require_syms, store_opt_fn, store_trampoline};
use crate::services::hud::nameplate;

/// Managed callback banking one captured floaty element into `FloatyTable`.
pub type NoteFloatyCb = unsafe extern "C" fn(
    obj_id: u32,
    kind: u8,
    body_ptr: *const u8,
    body_len: usize,
    r: f32,
    g: f32,
    b: f32,
);

static K_ENABLED: KnobRef = KnobRef::new(b"combattext.enabled");

static ARMED: AtomicBool = AtomicBool::new(false);
static ORIG_SHOW_FLOATY: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NOTE_FLOATY_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

const REQUIRED_SYMS: &[SymId] = &[SymId::ShowFloatyText, SymId::ExoStringDtor];

/// Floaty body byte cap: vanilla floaty text is one short line (a damage roll, a feat name, a scripted
/// `FloatingTextStringOnCreature` message), so 1 KiB is far above real content. The body is Latin-1, so
/// any byte is a character boundary.
const MAX_FLOATY_BYTES: usize = 1024;

/// The floaty body behind the by-value `CExoString` at `text`, cut at `MAX_FLOATY_BYTES`.
///
/// # Safety
/// `text` is 0 or points to a readable `CExoString`.
unsafe fn floaty_body<'a>(text: isize) -> &'a [u8] {
    if text == 0 {
        return &[];
    }
    unsafe { read_exo_bytes(core::ptr::with_exposed_provenance::<u8>(text as usize), MAX_FLOATY_BYTES).0 }
}

/// Install the `CNWCObject::ShowFloatyText` hook.
pub fn init(ctx: &mut HostContext<'_>, note_cb: Option<NoteFloatyCb>) -> bool {
    store_opt_fn(&NOTE_FLOATY_CB, note_cb);

    if !require_syms(ctx, REQUIRED_SYMS, "CombatTextService") {
        return false;
    }

    let ok = store_trampoline(
        &ORIG_SHOW_FLOATY,
        ctx.hooks.install_sym(
            SymId::ShowFloatyText,
            on_show_floaty_text as *const () as usize as isize,
        ),
    );
    if !ok {
        ctx.log.info(
            "CombatTextService: standing down (ShowFloatyText unresolved) -- vanilla damage numbers and combat text draw as they always did",
        );
        return false;
    }

    ARMED.store(true, Ordering::Release);
    ctx.log
        .info("CombatTextService: armed (vanilla floaty text swallowed at ShowFloatyText)");
    true
}

/// Whether `ShowFloatyText` is armed.
#[inline]
pub fn armed() -> bool {
    ARMED.load(Ordering::Acquire)
}

unsafe extern "C" fn on_show_floaty_text(
    self_ptr: isize,
    text: isize,
    colour_arg: VectorArg,
    font: isize,
    background: i32,
) {
    // Win64: read colour BEFORE forwarding to the original (callee owns the caller-made copy).
    let colour = unsafe { colour_arg.value() };

    if !ARMED.load(Ordering::Acquire)
        || !K_ENABLED.bool_or(true)
        || self_ptr == 0
        || !nameplate::suppressing()
        || unsafe { CNWCObject::new(self_ptr).bubble().is_null() }
    {
        if let Some(orig) = unsafe { read_trampoline::<ShowFloatyTextFn>(&ORIG_SHOW_FLOATY) } {
            unsafe { orig(self_ptr, text, colour_arg, font, background) };
        }
        return;
    }

    nameplate::unfreeze_anchor(self_ptr);

    let body_slice = unsafe { floaty_body(text) };
    let (font_slice, _) = if font != 0 {
        unsafe {
            read_exo_bytes(
                core::ptr::with_exposed_provenance::<u8>(font as usize),
                MAX_EXO_LEN,
            )
        }
    } else {
        (&[][..], false)
    };

    let kind = if is_damage_font(font_slice) {
        FloatyKind::Damage as u8
    } else {
        FloatyKind::Banner as u8
    };

    if !body_slice.is_empty() {
        let obj_id = nameplate::id_of(self_ptr);
        if let Some(cb) = unsafe { read_trampoline::<NoteFloatyCb>(&NOTE_FLOATY_CB) } {
            unsafe {
                cb(
                    obj_id,
                    kind,
                    body_slice.as_ptr(),
                    body_slice.len(),
                    colour.x,
                    colour.y,
                    colour.z,
                )
            };
        }
    }

    // CRITICAL Win64 ABI: when swallowing `ShowFloatyText`, the skipped callee owned both by-value
    // `CExoString` copies (`text` and `font`) and must run their destructors.
    #[cfg(target_os = "windows")]
    {
        if text != 0 {
            unsafe {
                crate::platform::native::destroy_exo_string(core::ptr::with_exposed_provenance_mut(
                    text as usize,
                ))
            };
        }
        if font != 0 {
            unsafe {
                crate::platform::native::destroy_exo_string(core::ptr::with_exposed_provenance_mut(
                    font as usize,
                ))
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::AtomicU32;

    static FWD_CALLS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn fake_orig(
        _self_ptr: isize,
        _text: isize,
        _colour: VectorArg,
        _font: isize,
        _bg: i32,
    ) {
        FWD_CALLS.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn unarmed_or_null_self_forwards_to_original() {
        ARMED.store(false, Ordering::Release);
        FWD_CALLS.store(0, Ordering::SeqCst);
        ORIG_SHOW_FLOATY.store(fake_orig as *const () as *mut c_void, Ordering::Release);

        let c = crate::engine::abi::Vec3 {
            x: 1.0,
            y: 0.5,
            z: 0.25,
        };
        let arg = unsafe { VectorArg::of(&c) };
        unsafe { on_show_floaty_text(0, 0, arg, 0, 0) };
        assert_eq!(FWD_CALLS.load(Ordering::SeqCst), 1);

        ARMED.store(true, Ordering::Release);
        unsafe { on_show_floaty_text(0, 0, arg, 0, 0) };
        assert_eq!(FWD_CALLS.load(Ordering::SeqCst), 2);
        ARMED.store(false, Ordering::Release);
    }

    #[test]
    fn floaty_body_is_cut_at_the_cap() {
        #[repr(C)]
        struct Exo {
            buf: *const u8,
            len: u32,
        }
        let long = alloc::vec![b'x'; MAX_FLOATY_BYTES * 8];
        let exo = Exo { buf: long.as_ptr(), len: long.len() as u32 };
        let body = unsafe { floaty_body(core::ptr::from_ref(&exo).expose_provenance() as isize) };
        assert_eq!(body.len(), MAX_FLOATY_BYTES);
        let short = Exo { buf: b"12".as_ptr(), len: 2 };
        let body = unsafe { floaty_body(core::ptr::from_ref(&short).expose_provenance() as isize) };
        assert_eq!(body, b"12");
        assert!(unsafe { floaty_body(0) }.is_empty());
    }
}
