//! Steam Audio 4.8.1's C API (`third_party/steamaudio/phonon.h`) as far as the sound core calls it: the structs it
//! fills or reads, laid out as the header lays them out, and the entry points resolved at run time from the phonon
//! library CX loads beside itself. Enums are `i32`; every object handle is an opaque pointer.

use core::ffi::{CStr, c_char, c_void};

use crate::platform::thread::lib_sym;

pub type Handle = *mut c_void;

/// `STEAMAUDIO_VERSION` for 4.8.1.
pub const STEAMAUDIO_VERSION: u32 = (4 << 16) | (8 << 8) | 1;
pub const NUM_BANDS: usize = 3;

pub const STATUS_SUCCESS: i32 = 0;
pub const TAIL_REMAINING: i32 = 0;
pub const TAIL_COMPLETE: i32 = 1;
pub const TRUE: i32 = 1;
pub const FALSE: i32 = 0;
pub const LOGLEVEL_ERROR: i32 = 2;
pub const SIMDLEVEL_AVX2: i32 = 3;
pub const HRTFTYPE_DEFAULT: i32 = 0;
pub const HRTFNORMTYPE_NONE: i32 = 0;
pub const SPEAKERLAYOUT_STEREO: i32 = 1;
pub const SPEAKERLAYOUT_QUADRAPHONIC: i32 = 2;
pub const SPEAKERLAYOUT_SURROUND_5_1: i32 = 3;
pub const SPEAKERLAYOUT_SURROUND_7_1: i32 = 4;
pub const HRTFINTERPOLATION_BILINEAR: i32 = 1;
pub const TRANSMISSION_FREQDEPENDENT: i32 = 1;
pub const REFLECTION_CONVOLUTION: i32 = 0;
pub const REFLECTION_PARAMETRIC: i32 = 1;
pub const SCENETYPE_DEFAULT: i32 = 0;
pub const OCCLUSION_VOLUMETRIC: i32 = 1;
pub const DISTANCE_DEFAULT: i32 = 0;
pub const DISTANCE_INVERSE: i32 = 1;
pub const AIRABSORPTION_DEFAULT: i32 = 0;
pub const DEVIATION_DEFAULT: i32 = 0;
pub const PROBEGEN_UNIFORMFLOOR: i32 = 1;
pub const BAKED_PATHING: i32 = 1;
pub const BAKED_VARIATION_DYNAMIC: i32 = 3;
pub const SIM_DIRECT: i32 = 1 << 0;
pub const SIM_REFLECTIONS: i32 = 1 << 1;
pub const SIM_PATHING: i32 = 1 << 2;
pub const DIRECTSIM_OCCLUSION: i32 = 1 << 3;
pub const DIRECTSIM_TRANSMISSION: i32 = 1 << 4;
pub const DIRECTFX_DISTANCE: i32 = 1 << 0;
pub const DIRECTFX_AIR: i32 = 1 << 1;
pub const DIRECTFX_OCCLUSION: i32 = 1 << 3;
pub const DIRECTFX_TRANSMISSION: i32 = 1 << 4;

/// An all-zero value of one of this module's plain C structs (what the header's users get from `memset`).
pub const fn zeroed<T: Pod>() -> T {
    // SAFETY: Pod is only implemented for the repr(C) structs below, whose fields are integers, floats, raw
    // pointers and optional function pointers: all valid when zero.
    unsafe { core::mem::MaybeUninit::<T>::zeroed().assume_init() }
}

/// # Safety
/// The all-zero bit pattern is a valid value.
pub unsafe trait Pod: Copy {}

