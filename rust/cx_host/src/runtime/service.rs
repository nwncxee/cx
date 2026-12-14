//! Pure-Rust service trait and host lifecycle runtime (mirrors `managed/Framework/ServiceHost.cs`).

use alloc::vec::Vec;

use crate::engine::builds::BuildRegistry;
use crate::runtime::frame::FrameHost;
use crate::runtime::hooks::{FunchookApi, HookManager};
use crate::runtime::log::LogSink;
use crate::platform::image::ImageIdentity;
use crate::engine::symbols::SymbolResolver;

/// Pure-Rust service contract matching `IExtenderService` ordering and init arguments.
pub trait RustService {
    fn name(&self) -> &'static str;
    fn init_order(&self) -> i32 {
        0
    }
    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str>;
}

pub struct HostContext<'a> {
    pub builds: &'a BuildRegistry,
    pub symbols: &'a SymbolResolver,
    pub hooks: &'a mut HookManager,
    pub frames: &'a mut FrameHost,
    pub log: &'a dyn LogSink,
}

/// Pure-Rust host runtime holding build identity, symbol resolver, hook planner, and frame scheduler.
pub struct HostRuntime {
    pub builds: BuildRegistry,
    pub symbols: SymbolResolver,
    pub hooks: HookManager,
    pub frames: FrameHost,
}

impl HostRuntime {
    pub fn with_identity(identity: ImageIdentity, api: FunchookApi) -> Self {
        Self {
            builds: BuildRegistry::from_embedded_with_id(identity),
            symbols: SymbolResolver::new(),
            hooks: HookManager::new(api),
            frames: FrameHost::new(),
        }
    }

    pub fn with_sources(sources: &[(&str, &str)], identity: ImageIdentity, api: FunchookApi) -> Self {
        Self {
            builds: BuildRegistry::from_sources_with_id(sources, identity),
            symbols: SymbolResolver::new(),
            hooks: HookManager::new(api),
            frames: FrameHost::new(),
        }
    }

    /// Sort services by `(init_order ASC, name ASC)` and initialize each against this runtime.
    pub fn init_services(&mut self, services: &mut [&mut dyn RustService], log: &dyn LogSink) -> usize {
        if !self.builds.is_key_ok() {
            log.always("host: build key mismatch -- standing down");
            return 0;
        }
        let mut order: Vec<usize> = (0..services.len()).collect();
        order.sort_by(|&a, &b| {
            let sa = &services[a];
            let sb = &services[b];
            sa.init_order()
                .cmp(&sb.init_order())
                .then_with(|| sa.name().cmp(sb.name()))
        });
        let mut ok_count = 0usize;
        for idx in order {
            let mut ctx = HostContext {
                builds: &self.builds,
                symbols: &self.symbols,
                hooks: &mut self.hooks,
                frames: &mut self.frames,
                log,
            };
            if services[idx].initialize(&mut ctx).is_ok() {
                ok_count += 1;
            }
        }
        ok_count
    }

    pub fn seal_frames(&mut self) {
        self.frames.seal();
    }

    pub fn commit_hooks(&mut self) -> i32 {
        self.hooks.commit()
    }

    /// Self-contained verification of build parsing, hook planning, and frame sealing.
    pub fn selfcheck() -> bool {
        if !HookManager::selfcheck() {
            return false;
        }
        let sample = b"name\ttest\nlinux\tabcd\noffset\tCClientExoApp\tInternal\t0x10\t0x20\n";
        let parsed = cx_core::framework::client_builds::parse_build_tsv(sample, b"selfcheck");
        if parsed.name.as_slice() != b"test" || parsed.offsets.len() != 1 || !parsed.errors.is_empty() {
            return false;
        }
        let spans = cx_core::framework::config_text::scan_cfg_pairs(b"k = v\n");
        if spans.len() != 1 {
            return false;
        }
        let mut fh = FrameHost::new();
        if !fh.register_managed(0, 10, 1, "b") || !fh.register_managed(0, 0, 2, "a") {
            return false;
        }
        fh.seal();
        if fh.register_managed(0, 0, 3, "late") {
            return false;
        }
        fh.ordered_names(0) == ["a", "b"]
    }
}

/// Run `f` against a live `HostContext` when `hooks` and `frames` are paired with a matching build.
pub fn with_host_context<T>(
    hooks: &mut HookManager,
    frames: &mut FrameHost,
    log: &dyn LogSink,
    f: impl FnOnce(&mut HostContext<'_>) -> T,
) -> Option<T> {
    let mut ctx = HostContext {
        builds: crate::engine::builds::global(),
        symbols: crate::engine::symbols::global(),
        hooks,
        frames,
        log,
    };
    if !ctx.builds.is_key_ok() {
        return None;
    }
    Some(f(&mut ctx))
}

/// Initialize one `RustService` against an external `HookManager` and `FrameHost`
/// (used by the coexistence bridge while C# `ServiceHost` drives init order).
pub fn init_single_service(
    svc: &mut dyn RustService,
    hooks: &mut HookManager,
    frames: &mut FrameHost,
    log: &dyn LogSink,
) -> Result<(), &'static str> {
    match with_host_context(hooks, frames, log, |ctx| svc.initialize(ctx)) {
        Some(res) => res,
        None => Err("build key mismatch"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::log::NullLogSink;
    use alloc::string::String;

    struct DummySvc {
        n: &'static str,
        order: i32,
        ran: &'static core::sync::atomic::AtomicI32,
    }

    impl RustService for DummySvc {
        fn name(&self) -> &'static str {
            self.n
        }
        fn init_order(&self) -> i32 {
            self.order
        }
        fn initialize(&mut self, _ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
            let cur = self.ran.load(core::sync::atomic::Ordering::Relaxed);
            self.ran.store(cur * 10 + (self.order + 2), core::sync::atomic::Ordering::Relaxed);
            Ok(())
        }
    }

    #[test]
    fn host_runtime_orders_services_and_selfchecks() {
        use core::sync::atomic::{AtomicI32, Ordering};
        assert!(HostRuntime::selfcheck());
        static RAN: AtomicI32 = AtomicI32::new(0);
        RAN.store(0, Ordering::Relaxed);
        let id = ImageIdentity {
            key: String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        let mut rt = HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        );
        let mut s1 = DummySvc { n: "B", order: 1, ran: &RAN };
        let mut s2 = DummySvc { n: "A", order: -1, ran: &RAN };
        let log = NullLogSink;
        assert_eq!(rt.init_services(&mut [&mut s1, &mut s2], &log), 2);
        assert_eq!(RAN.load(Ordering::Relaxed), 13);
        rt.seal_frames();
        assert_eq!(rt.commit_hooks(), 0);
        let mut s3 = DummySvc { n: "C", order: 2, ran: &RAN };
        let res = init_single_service(&mut s3, &mut rt.hooks, &mut rt.frames, &log);
        let key_ok = crate::engine::builds::global().is_key_ok();
        assert_eq!(res.is_ok(), key_ok);
    }
}
