//! OpenAL Soft 1.25.2 as far as the sound core calls it: the constants (`AL/al.h`, `alc.h`, `alext.h`, `efx.h`),
//! the entry points resolved by name, and the ten exports the core stands in for. `AL_APIENTRY` is the platform's
//! C convention on x86-64.

use core::ffi::{CStr, c_char, c_void};

use crate::platform::thread::lib_sym;

/// An `ALCdevice*` or `ALCcontext*`.
pub type Handle = *mut c_void;

/// `ALBUFFERCALLBACKTYPESOFT`: fills `bytes` of `data`, returns how many it wrote.
pub type BufferCallback = unsafe extern "C" fn(user: *mut c_void, data: *mut c_void, bytes: i32) -> i32;

pub const AL_FORMAT_MONO8: i32 = 0x1100;
pub const AL_FORMAT_MONO16: i32 = 0x1101;
pub const AL_FORMAT_STEREO8: i32 = 0x1102;
pub const AL_FORMAT_STEREO16: i32 = 0x1103;
pub const AL_FORMAT_MONO_FLOAT32: i32 = 0x10010;
pub const AL_FORMAT_STEREO_FLOAT32: i32 = 0x10011;
pub const AL_FORMAT_QUAD32: i32 = 0x1206;
pub const AL_FORMAT_51CHN32: i32 = 0x120c;
pub const AL_FORMAT_71CHN32: i32 = 0x1212;
pub const AL_GAIN: i32 = 0x100a;
pub const AL_PITCH: i32 = 0x1003;
pub const AL_POSITION: i32 = 0x1004;
pub const AL_ORIENTATION: i32 = 0x100f;
pub const AL_LOOPING: i32 = 0x1007;
pub const AL_BUFFER: i32 = 0x1009;
pub const AL_SOURCE_RELATIVE: i32 = 0x202;
pub const AL_SAMPLE_OFFSET: i32 = 0x1025;
pub const AL_NO_ERROR: i32 = 0x0;
pub const AL_TRUE: i32 = 0x1;
pub const AL_FALSE: i32 = 0x0;
pub const AL_VERSION: i32 = 0xb002;
pub const AL_RENDERER: i32 = 0xb003;
pub const AL_DIRECT_CHANNELS_SOFT: i32 = 0x1033;
pub const AL_REMIX_UNMATCHED_SOFT: i32 = 0x2;
pub const AL_SOURCE_SPATIALIZE_SOFT: i32 = 0x1214;
pub const AL_SOURCE_RESAMPLER_SOFT: i32 = 0x1212;
pub const AL_NUM_RESAMPLERS_SOFT: i32 = 0x1210;
pub const AL_RESAMPLER_NAME_SOFT: i32 = 0x1213;
pub const AL_DIRECT_FILTER: i32 = 0x20005;
pub const AL_FILTER_NULL: i32 = 0x0;
pub const AL_FILTER_TYPE: i32 = 0x8001;
pub const AL_FILTER_LOWPASS: i32 = 0x1;
pub const AL_LOWPASS_GAIN: i32 = 0x1;
pub const AL_LOWPASS_GAINHF: i32 = 0x2;
pub const AL_EFFECT_TYPE: i32 = 0x8001;
pub const AL_EFFECT_NULL: i32 = 0x0;
pub const AL_EFFECT_EAXREVERB: i32 = 0x8000;
pub const AL_EFFECTSLOT_EFFECT: i32 = 0x1;
pub const AL_EFFECTSLOT_GAIN: i32 = 0x2;
pub const AL_EFFECTSLOT_AUXILIARY_SEND_AUTO: i32 = 0x3;
pub const AL_AUXILIARY_SEND_FILTER: i32 = 0x20006;
pub const AL_EFFECTSLOT_NULL: i32 = 0x0;
pub const AL_EAXREVERB_DENSITY: i32 = 0x1;
pub const AL_EAXREVERB_DIFFUSION: i32 = 0x2;
pub const AL_EAXREVERB_GAIN: i32 = 0x3;
pub const AL_EAXREVERB_GAINHF: i32 = 0x4;
pub const AL_EAXREVERB_GAINLF: i32 = 0x5;
pub const AL_EAXREVERB_DECAY_TIME: i32 = 0x6;
pub const AL_EAXREVERB_DECAY_HFRATIO: i32 = 0x7;
pub const AL_EAXREVERB_DECAY_LFRATIO: i32 = 0x8;
pub const AL_EAXREVERB_REFLECTIONS_GAIN: i32 = 0x9;
pub const AL_EAXREVERB_REFLECTIONS_DELAY: i32 = 0xa;
pub const AL_EAXREVERB_REFLECTIONS_PAN: i32 = 0xb;
pub const AL_EAXREVERB_LATE_REVERB_GAIN: i32 = 0xc;
pub const AL_EAXREVERB_LATE_REVERB_DELAY: i32 = 0xd;
pub const AL_EAXREVERB_LATE_REVERB_PAN: i32 = 0xe;
pub const AL_EAXREVERB_ECHO_TIME: i32 = 0xf;
pub const AL_EAXREVERB_ECHO_DEPTH: i32 = 0x10;
pub const AL_EAXREVERB_MODULATION_TIME: i32 = 0x11;
pub const AL_EAXREVERB_MODULATION_DEPTH: i32 = 0x12;
pub const AL_EAXREVERB_AIR_ABSORPTION_GAINHF: i32 = 0x13;
pub const AL_EAXREVERB_HFREFERENCE: i32 = 0x14;
pub const AL_EAXREVERB_LFREFERENCE: i32 = 0x15;
pub const AL_EAXREVERB_ROOM_ROLLOFF_FACTOR: i32 = 0x16;
pub const AL_EAXREVERB_DECAY_HFLIMIT: i32 = 0x17;
pub const ALC_FREQUENCY: i32 = 0x1007;
pub const ALC_REFRESH: i32 = 0x1008;
pub const ALC_HRTF_SOFT: i32 = 0x1992;
pub const ALC_DONT_CARE_SOFT: i32 = 0x2;
pub const ALC_TRUE: i32 = 0x1;
pub const ALC_FALSE: i32 = 0x0;
pub const ALC_OUTPUT_LIMITER_SOFT: i32 = 0x199a;
pub const ALC_OUTPUT_MODE_SOFT: i32 = 0x19ac;
pub const ALC_ANY_SOFT: i32 = 0x19ad;
pub const ALC_STEREO_BASIC_SOFT: i32 = 0x19ae;
pub const ALC_QUAD_SOFT: i32 = 0x1503;
pub const ALC_SURROUND_5_1_SOFT: i32 = 0x1504;
pub const ALC_SURROUND_6_1_SOFT: i32 = 0x1505;
pub const ALC_SURROUND_7_1_SOFT: i32 = 0x1506;
pub const ALC_ALL_DEVICES_SPECIFIER: i32 = 0x1013;