macro_rules! pod {
    ($($t:ty),* $(,)?) => { $( unsafe impl Pod for $t {} )* };
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct IPLVector3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl IPLVector3 {
    pub const fn of(v: [f32; 3]) -> Self {
        IPLVector3 { x: v[0], y: v[1], z: v[2] }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLCoordinateSpace3 {
    pub right: IPLVector3,
    pub up: IPLVector3,
    pub ahead: IPLVector3,
    pub origin: IPLVector3,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLContextSettings {
    pub version: u32,
    pub log_callback: Option<unsafe extern "C" fn(level: i32, message: *const c_char)>,
    pub allocate_callback: *mut c_void,
    pub free_callback: *mut c_void,
    pub simd_level: i32,
    pub flags: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLAudioSettings {
    pub sampling_rate: i32,
    pub frame_size: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLAudioBuffer {
    pub num_channels: i32,
    pub num_samples: i32,
    pub data: *mut *mut f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLHRTFSettings {
    pub kind: i32,
    pub sofa_file_name: *const c_char,
    pub sofa_data: *const u8,
    pub sofa_data_size: i32,
    pub volume: f32,
    pub norm_type: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLSpeakerLayout {
    pub kind: i32,
    pub num_speakers: i32,
    pub speakers: *mut IPLVector3,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLBinauralEffectSettings {
    pub hrtf: Handle,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLBinauralEffectParams {
    pub direction: IPLVector3,
    pub interpolation: i32,
    pub spatial_blend: f32,
    pub hrtf: Handle,
    pub peak_delays: *mut f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLPanningEffectSettings {
    pub speaker_layout: IPLSpeakerLayout,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLPanningEffectParams {
    pub direction: IPLVector3,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLDirectEffectSettings {
    pub num_channels: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLDirectEffectParams {
    pub flags: i32,
    pub transmission_type: i32,
    pub distance_attenuation: f32,
    pub air_absorption: [f32; NUM_BANDS],
    pub directivity: f32,
    pub occlusion: f32,
    pub transmission: [f32; NUM_BANDS],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLReflectionEffectSettings {
    pub kind: i32,
    pub ir_size: i32,
    pub num_channels: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLReflectionEffectParams {
    pub kind: i32,
    /// The simulator's own memory: valid until the simulator is next committed.
    pub ir: Handle,
    pub reverb_times: [f32; NUM_BANDS],
    pub eq: [f32; NUM_BANDS],
    pub delay: i32,
    pub num_channels: i32,
    pub ir_size: i32,
    pub tan_device: Handle,
    pub tan_slot: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLAmbisonicsDecodeEffectSettings {
    pub speaker_layout: IPLSpeakerLayout,
    pub hrtf: Handle,
    pub max_order: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLAmbisonicsDecodeEffectParams {
    pub order: i32,
    pub hrtf: Handle,
    pub orientation: IPLCoordinateSpace3,
    pub binaural: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLPathEffectSettings {
    pub max_order: i32,
    pub spatialize: i32,
    pub speaker_layout: IPLSpeakerLayout,
    pub hrtf: Handle,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLPathEffectParams {
    pub eq_coeffs: [f32; NUM_BANDS],
    pub sh_coeffs: *mut f32,
    pub order: i32,
    pub binaural: i32,
    pub hrtf: Handle,
    pub listener: IPLCoordinateSpace3,
    pub normalize_eq: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLDistanceAttenuationModel {
    pub kind: i32,
    pub min_distance: f32,
    pub callback: *mut c_void,
    pub user_data: *mut c_void,
    pub dirty: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLAirAbsorptionModel {
    pub kind: i32,
    pub coefficients: [f32; NUM_BANDS],
    pub callback: *mut c_void,
    pub user_data: *mut c_void,
    pub dirty: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLDirectivity {
    pub dipole_weight: f32,
    pub dipole_power: f32,
    pub callback: *mut c_void,
    pub user_data: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLDeviationModel {
    pub kind: i32,
    pub callback: *mut c_void,
    pub user_data: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLSceneSettings {
    pub kind: i32,
    pub closest_hit: *mut c_void,
    pub any_hit: *mut c_void,
    pub batched_closest_hit: *mut c_void,
    pub batched_any_hit: *mut c_void,
    pub user_data: *mut c_void,
    pub embree_device: Handle,
    pub radeon_rays_device: Handle,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLMaterial {
    pub absorption: [f32; NUM_BANDS],
    pub scattering: f32,
    pub transmission: [f32; NUM_BANDS],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLStaticMeshSettings {
    pub num_vertices: i32,
    pub num_triangles: i32,
    pub num_materials: i32,
    pub vertices: *mut IPLVector3,
    /// `IPLTriangle`: three `i32` indices each.
    pub triangles: *mut i32,
    pub material_indices: *mut i32,
    pub materials: *mut IPLMaterial,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLSimulationSettings {
    pub flags: i32,
    pub scene_type: i32,
    pub reflection_type: i32,
    pub max_num_occlusion_samples: i32,
    pub max_num_rays: i32,
    pub num_diffuse_samples: i32,
    pub max_duration: f32,
    pub max_order: i32,
    pub max_num_sources: i32,
    pub num_threads: i32,
    pub ray_batch_size: i32,
    pub num_vis_samples: i32,
    pub sampling_rate: i32,
    pub frame_size: i32,
    pub open_cl_device: Handle,
    pub radeon_rays_device: Handle,
    pub tan_device: Handle,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLSourceSettings {
    pub flags: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLSphere {
    pub center: IPLVector3,
    pub radius: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLBakedDataIdentifier {
    pub kind: i32,
    pub variation: i32,
    pub endpoint_influence: IPLSphere,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLSimulationInputs {
    pub flags: i32,
    pub direct_flags: i32,
    pub source: IPLCoordinateSpace3,
    pub distance_attenuation_model: IPLDistanceAttenuationModel,
    pub air_absorption_model: IPLAirAbsorptionModel,
    pub directivity: IPLDirectivity,
    pub occlusion_type: i32,
    pub occlusion_radius: f32,
    pub num_occlusion_samples: i32,
    pub reverb_scale: [f32; NUM_BANDS],
    pub hybrid_reverb_transition_time: f32,
    pub hybrid_reverb_overlap_percent: f32,
    pub baked: i32,
    pub baked_data_identifier: IPLBakedDataIdentifier,
    pub pathing_probes: Handle,
    pub vis_radius: f32,
    pub vis_threshold: f32,
    pub vis_range: f32,
    pub pathing_order: i32,
    pub enable_validation: i32,
    pub find_alternate_paths: i32,
    pub num_transmission_rays: i32,
    pub deviation_model: *mut IPLDeviationModel,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLSimulationSharedInputs {
    pub listener: IPLCoordinateSpace3,
    pub num_rays: i32,
    pub num_bounces: i32,
    pub duration: f32,
    pub order: i32,
    pub irradiance_min_distance: f32,
    pub pathing_vis_callback: *mut c_void,
    pub pathing_user_data: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLSimulationOutputs {
    pub direct: IPLDirectEffectParams,
    pub reflections: IPLReflectionEffectParams,
    pub pathing: IPLPathEffectParams,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLProbeGenerationParams {
    pub kind: i32,
    pub spacing: f32,
    pub height: f32,
    /// Row-major 4x4.
    pub transform: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct IPLPathBakeParams {
    pub scene: Handle,
    pub probe_batch: Handle,
    pub identifier: IPLBakedDataIdentifier,
    pub num_samples: i32,
    pub radius: f32,
    pub threshold: f32,
    pub vis_range: f32,
    pub path_range: f32,
    pub num_threads: i32,
}

pod!(
    IPLVector3,
    IPLCoordinateSpace3,
    IPLContextSettings,
    IPLAudioSettings,
    IPLAudioBuffer,
    IPLHRTFSettings,
    IPLSpeakerLayout,
    IPLBinauralEffectSettings,
    IPLBinauralEffectParams,
    IPLPanningEffectSettings,
    IPLPanningEffectParams,
    IPLDirectEffectSettings,
    IPLDirectEffectParams,
    IPLReflectionEffectSettings,
    IPLReflectionEffectParams,
    IPLAmbisonicsDecodeEffectSettings,
    IPLAmbisonicsDecodeEffectParams,
    IPLPathEffectSettings,
    IPLPathEffectParams,
    IPLDistanceAttenuationModel,
    IPLAirAbsorptionModel,
    IPLDirectivity,
    IPLDeviationModel,
    IPLSceneSettings,
    IPLMaterial,
    IPLStaticMeshSettings,
    IPLSimulationSettings,
    IPLSourceSettings,
    IPLSphere,
    IPLBakedDataIdentifier,
    IPLSimulationInputs,
    IPLSimulationSharedInputs,
    IPLSimulationOutputs,
    IPLProbeGenerationParams,
    IPLPathBakeParams,
);

/// The Steam Audio entry points the core calls. `IPLCALL` is the platform's C convention on x86-64.
#[derive(Copy, Clone)]
pub struct IplFns {
    /// `iplContextCreate`
    pub context_create: Option<unsafe extern "C" fn(settings: *mut IPLContextSettings, context: *mut Handle) -> i32>,
    /// `iplHRTFCreate`
    pub hrtf_create: Option<unsafe extern "C" fn(context: Handle, audio: *mut IPLAudioSettings, settings: *mut IPLHRTFSettings, hrtf: *mut Handle) -> i32>,
    /// `iplBinauralEffectCreate`
    pub binaural_create: Option<unsafe extern "C" fn(context: Handle, audio: *mut IPLAudioSettings, settings: *mut IPLBinauralEffectSettings, effect: *mut Handle) -> i32>,
    /// `iplBinauralEffectApply`
    pub binaural_apply: Option<unsafe extern "C" fn(effect: Handle, params: *mut IPLBinauralEffectParams, input: *mut IPLAudioBuffer, output: *mut IPLAudioBuffer) -> i32>,
    /// `iplBinauralEffectGetTail`
    pub binaural_tail: Option<unsafe extern "C" fn(effect: Handle, output: *mut IPLAudioBuffer) -> i32>,
    /// `iplBinauralEffectReset`
    pub binaural_reset: Option<unsafe extern "C" fn(effect: Handle)>,
    /// `iplPanningEffectCreate`
    pub panning_create: Option<unsafe extern "C" fn(context: Handle, audio: *mut IPLAudioSettings, settings: *mut IPLPanningEffectSettings, effect: *mut Handle) -> i32>,
    /// `iplPanningEffectApply`
    pub panning_apply: Option<unsafe extern "C" fn(effect: Handle, params: *mut IPLPanningEffectParams, input: *mut IPLAudioBuffer, output: *mut IPLAudioBuffer) -> i32>,
    /// `iplPanningEffectReset`
    pub panning_reset: Option<unsafe extern "C" fn(effect: Handle)>,
    /// `iplDirectEffectCreate`
    pub direct_create: Option<unsafe extern "C" fn(context: Handle, audio: *mut IPLAudioSettings, settings: *mut IPLDirectEffectSettings, effect: *mut Handle) -> i32>,
    /// `iplDirectEffectApply`
    pub direct_apply: Option<unsafe extern "C" fn(effect: Handle, params: *mut IPLDirectEffectParams, input: *mut IPLAudioBuffer, output: *mut IPLAudioBuffer) -> i32>,
    /// `iplDirectEffectReset`
    pub direct_reset: Option<unsafe extern "C" fn(effect: Handle)>,
    /// `iplReflectionEffectCreate`
    pub reflection_create: Option<unsafe extern "C" fn(context: Handle, audio: *mut IPLAudioSettings, settings: *mut IPLReflectionEffectSettings, effect: *mut Handle) -> i32>,
    /// `iplReflectionEffectApply`
    pub reflection_apply: Option<unsafe extern "C" fn(effect: Handle, params: *mut IPLReflectionEffectParams, input: *mut IPLAudioBuffer, output: *mut IPLAudioBuffer, mixer: Handle) -> i32>,
    /// `iplReflectionEffectGetTail`
    pub reflection_tail: Option<unsafe extern "C" fn(effect: Handle, output: *mut IPLAudioBuffer, mixer: Handle) -> i32>,
    /// `iplReflectionEffectReset`
    pub reflection_reset: Option<unsafe extern "C" fn(effect: Handle)>,
    /// `iplReflectionMixerCreate`
    pub mixer_create: Option<unsafe extern "C" fn(context: Handle, audio: *mut IPLAudioSettings, settings: *mut IPLReflectionEffectSettings, mixer: *mut Handle) -> i32>,
    /// `iplReflectionMixerApply`
    pub mixer_apply: Option<unsafe extern "C" fn(mixer: Handle, params: *mut IPLReflectionEffectParams, output: *mut IPLAudioBuffer) -> i32>,
    /// `iplReflectionMixerReset`
    pub mixer_reset: Option<unsafe extern "C" fn(mixer: Handle)>,
    /// `iplAmbisonicsDecodeEffectCreate`
    pub decode_create: Option<unsafe extern "C" fn(context: Handle, audio: *mut IPLAudioSettings, settings: *mut IPLAmbisonicsDecodeEffectSettings, effect: *mut Handle) -> i32>,
    /// `iplAmbisonicsDecodeEffectApply`
    pub decode_apply: Option<unsafe extern "C" fn(effect: Handle, params: *mut IPLAmbisonicsDecodeEffectParams, input: *mut IPLAudioBuffer, output: *mut IPLAudioBuffer) -> i32>,
    /// `iplPathEffectCreate`
    pub path_create: Option<unsafe extern "C" fn(context: Handle, audio: *mut IPLAudioSettings, settings: *mut IPLPathEffectSettings, effect: *mut Handle) -> i32>,
    /// `iplPathEffectApply`
    pub path_apply: Option<unsafe extern "C" fn(effect: Handle, params: *mut IPLPathEffectParams, input: *mut IPLAudioBuffer, output: *mut IPLAudioBuffer) -> i32>,
    /// `iplPathEffectGetTail`
    pub path_tail: Option<unsafe extern "C" fn(effect: Handle, output: *mut IPLAudioBuffer) -> i32>,
    /// `iplPathEffectReset`
    pub path_reset: Option<unsafe extern "C" fn(effect: Handle)>,
    /// `iplAirAbsorptionCalculate`
    pub air_absorption: Option<unsafe extern "C" fn(context: Handle, source: IPLVector3, listener: IPLVector3, model: *mut IPLAirAbsorptionModel, out: *mut f32)>,
    /// `iplSceneCreate`
    pub scene_create: Option<unsafe extern "C" fn(context: Handle, settings: *mut IPLSceneSettings, scene: *mut Handle) -> i32>,
    /// `iplSceneRelease`
    pub scene_release: Option<unsafe extern "C" fn(scene: *mut Handle)>,
    /// `iplSceneRetain`
    pub scene_retain: Option<unsafe extern "C" fn(scene: Handle) -> Handle>,
    /// `iplSceneCommit`
    pub scene_commit: Option<unsafe extern "C" fn(scene: Handle)>,
    /// `iplStaticMeshCreate`
    pub mesh_create: Option<unsafe extern "C" fn(scene: Handle, settings: *mut IPLStaticMeshSettings, mesh: *mut Handle) -> i32>,
    /// `iplStaticMeshRelease`
    pub mesh_release: Option<unsafe extern "C" fn(mesh: *mut Handle)>,
    /// `iplStaticMeshAdd`
    pub mesh_add: Option<unsafe extern "C" fn(mesh: Handle, scene: Handle)>,
    /// `iplSimulatorCreate`
    pub sim_create: Option<unsafe extern "C" fn(context: Handle, settings: *mut IPLSimulationSettings, simulator: *mut Handle) -> i32>,
    /// `iplSimulatorSetScene`
    pub sim_set_scene: Option<unsafe extern "C" fn(simulator: Handle, scene: Handle)>,
    /// `iplSimulatorCommit`
    pub sim_commit: Option<unsafe extern "C" fn(simulator: Handle)>,
    /// `iplSimulatorSetSharedInputs`
    pub sim_shared_inputs: Option<unsafe extern "C" fn(simulator: Handle, flags: i32, inputs: *mut IPLSimulationSharedInputs)>,
    /// `iplSimulatorRunDirect`
    pub sim_run_direct: Option<unsafe extern "C" fn(simulator: Handle)>,
    /// `iplSimulatorRunReflections`
    pub sim_run_reflections: Option<unsafe extern "C" fn(simulator: Handle)>,
    /// `iplSimulatorRunPathing`
    pub sim_run_pathing: Option<unsafe extern "C" fn(simulator: Handle)>,
    /// `iplSimulatorAddProbeBatch`
    pub sim_add_probes: Option<unsafe extern "C" fn(simulator: Handle, batch: Handle)>,
    /// `iplSimulatorRemoveProbeBatch`
    pub sim_remove_probes: Option<unsafe extern "C" fn(simulator: Handle, batch: Handle)>,
    /// `iplSourceCreate`
    pub source_create: Option<unsafe extern "C" fn(simulator: Handle, settings: *mut IPLSourceSettings, source: *mut Handle) -> i32>,
    /// `iplSourceAdd`
    pub source_add: Option<unsafe extern "C" fn(source: Handle, simulator: Handle)>,
    /// `iplSourceSetInputs`
    pub source_inputs: Option<unsafe extern "C" fn(source: Handle, flags: i32, inputs: *mut IPLSimulationInputs)>,
    /// `iplSourceGetOutputs`
    pub source_outputs: Option<unsafe extern "C" fn(source: Handle, flags: i32, outputs: *mut IPLSimulationOutputs)>,
    /// `iplProbeArrayCreate`
    pub probe_array_create: Option<unsafe extern "C" fn(context: Handle, array: *mut Handle) -> i32>,
    /// `iplProbeArrayRelease`
    pub probe_array_release: Option<unsafe extern "C" fn(array: *mut Handle)>,
    /// `iplProbeArrayGenerateProbes`
    pub probe_array_generate: Option<unsafe extern "C" fn(array: Handle, scene: Handle, params: *mut IPLProbeGenerationParams)>,
    /// `iplProbeBatchCreate`
    pub probe_batch_create: Option<unsafe extern "C" fn(context: Handle, batch: *mut Handle) -> i32>,
    /// `iplProbeBatchRelease`
    pub probe_batch_release: Option<unsafe extern "C" fn(batch: *mut Handle)>,
    /// `iplProbeBatchAddProbeArray`
    pub probe_batch_add_array: Option<unsafe extern "C" fn(batch: Handle, array: Handle)>,
    /// `iplProbeBatchCommit`
    pub probe_batch_commit: Option<unsafe extern "C" fn(batch: Handle)>,
    /// `iplProbeBatchGetNumProbes`
    pub probe_batch_count: Option<unsafe extern "C" fn(batch: Handle) -> i32>,
    /// `iplPathBakerBake`
    pub path_bake: Option<unsafe extern "C" fn(context: Handle, params: *mut IPLPathBakeParams, progress: Option<unsafe extern "C" fn(f32, *mut c_void)>, user: *mut c_void)>,
    /// `iplPathBakerCancelBake`
    pub path_bake_cancel: Option<unsafe extern "C" fn(context: Handle)>,
}

impl IplFns {
    pub const NONE: IplFns = IplFns {
        context_create: None,
        hrtf_create: None,
        binaural_create: None,
        binaural_apply: None,
        binaural_tail: None,
        binaural_reset: None,
        panning_create: None,
        panning_apply: None,
        panning_reset: None,
        direct_create: None,
        direct_apply: None,
        direct_reset: None,
        reflection_create: None,
        reflection_apply: None,
        reflection_tail: None,
        reflection_reset: None,
        mixer_create: None,
        mixer_apply: None,
        mixer_reset: None,
        decode_create: None,
        decode_apply: None,
        path_create: None,
        path_apply: None,
        path_tail: None,
        path_reset: None,
        air_absorption: None,
        scene_create: None,
        scene_release: None,
        scene_retain: None,
        scene_commit: None,
        mesh_create: None,
        mesh_release: None,
        mesh_add: None,
        sim_create: None,
        sim_set_scene: None,
        sim_commit: None,
        sim_shared_inputs: None,
        sim_run_direct: None,
        sim_run_reflections: None,
        sim_run_pathing: None,
        sim_add_probes: None,
        sim_remove_probes: None,
        source_create: None,
        source_add: None,
        source_inputs: None,
        source_outputs: None,
        probe_array_create: None,
        probe_array_release: None,
        probe_array_generate: None,
        probe_batch_create: None,
        probe_batch_release: None,
        probe_batch_add_array: None,
        probe_batch_commit: None,
        probe_batch_count: None,
        path_bake: None,
        path_bake_cancel: None,
    };

    /// The exports' names, in field order.
    pub const NAMES: [&'static CStr; 56] = [
        c"iplContextCreate",
        c"iplHRTFCreate",
        c"iplBinauralEffectCreate",
        c"iplBinauralEffectApply",
        c"iplBinauralEffectGetTail",
        c"iplBinauralEffectReset",
        c"iplPanningEffectCreate",
        c"iplPanningEffectApply",
        c"iplPanningEffectReset",
        c"iplDirectEffectCreate",
        c"iplDirectEffectApply",
        c"iplDirectEffectReset",
        c"iplReflectionEffectCreate",
        c"iplReflectionEffectApply",
        c"iplReflectionEffectGetTail",
        c"iplReflectionEffectReset",
        c"iplReflectionMixerCreate",
        c"iplReflectionMixerApply",
        c"iplReflectionMixerReset",
        c"iplAmbisonicsDecodeEffectCreate",
        c"iplAmbisonicsDecodeEffectApply",
        c"iplPathEffectCreate",
        c"iplPathEffectApply",
        c"iplPathEffectGetTail",
        c"iplPathEffectReset",
        c"iplAirAbsorptionCalculate",
        c"iplSceneCreate",
        c"iplSceneRelease",
        c"iplSceneRetain",
        c"iplSceneCommit",
        c"iplStaticMeshCreate",
        c"iplStaticMeshRelease",
        c"iplStaticMeshAdd",
        c"iplSimulatorCreate",
        c"iplSimulatorSetScene",
        c"iplSimulatorCommit",
        c"iplSimulatorSetSharedInputs",
        c"iplSimulatorRunDirect",
        c"iplSimulatorRunReflections",
        c"iplSimulatorRunPathing",
        c"iplSimulatorAddProbeBatch",
        c"iplSimulatorRemoveProbeBatch",
        c"iplSourceCreate",
        c"iplSourceAdd",
        c"iplSourceSetInputs",
        c"iplSourceGetOutputs",
        c"iplProbeArrayCreate",
        c"iplProbeArrayRelease",
        c"iplProbeArrayGenerateProbes",
        c"iplProbeBatchCreate",
        c"iplProbeBatchRelease",
        c"iplProbeBatchAddProbeArray",
        c"iplProbeBatchCommit",
        c"iplProbeBatchGetNumProbes",
        c"iplPathBakerBake",
        c"iplPathBakerCancelBake",
    ];

    /// Resolves every entry from `lib`. `Err(i)` names the first missing export by its index in [`Self::NAMES`];
    /// the table is left untouched then.
    ///
    /// # Safety
    /// `lib` is a live loader handle of the pinned phonon build, whose exports have the signatures declared here.
    pub unsafe fn bind(&mut self, lib: *mut c_void) -> Result<(), usize> {
        let mut p = [core::ptr::null_mut::<c_void>(); 56];
        for (i, name) in Self::NAMES.iter().enumerate() {
            // SAFETY: the caller's contract.
            p[i] = unsafe { lib_sym(lib, name) };
            if p[i].is_null() {
                return Err(i);
            }
        }
        // SAFETY: each pointer is the named export, non-null, with the declared C signature.
        unsafe {
            self.context_create = Some(core::mem::transmute::<*mut c_void, _>(p[0]));
            self.hrtf_create = Some(core::mem::transmute::<*mut c_void, _>(p[1]));
            self.binaural_create = Some(core::mem::transmute::<*mut c_void, _>(p[2]));
            self.binaural_apply = Some(core::mem::transmute::<*mut c_void, _>(p[3]));
            self.binaural_tail = Some(core::mem::transmute::<*mut c_void, _>(p[4]));
            self.binaural_reset = Some(core::mem::transmute::<*mut c_void, _>(p[5]));
            self.panning_create = Some(core::mem::transmute::<*mut c_void, _>(p[6]));
            self.panning_apply = Some(core::mem::transmute::<*mut c_void, _>(p[7]));
            self.panning_reset = Some(core::mem::transmute::<*mut c_void, _>(p[8]));
            self.direct_create = Some(core::mem::transmute::<*mut c_void, _>(p[9]));
            self.direct_apply = Some(core::mem::transmute::<*mut c_void, _>(p[10]));
            self.direct_reset = Some(core::mem::transmute::<*mut c_void, _>(p[11]));
            self.reflection_create = Some(core::mem::transmute::<*mut c_void, _>(p[12]));
            self.reflection_apply = Some(core::mem::transmute::<*mut c_void, _>(p[13]));
            self.reflection_tail = Some(core::mem::transmute::<*mut c_void, _>(p[14]));
            self.reflection_reset = Some(core::mem::transmute::<*mut c_void, _>(p[15]));
            self.mixer_create = Some(core::mem::transmute::<*mut c_void, _>(p[16]));
            self.mixer_apply = Some(core::mem::transmute::<*mut c_void, _>(p[17]));
            self.mixer_reset = Some(core::mem::transmute::<*mut c_void, _>(p[18]));
            self.decode_create = Some(core::mem::transmute::<*mut c_void, _>(p[19]));
            self.decode_apply = Some(core::mem::transmute::<*mut c_void, _>(p[20]));
            self.path_create = Some(core::mem::transmute::<*mut c_void, _>(p[21]));
            self.path_apply = Some(core::mem::transmute::<*mut c_void, _>(p[22]));
            self.path_tail = Some(core::mem::transmute::<*mut c_void, _>(p[23]));
            self.path_reset = Some(core::mem::transmute::<*mut c_void, _>(p[24]));
            self.air_absorption = Some(core::mem::transmute::<*mut c_void, _>(p[25]));
            self.scene_create = Some(core::mem::transmute::<*mut c_void, _>(p[26]));
            self.scene_release = Some(core::mem::transmute::<*mut c_void, _>(p[27]));
            self.scene_retain = Some(core::mem::transmute::<*mut c_void, _>(p[28]));
            self.scene_commit = Some(core::mem::transmute::<*mut c_void, _>(p[29]));
            self.mesh_create = Some(core::mem::transmute::<*mut c_void, _>(p[30]));
            self.mesh_release = Some(core::mem::transmute::<*mut c_void, _>(p[31]));
            self.mesh_add = Some(core::mem::transmute::<*mut c_void, _>(p[32]));
            self.sim_create = Some(core::mem::transmute::<*mut c_void, _>(p[33]));
            self.sim_set_scene = Some(core::mem::transmute::<*mut c_void, _>(p[34]));
            self.sim_commit = Some(core::mem::transmute::<*mut c_void, _>(p[35]));
            self.sim_shared_inputs = Some(core::mem::transmute::<*mut c_void, _>(p[36]));
            self.sim_run_direct = Some(core::mem::transmute::<*mut c_void, _>(p[37]));
            self.sim_run_reflections = Some(core::mem::transmute::<*mut c_void, _>(p[38]));
            self.sim_run_pathing = Some(core::mem::transmute::<*mut c_void, _>(p[39]));
            self.sim_add_probes = Some(core::mem::transmute::<*mut c_void, _>(p[40]));
            self.sim_remove_probes = Some(core::mem::transmute::<*mut c_void, _>(p[41]));
            self.source_create = Some(core::mem::transmute::<*mut c_void, _>(p[42]));
            self.source_add = Some(core::mem::transmute::<*mut c_void, _>(p[43]));
            self.source_inputs = Some(core::mem::transmute::<*mut c_void, _>(p[44]));
            self.source_outputs = Some(core::mem::transmute::<*mut c_void, _>(p[45]));
            self.probe_array_create = Some(core::mem::transmute::<*mut c_void, _>(p[46]));
            self.probe_array_release = Some(core::mem::transmute::<*mut c_void, _>(p[47]));
            self.probe_array_generate = Some(core::mem::transmute::<*mut c_void, _>(p[48]));
            self.probe_batch_create = Some(core::mem::transmute::<*mut c_void, _>(p[49]));
            self.probe_batch_release = Some(core::mem::transmute::<*mut c_void, _>(p[50]));
            self.probe_batch_add_array = Some(core::mem::transmute::<*mut c_void, _>(p[51]));
            self.probe_batch_commit = Some(core::mem::transmute::<*mut c_void, _>(p[52]));
            self.probe_batch_count = Some(core::mem::transmute::<*mut c_void, _>(p[53]));
            self.path_bake = Some(core::mem::transmute::<*mut c_void, _>(p[54]));
            self.path_bake_cancel = Some(core::mem::transmute::<*mut c_void, _>(p[55]));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    /// Oracle: `sizeof`/`offsetof` printed by a C program compiled against `third_party/steamaudio/phonon.h`
    /// (x86-64 Linux; Win64 lays these out the same: no `long`, no bit-fields).
    #[test]
    fn structs_match_phonon_h() {
        assert_eq!(STEAMAUDIO_VERSION, 264_193);
        assert_eq!(size_of::<IPLContextSettings>(), 40);
        assert_eq!(offset_of!(IPLContextSettings, simd_level), 32);
        assert_eq!(size_of::<IPLAudioBuffer>(), 16);
        assert_eq!(size_of::<IPLHRTFSettings>(), 40);
        assert_eq!((offset_of!(IPLHRTFSettings, volume), offset_of!(IPLHRTFSettings, norm_type)), (28, 32));
        assert_eq!(size_of::<IPLSpeakerLayout>(), 16);
        assert_eq!(size_of::<IPLBinauralEffectParams>(), 40);
        assert_eq!((offset_of!(IPLBinauralEffectParams, hrtf), offset_of!(IPLBinauralEffectParams, peak_delays)), (24, 32));
        assert_eq!(size_of::<IPLDirectEffectParams>(), 44);
        assert_eq!((offset_of!(IPLDirectEffectParams, occlusion), offset_of!(IPLDirectEffectParams, transmission)), (28, 32));
        assert_eq!(size_of::<IPLReflectionEffectSettings>(), 12);
        assert_eq!(size_of::<IPLReflectionEffectParams>(), 72);
        assert_eq!(
            (
                offset_of!(IPLReflectionEffectParams, ir),
                offset_of!(IPLReflectionEffectParams, reverb_times),
                offset_of!(IPLReflectionEffectParams, eq),
                offset_of!(IPLReflectionEffectParams, delay),
                offset_of!(IPLReflectionEffectParams, ir_size),
                offset_of!(IPLReflectionEffectParams, tan_slot),
            ),
            (8, 16, 28, 40, 48, 64)
        );
        assert_eq!(size_of::<IPLAmbisonicsDecodeEffectSettings>(), 32);
        assert_eq!(size_of::<IPLAmbisonicsDecodeEffectParams>(), 72);
        assert_eq!(offset_of!(IPLAmbisonicsDecodeEffectParams, binaural), 64);
        assert_eq!(size_of::<IPLPathEffectSettings>(), 32);
        assert_eq!(size_of::<IPLPathEffectParams>(), 96);
        assert_eq!((offset_of!(IPLPathEffectParams, sh_coeffs), offset_of!(IPLPathEffectParams, listener), offset_of!(IPLPathEffectParams, normalize_eq)), (16, 40, 88));
        assert_eq!(size_of::<IPLDistanceAttenuationModel>(), 32);
        assert_eq!(size_of::<IPLAirAbsorptionModel>(), 40);
        assert_eq!(size_of::<IPLDirectivity>(), 24);
        assert_eq!(size_of::<IPLDeviationModel>(), 24);
        assert_eq!(size_of::<IPLSceneSettings>(), 64);
        assert_eq!(size_of::<IPLMaterial>(), 28);
        assert_eq!(size_of::<IPLStaticMeshSettings>(), 48);
        assert_eq!(offset_of!(IPLStaticMeshSettings, materials), 40);
        assert_eq!(size_of::<IPLSimulationSettings>(), 80);
        assert_eq!((offset_of!(IPLSimulationSettings, frame_size), offset_of!(IPLSimulationSettings, tan_device)), (52, 72));
        assert_eq!(size_of::<IPLBakedDataIdentifier>(), 24);
        assert_eq!(size_of::<IPLSimulationInputs>(), 264);
        assert_eq!(
            (
                offset_of!(IPLSimulationInputs, source),
                offset_of!(IPLSimulationInputs, distance_attenuation_model),
                offset_of!(IPLSimulationInputs, air_absorption_model),
                offset_of!(IPLSimulationInputs, directivity),
                offset_of!(IPLSimulationInputs, occlusion_type),
                offset_of!(IPLSimulationInputs, reverb_scale),
                offset_of!(IPLSimulationInputs, baked),
                offset_of!(IPLSimulationInputs, pathing_probes),
                offset_of!(IPLSimulationInputs, num_transmission_rays),
                offset_of!(IPLSimulationInputs, deviation_model),
            ),
            (8, 56, 88, 128, 152, 164, 184, 216, 248, 256)
        );
        assert_eq!(size_of::<IPLSimulationSharedInputs>(), 88);
        assert_eq!((offset_of!(IPLSimulationSharedInputs, num_rays), offset_of!(IPLSimulationSharedInputs, pathing_vis_callback)), (48, 72));
        assert_eq!(size_of::<IPLSimulationOutputs>(), 216);
        assert_eq!((offset_of!(IPLSimulationOutputs, reflections), offset_of!(IPLSimulationOutputs, pathing)), (48, 120));
        assert_eq!(size_of::<IPLProbeGenerationParams>(), 76);
        assert_eq!(size_of::<IPLPathBakeParams>(), 64);
        assert_eq!((offset_of!(IPLPathBakeParams, num_samples), offset_of!(IPLPathBakeParams, num_threads)), (40, 60));
    }

    /// Oracle: phonon.h's own export names, spot-read; a null library resolves nothing and leaves the table alone.
    #[test]
    fn the_table_names_its_exports() {
        assert_eq!(IplFns::NAMES.len(), 56);
        assert_eq!(IplFns::NAMES[0], c"iplContextCreate");
        assert_eq!(IplFns::NAMES[55], c"iplPathBakerCancelBake");
        let mut t = IplFns::NONE;
        // SAFETY: a null handle is refused before any loader call.
        assert_eq!(unsafe { t.bind(core::ptr::null_mut()) }, Err(0));
        assert!(t.context_create.is_none());
    }
}
