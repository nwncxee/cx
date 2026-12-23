//! The byte sizes of the structs the shader and program exports share with the shim, for its mirror check.

use cx_alloy::programs::slots::Offered;
use cx_core::alloy::shader::tokens::Sizes;

use super::content_pairs::{PairNames, PollIn, PollOut, ReadOut, SkyOut};
use super::content_stage::TranslateIn;
use super::program::{ProgGot, ProgDeclaresOut};
use super::program_slots::{HostedIn, ProgOut, StagePassOut};
use super::shader::{FinishIn, PairIn, Text};

const SIZES: [usize; 16] = [
    size_of::<Text>(),
    size_of::<PairIn>(),
    size_of::<FinishIn>(),
    size_of::<Sizes>(),
    size_of::<TranslateIn>(),
    size_of::<ProgGot>(),
    size_of::<ProgDeclaresOut>(),
    size_of::<HostedIn>(),
    size_of::<Offered>(),
    size_of::<ProgOut>(),
    size_of::<StagePassOut>(),
    size_of::<PairNames>(),
    size_of::<ReadOut>(),
    size_of::<PollIn>(),
    size_of::<PollOut>(),
    size_of::<SkyOut>(),
];

/// The byte size of shared struct `which`, in the order of [`SIZES`] (the shim's `RustHost.ShaderAbiSelfCheck` lists the same);
/// 0 past the last. **Thread:** any.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_prog_abi_size(which: u32) -> usize {
    SIZES.get(which as usize).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_struct_has_its_size() {
        let all: [usize; 16] = core::array::from_fn(|i| cxrs_prog_abi_size(i as u32));
        assert_eq!(all, [16, 88, 40, 32, 112, 40, 80, 40, 88, 80, 96, 40, 64, 32, 32, 64]);
        assert_eq!(cxrs_prog_abi_size(16), 0);
    }
}
