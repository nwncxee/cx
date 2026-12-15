//! Live owner of the light volume's baked set (`cx_core::alloy::pass::lighting::LightVolumeSet`): one per client, stepped
//! once a frame by `CX.Alloy.AlloyLights.Upload`.

use cx_core::alloy::pass::lighting::{LightSnapshot, LightVolumeOut, LightVolumeSet};

use crate::platform::sync::{LazyGlobal, SpinMutex};

struct LightVolumeState {
    set: LightVolumeSet,
}

static STATE: LazyGlobal<SpinMutex<LightVolumeState>> = LazyGlobal::new();

/// Take this frame's lights and move the baked ones to the back of `order`. See [`LightVolumeSet::step`].
pub fn light_volume_step(
    lights: LightSnapshot<'_>,
    reach: f32,
    enabled: bool,
    order: &mut [i32],
) -> LightVolumeOut {
    let state = STATE.get_or_init(|| {
        SpinMutex::new(LightVolumeState {
            set: LightVolumeSet::new(),
        })
    });
    state.lock().set.step(lights, reach, enabled, order)
}