/// The exports the core stands in for, in the order the host arms them.
pub const SH_BUFFER_DATA: usize = 0;
pub const SH_DELETE_BUFFERS: usize = 1;
pub const SH_SOURCEF: usize = 2;
pub const SH_SOURCE_PLAY: usize = 3;
pub const SH_SOURCE_STOP: usize = 4;
pub const SH_SOURCE_PAUSE: usize = 5;
pub const SH_DELETE_SOURCES: usize = 6;
pub const SH_LISTENERFV: usize = 7;
pub const SH_CREATE_CONTEXT: usize = 8;
pub const SH_MAKE_CONTEXT_CURRENT: usize = 9;
pub const SH_COUNT: usize = 10;

/// The hooked exports' signatures (their originals are the trampolines funchook hands back).
pub type BufferDataFn = unsafe extern "C" fn(buf: u32, format: i32, data: *const c_void, size: i32, freq: i32);
pub type DeleteNamesFn = unsafe extern "C" fn(n: i32, names: *const u32);
pub type SourcefFn = unsafe extern "C" fn(src: u32, param: i32, value: f32);
pub type SourceFn = unsafe extern "C" fn(src: u32);
pub type ListenerfvFn = unsafe extern "C" fn(param: i32, values: *const f32);
pub type CreateContextFn = unsafe extern "C" fn(dev: Handle, attrs: *const i32) -> Handle;
pub type MakeContextCurrentFn = unsafe extern "C" fn(ctx: Handle) -> u8;

