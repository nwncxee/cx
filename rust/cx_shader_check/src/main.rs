//! Builds every program the renderer ships, offline: the texts the extender resolves and translates, through the shaderc it
//! loads, each module then passed by `spirv-val`. It takes the folder shaderc is in and needs no game and no GPU.
//! `./check-shaders.py` runs it.
//!
//! The programs are the warm-up's own list ([`warm::shipped`]), so one that is added there is checked here. What a device
//! settles changes a text, so the list is built for the devices at both ends, each under both block layouts.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use cx_alloy::programs::build::{Compiler, Quiet};
use cx_alloy::programs::warm::{Caps, shipped};
use cx_core::alloy::shader::program::DeviceOpts;
use cx_core::alloy::shader::tokens::Sizes;
use cx_vk::api::tc_init;
use cx_vk::types::ShaderKind;

/// Any legal size compiles the same shapes. The post chain's two are its sharpen and vibrance at high quality.
const SIZES: Sizes =
    Sizes { cluster_cap: 128, sort_cap: 32, dyn_spheres: 4, cubes: 64, group: 8, aa: 3, post_mask: 9, post_quality: 2 };

/// The extension the translator asks for where a block's layout follows the device.
const SCALAR: &str = "GL_EXT_scalar_block_layout";

type Answer = Arc<OnceLock<Result<Vec<u8>, String>>>;

/// The shipped compiler and then the validator. Programs share stages, and each is built once.
#[derive(Default)]
struct Validated(Mutex<HashMap<(String, u8), Answer>>);

impl Compiler for Validated {
    fn compile(&self, text: &str, name: &str, kind: ShaderKind) -> Result<Vec<u8>, String> {
        let answer = Arc::clone(self.0.lock().unwrap().entry((text.into(), kind as u8)).or_default());
        answer
            .get_or_init(|| {
                let module = Quiet.compile(text, name, kind)?;
                validate(&module, text.contains(SCALAR)).map_err(|e| format!("{name} is not a valid module: {e}"))?;
                Ok(module)
            })
            .clone()
    }
}

/// A block laid out `scalar` breaks the rules of a device that does not offer that, so the validator has to be told.
fn validate(module: &[u8], scalar: bool) -> Result<(), String> {
    let mut val = Command::new("spirv-val");
    val.args(["--target-env", "vulkan1.3"]).args(scalar.then_some("--scalar-block-layout")).arg("-");
    let run = val.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut run = run.map_err(|e| format!("spirv-val did not start: {e}"))?;
    // one that stops reading says why below
    let _ = run.stdin.take().map(|mut to| to.write_all(module));
    let out = run.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)).trim().into())
}

fn main() -> ExitCode {
    let Some(folder) = std::env::args().nth(1) else {
        eprintln!("usage: cx_shader_check <the folder shaderc is in>");
        return ExitCode::from(2);
    };
    // false for a machine with no Vulkan loader, which a compile does without
    tc_init(&folder);
    let with = Validated::default();
    if let Err(e) = with.compile("#version 460\nvoid main() {}\n", "the first compile", ShaderKind::Compute) {
        eprintln!("{e}");
        return ExitCode::from(2);
    }
    let mut programs = Vec::new();
    for scalar_blocks in [true, false] {
        let device = DeviceOpts { scalar_blocks };
        let most = Caps { wave: true, mesh: true, invocations: 1024, packed: true, device };
        let least = Caps { wave: false, mesh: false, invocations: 128, packed: false, device };
        for (caps, on) in [(most, "most"), (least, "least")] {
            let layout = if scalar_blocks { "scalar" } else { "std140" };
            programs.extend(shipped(&caps, &SIZES).into_iter().map(|p| (p, format!("{on} capable device with {layout} blocks"))));
        }
    }
    // a program and why it fails, with the devices it fails so for
    let (next, failed) = (AtomicUsize::new(0), Mutex::new(BTreeMap::<_, Vec<&str>>::new()));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            s.spawn(|| {
                while let Some((p, on)) = programs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(why) = p.build(&with) {
                        failed.lock().unwrap().entry((&p.name, why)).or_default().push(on);
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    for ((name, why), on) in &failed {
        let on = if on.len() == 4 { "every device".into() } else { on.join(", ") };
        println!("{name}: FAILED ({on})\n{}", why.trim_end());
    }
    let names: HashSet<&str> = programs.iter().map(|(p, _)| p.name.as_str()).collect();
    let stages = with.0.lock().unwrap().len();
    println!("{} shipped programs, {stages} stages: {}", names.len(), if failed.is_empty() { "ok" } else { "FAILED" });
    ExitCode::from(u8::from(!failed.is_empty()))
}
