//! Pure-Rust crash report branding service (`managed/Services/CrashReport.cs`).
//!
//! `native/cxthunk.c` provides the C frame wrappers (`cx_report_thunk`, `cx_report_set_orig`) so
//! a crashed thread never re-enters managed frames; this service owns installing `ReportCrashToUser`
//! and calling `CrashHandlerExpose` once on the first UI frame.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::crash_handler_expose;
use crate::runtime::service::{HostContext, RustService};

static EXPOSED: AtomicBool = AtomicBool::new(false);

pub struct CrashReportRustService {
    pub report_thunk: isize,
}

impl RustService for CrashReportRustService {
    fn name(&self) -> &'static str {
        "CrashReport"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let orig = ctx.hooks.install_sym(SymId::ReportCrashToUser, self.report_thunk);
        if orig > 0 {
            ctx.log
                .info("CrashReport: crash reports name NWNCX:EE and point at its tracker");
            Ok(())
        } else {
            ctx.log
                .info("CrashReport: ReportCrashToUser did not hook -- a crash report will send users to Beamdog");
            Err("ReportCrashToUser did not hook")
        }
    }
}

/// Install `ReportCrashToUser` via `ctx.hooks` and return the trampoline address (`0` on failure).
pub fn init(ctx: &mut HostContext<'_>, report_thunk: isize) -> isize {
    if report_thunk == 0 {
        ctx.log
            .info("CrashReport: ReportCrashToUser did not hook -- a crash report will send users to Beamdog");
        return 0;
    }
    let orig = ctx.hooks.install_sym(SymId::ReportCrashToUser, report_thunk);
    if orig > 0 {
        ctx.log
            .info("CrashReport: crash reports name NWNCX:EE and point at its tracker");
        orig
    } else {
        ctx.log
            .info("CrashReport: ReportCrashToUser did not hook -- a crash report will send users to Beamdog");
        0
    }
}

/// File the `NWNCX:EE` crash property line once after static initialization completes.
pub fn expose(version_utf8: &[u8], issues_utf8: &[u8]) {
    if EXPOSED.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(f) = crash_handler_expose() else {
        return;
    };
    let mut key = *b"NWNCX:EE\0";
    let mut val = Vec::with_capacity(version_utf8.len() + issues_utf8.len() + 24);
    val.extend_from_slice(version_utf8);
    val.extend_from_slice(b" loaded; report to ");
    val.extend_from_slice(issues_utf8);
    val.push(0);
    unsafe { f(key.as_mut_ptr(), val.as_mut_ptr(), false) };
}

pub fn reset_for_test() {
    EXPOSED.store(false, Ordering::Release);
}