/// The OpenAL entry points the core calls by name.
#[derive(Copy, Clone)]
pub struct AlFns {
    /// `alGetSourcei`
    pub get_sourcei: Option<unsafe extern "C" fn(src: u32, param: i32, out: *mut i32)>,
    /// `alGetSourcef`
    pub get_sourcef: Option<unsafe extern "C" fn(src: u32, param: i32, out: *mut f32)>,
    /// `alSourcei`
    pub sourcei: Option<unsafe extern "C" fn(src: u32, param: i32, value: i32)>,
    /// `alSource3i`
    pub source3i: Option<unsafe extern "C" fn(src: u32, param: i32, a: i32, b: i32, c: i32)>,
    /// `alSource3f`
    pub source3f: Option<unsafe extern "C" fn(src: u32, param: i32, a: f32, b: f32, c: f32)>,
    /// `alGenSources`
    pub gen_sources: Option<unsafe extern "C" fn(n: i32, out: *mut u32)>,
    /// `alGenBuffers`
    pub gen_buffers: Option<unsafe extern "C" fn(n: i32, out: *mut u32)>,
    /// `alGetString`
    pub get_string: Option<unsafe extern "C" fn(param: i32) -> *const c_char>,
    /// `alIsExtensionPresent`
    pub is_extension_present: Option<unsafe extern "C" fn(name: *const c_char) -> u8>,
    /// `alListenerf`
    pub listenerf: Option<unsafe extern "C" fn(param: i32, value: f32)>,
    /// `alGetInteger`
    pub get_integer: Option<unsafe extern "C" fn(param: i32) -> i32>,
    /// `alGetError`
    pub get_error: Option<unsafe extern "C" fn() -> i32>,
    /// `alcGetString`
    pub alc_get_string: Option<unsafe extern "C" fn(dev: Handle, param: i32) -> *const c_char>,
    /// `alcGetIntegerv`
    pub alc_get_integerv: Option<unsafe extern "C" fn(dev: Handle, param: i32, size: i32, out: *mut i32)>,
    /// `alcGetContextsDevice`
    pub alc_get_contexts_device: Option<unsafe extern "C" fn(ctx: Handle) -> Handle>,
    /// `alcIsExtensionPresent`
    pub alc_is_extension_present: Option<unsafe extern "C" fn(dev: Handle, name: *const c_char) -> u8>,
    /// `alcGetCurrentContext`
    pub alc_get_current_context: Option<unsafe extern "C" fn() -> Handle>,
    /// `alcResetDeviceSOFT`
    pub alc_reset_device: Option<unsafe extern "C" fn(dev: Handle, attrs: *const i32) -> u8>,
    /// `alBufferCallbackSOFT`
    pub buffer_callback: Option<unsafe extern "C" fn(buf: u32, format: i32, freq: i32, callback: BufferCallback, user: *mut c_void)>,
    /// `alGetStringiSOFT`
    pub get_stringi: Option<unsafe extern "C" fn(param: i32, index: i32) -> *const c_char>,
    /// `alGenEffects`
    pub gen_effects: Option<unsafe extern "C" fn(n: i32, out: *mut u32)>,
    /// `alEffecti`
    pub effecti: Option<unsafe extern "C" fn(effect: u32, param: i32, value: i32)>,
    /// `alEffectf`
    pub effectf: Option<unsafe extern "C" fn(effect: u32, param: i32, value: f32)>,
    /// `alEffectfv`
    pub effectfv: Option<unsafe extern "C" fn(effect: u32, param: i32, values: *const f32)>,
    /// `alGenAuxiliaryEffectSlots`
    pub gen_effect_slots: Option<unsafe extern "C" fn(n: i32, out: *mut u32)>,
    /// `alAuxiliaryEffectSloti`
    pub effect_sloti: Option<unsafe extern "C" fn(slot: u32, param: i32, value: i32)>,
    /// `alAuxiliaryEffectSlotf`
    pub effect_slotf: Option<unsafe extern "C" fn(slot: u32, param: i32, value: f32)>,
    /// `alIsSource`
    pub is_source: Option<unsafe extern "C" fn(src: u32) -> u8>,
    /// `alGenFilters`
    pub gen_filters: Option<unsafe extern "C" fn(n: i32, out: *mut u32)>,
    /// `alDeleteFilters`
    pub delete_filters: Option<unsafe extern "C" fn(n: i32, filters: *const u32)>,
    /// `alFilteri`
    pub filteri: Option<unsafe extern "C" fn(filter: u32, param: i32, value: i32)>,
    /// `alFilterf`
    pub filterf: Option<unsafe extern "C" fn(filter: u32, param: i32, value: f32)>,
    /// `alGetListenerfv`
    pub get_listenerfv: Option<unsafe extern "C" fn(param: i32, out: *mut f32)>,
}

impl AlFns {
    pub const NONE: AlFns = AlFns {
        get_sourcei: None,
        get_sourcef: None,
        sourcei: None,
        source3i: None,
        source3f: None,
        gen_sources: None,
        gen_buffers: None,
        get_string: None,
        is_extension_present: None,
        listenerf: None,
        get_integer: None,
        get_error: None,
        alc_get_string: None,
        alc_get_integerv: None,
        alc_get_contexts_device: None,
        alc_is_extension_present: None,
        alc_get_current_context: None,
        alc_reset_device: None,
        buffer_callback: None,
        get_stringi: None,
        gen_effects: None,
        effecti: None,
        effectf: None,
        effectfv: None,
        gen_effect_slots: None,
        effect_sloti: None,
        effect_slotf: None,
        is_source: None,
        gen_filters: None,
        delete_filters: None,
        filteri: None,
        filterf: None,
        get_listenerfv: None,
    };

    /// The exports' names, in field order.
    pub const NAMES: [&'static CStr; 33] = [
        c"alGetSourcei",
        c"alGetSourcef",
        c"alSourcei",
        c"alSource3i",
        c"alSource3f",
        c"alGenSources",
        c"alGenBuffers",
        c"alGetString",
        c"alIsExtensionPresent",
        c"alListenerf",
        c"alGetInteger",
        c"alGetError",
        c"alcGetString",
        c"alcGetIntegerv",
        c"alcGetContextsDevice",
        c"alcIsExtensionPresent",
        c"alcGetCurrentContext",
        c"alcResetDeviceSOFT",
        c"alBufferCallbackSOFT",
        c"alGetStringiSOFT",
        c"alGenEffects",
        c"alEffecti",
        c"alEffectf",
        c"alEffectfv",
        c"alGenAuxiliaryEffectSlots",
        c"alAuxiliaryEffectSloti",
        c"alAuxiliaryEffectSlotf",
        c"alIsSource",
        c"alGenFilters",
        c"alDeleteFilters",
        c"alFilteri",
        c"alFilterf",
        c"alGetListenerfv",
    ];

    /// Resolves every entry from `lib`. `Err(i)` names the first missing export by its index in [`Self::NAMES`];
    /// the table is left untouched then.
    ///
    /// # Safety
    /// `lib` is a live loader handle of the pinned OpenAL Soft build, whose exports have the signatures declared here.
    pub unsafe fn bind(&mut self, lib: *mut c_void) -> Result<(), usize> {
        let mut p = [core::ptr::null_mut::<c_void>(); 33];
        for (i, name) in Self::NAMES.iter().enumerate() {
            // SAFETY: the caller's contract.
            p[i] = unsafe { lib_sym(lib, name) };
            if p[i].is_null() {
                return Err(i);
            }
        }
        // SAFETY: each pointer is the named export, non-null, with the declared C signature.
        unsafe {
            self.get_sourcei = Some(core::mem::transmute::<*mut c_void, _>(p[0]));
            self.get_sourcef = Some(core::mem::transmute::<*mut c_void, _>(p[1]));
            self.sourcei = Some(core::mem::transmute::<*mut c_void, _>(p[2]));
            self.source3i = Some(core::mem::transmute::<*mut c_void, _>(p[3]));
            self.source3f = Some(core::mem::transmute::<*mut c_void, _>(p[4]));
            self.gen_sources = Some(core::mem::transmute::<*mut c_void, _>(p[5]));
            self.gen_buffers = Some(core::mem::transmute::<*mut c_void, _>(p[6]));
            self.get_string = Some(core::mem::transmute::<*mut c_void, _>(p[7]));
            self.is_extension_present = Some(core::mem::transmute::<*mut c_void, _>(p[8]));
            self.listenerf = Some(core::mem::transmute::<*mut c_void, _>(p[9]));
            self.get_integer = Some(core::mem::transmute::<*mut c_void, _>(p[10]));
            self.get_error = Some(core::mem::transmute::<*mut c_void, _>(p[11]));
            self.alc_get_string = Some(core::mem::transmute::<*mut c_void, _>(p[12]));
            self.alc_get_integerv = Some(core::mem::transmute::<*mut c_void, _>(p[13]));
            self.alc_get_contexts_device = Some(core::mem::transmute::<*mut c_void, _>(p[14]));
            self.alc_is_extension_present = Some(core::mem::transmute::<*mut c_void, _>(p[15]));
            self.alc_get_current_context = Some(core::mem::transmute::<*mut c_void, _>(p[16]));
            self.alc_reset_device = Some(core::mem::transmute::<*mut c_void, _>(p[17]));
            self.buffer_callback = Some(core::mem::transmute::<*mut c_void, _>(p[18]));
            self.get_stringi = Some(core::mem::transmute::<*mut c_void, _>(p[19]));
            self.gen_effects = Some(core::mem::transmute::<*mut c_void, _>(p[20]));
            self.effecti = Some(core::mem::transmute::<*mut c_void, _>(p[21]));
            self.effectf = Some(core::mem::transmute::<*mut c_void, _>(p[22]));
            self.effectfv = Some(core::mem::transmute::<*mut c_void, _>(p[23]));
            self.gen_effect_slots = Some(core::mem::transmute::<*mut c_void, _>(p[24]));
            self.effect_sloti = Some(core::mem::transmute::<*mut c_void, _>(p[25]));
            self.effect_slotf = Some(core::mem::transmute::<*mut c_void, _>(p[26]));
            self.is_source = Some(core::mem::transmute::<*mut c_void, _>(p[27]));
            self.gen_filters = Some(core::mem::transmute::<*mut c_void, _>(p[28]));
            self.delete_filters = Some(core::mem::transmute::<*mut c_void, _>(p[29]));
            self.filteri = Some(core::mem::transmute::<*mut c_void, _>(p[30]));
            self.filterf = Some(core::mem::transmute::<*mut c_void, _>(p[31]));
            self.get_listenerfv = Some(core::mem::transmute::<*mut c_void, _>(p[32]));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle: the values printed by a C program compiled against OpenAL Soft 1.25.2's headers, spot-read.
    #[test]
    fn constants_match_the_headers() {
        assert_eq!((AL_FORMAT_MONO8, AL_FORMAT_STEREO16), (0x1100, 0x1103));
        assert_eq!((AL_FORMAT_STEREO_FLOAT32, AL_FORMAT_QUAD32, AL_FORMAT_51CHN32, AL_FORMAT_71CHN32), (0x10011, 0x1206, 0x120c, 0x1212));
        assert_eq!((AL_GAIN, AL_POSITION, AL_ORIENTATION), (0x100a, 0x1004, 0x100f));
        assert_eq!((AL_DIRECT_CHANNELS_SOFT, AL_REMIX_UNMATCHED_SOFT, AL_SOURCE_SPATIALIZE_SOFT), (0x1033, 2, 0x1214));
        assert_eq!((AL_EFFECT_EAXREVERB, AL_AUXILIARY_SEND_FILTER, AL_DIRECT_FILTER), (0x8000, 0x20006, 0x20005));
        assert_eq!((AL_EAXREVERB_DECAY_TIME, AL_EAXREVERB_DECAY_HFLIMIT), (6, 0x17));
        assert_eq!((ALC_HRTF_SOFT, ALC_OUTPUT_LIMITER_SOFT, ALC_OUTPUT_MODE_SOFT, ALC_ANY_SOFT), (0x1992, 0x199a, 0x19ac, 0x19ad));
        assert_eq!((ALC_QUAD_SOFT, ALC_SURROUND_5_1_SOFT, ALC_SURROUND_7_1_SOFT), (0x1503, 0x1504, 0x1506));
    }

    /// Oracle: alext.h's own export name at its place in the list, read by hand.
    #[test]
    fn the_table_names_its_exports() {
        assert_eq!(AlFns::NAMES.len(), 33);
        assert_eq!(AlFns::NAMES[18], c"alBufferCallbackSOFT");
        let mut t = AlFns::NONE;
        // SAFETY: a null handle is refused before any loader call.
        assert_eq!(unsafe { t.bind(core::ptr::null_mut()) }, Err(0));
        assert!(t.get_sourcei.is_none());
    }
}
