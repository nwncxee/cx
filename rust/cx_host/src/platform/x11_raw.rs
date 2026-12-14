//! Linux XInput2 (`XI_RawMotion`) relative pointer reader loaded lazily via `dlopen`.
//!
//! Beamdog's static SDL 2.0.8 compiles out XInput2, forcing relative mouse capture onto
//! `XWarpPointer` loops that fight XWayland/KWin pointer locking. Opening an independent X11
//! display connection with XI 2.2+ lets us receive `XI_RawMotion` events even while SDL holds
//! an active `XGrabPointer`, with zero mid-drag `XWarpPointer` calls and zero interference with
//! SDL's own event pump.
//!
//! Per-`sourceid` valuator mode gating (backed by Verus-verified `RawSourceTable`) rejects
//! `XIModeAbsolute` devices (such as XWayland's pre-lock `xwayland-pointer:1` or VM tablets) so
//! only true `XIModeRelative` motion (`xwayland-relative-pointer:1` or Xorg mice/touchpads) is
//! accumulated through Verus-verified `RawAccumState`. When `libX11.so.6`, `libXi.so.6`, `DISPLAY`,
//! or XI 2.2+ is unavailable, `X11RawPointer` stays dormant and `PointerCapture` falls back
//! cleanly to Verus-verified `PointerTrackState`.

use cx_core::ui::pointer_track::{
    RAW_MAX_STEP, RAW_SCALE, RawAccumState, Xi2SelectPlan, xi2_select_plan,
};

/// Build the Verus-verified root-window `XISelectEvents` plan (`XI_RawMotion` on
/// `XIAllMasterDevices` + `XI_HierarchyChanged` on `XIAllDevices`).
#[cfg_attr(not(all(unix, not(miri))), allow(dead_code))]
#[inline]
pub(crate) fn select_request_plan(on: bool) -> Xi2SelectPlan {
    xi2_select_plan(on)
}

/// Quantize a finite `f64` valuator delta (in pixels) to 1/256-pixel fixed-point units within
/// `[-RAW_MAX_STEP, RAW_MAX_STEP]`, rejecting NaN, infinity, or implausibly huge values.
#[cfg_attr(not(all(unix, not(miri))), allow(dead_code))]
#[inline]
pub(crate) fn quantize_raw_delta(v: f64) -> Option<i64> {
    if !v.is_finite() {
        return None;
    }
    let scaled = v * (RAW_SCALE as f64);
    let max_f = RAW_MAX_STEP as f64;
    if scaled < -max_f || scaled > max_f {
        return None;
    }
    let rounded = if scaled >= 0.0 {
        (scaled + 0.5) as i64
    } else {
        (scaled - 0.5) as i64
    };
    Some(rounded.clamp(-RAW_MAX_STEP, RAW_MAX_STEP))
}

#[cfg(all(unix, not(miri)))]
mod imp {
    use core::ffi::{c_double, c_int, c_long, c_uchar, c_uint, c_ulong, c_void};

    use cx_core::ui::pointer_track::{
        RawSourceTable, XI_ALL_DEVICES, XI_HIERARCHY_CHANGED, XI_RAW_MOTION, raw_source_table_new,
    };

    use super::*;

    const RTLD_LAZY: c_int = 1;
    const RTLD_LOCAL: c_int = 0;

    // Verified against Xlib.h and XI2.h (xorgproto 2025.1) + libXi.so.6.1.0 ABI.
    const GENERIC_EVENT: c_int = 35;
    const XI_MODE_RELATIVE: c_int = 0;
    const XI_SLAVE_POINTER: c_int = 3;
    const XI_VALUATOR_CLASS: c_int = 2;
    const XI_ALL_DEVICES_ID: c_int = XI_ALL_DEVICES as c_int;
    const XI_HIERARCHY_CHANGED_EV: c_int = XI_HIERARCHY_CHANGED as c_int;
    const XI_RAW_MOTION_EV: c_int = XI_RAW_MOTION as c_int;
    const XI_POINTER_EMULATED: c_int = 1 << 16;
    const MAX_DRAIN_EVENTS: usize = 256;

    unsafe extern "C" {
        fn dlopen(filename: *const u8, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const u8) -> *mut c_void;
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct XGenericEventCookie {
        r#type: c_int,
        serial: c_ulong,
        send_event: c_int,
        display: *mut c_void,
        extension: c_int,
        evtype: c_int,
        cookie: c_uint,
        data: *mut c_void,
    }

    #[repr(C, align(8))]
    struct XEventBuf {
        pad: [c_long; 24],
    }

    #[repr(C)]
    struct XIValuatorState {
        mask_len: c_int,
        mask: *mut c_uchar,
        values: *mut c_double,
    }

    #[repr(C)]
    struct XIRawEvent {
        r#type: c_int,
        serial: c_ulong,
        send_event: c_int,
        display: *mut c_void,
        extension: c_int,
        evtype: c_int,
        time: c_ulong,
        deviceid: c_int,
        sourceid: c_int,
        detail: c_int,
        flags: c_int,
        valuators: XIValuatorState,
        raw_values: *mut c_double,
    }

    #[repr(C)]
    struct XIEventMask {
        deviceid: c_int,
        mask_len: c_int,
        mask: *mut c_uchar,
    }

    #[repr(C)]
    struct XIAnyClassInfo {
        r#type: c_int,
        sourceid: c_int,
    }

    #[repr(C)]
    struct XIValuatorClassInfo {
        r#type: c_int,
        sourceid: c_int,
        number: c_int,
        label: c_ulong,
        min: c_double,
        max: c_double,
        value: c_double,
        resolution: c_int,
        mode: c_int,
    }

    #[repr(C)]
    struct XIDeviceInfo {
        deviceid: c_int,
        name: *mut u8,
        r#use: c_int,
        attachment: c_int,
        enabled: c_int,
        num_classes: c_int,
        classes: *mut *mut XIAnyClassInfo,
    }

    // Compile-time ABI pins verified against Steam runtime libXi.so.6.1.0 on x86_64.
    #[cfg(target_arch = "x86_64")]
    const _: () = {
        assert!(core::mem::size_of::<XEventBuf>() == 192);
        assert!(core::mem::size_of::<XGenericEventCookie>() == 0x38);
        assert!(core::mem::offset_of!(XGenericEventCookie, evtype) == 0x24);
        assert!(core::mem::offset_of!(XGenericEventCookie, data) == 0x30);
        assert!(core::mem::size_of::<XIEventMask>() == 0x10);
        assert!(core::mem::offset_of!(XIEventMask, mask_len) == 0x04);
        assert!(core::mem::offset_of!(XIEventMask, mask) == 0x08);
        assert!(core::mem::size_of::<XIDeviceInfo>() == 0x28);
        assert!(core::mem::offset_of!(XIDeviceInfo, r#use) == 0x10);
        assert!(core::mem::offset_of!(XIDeviceInfo, enabled) == 0x18);
        assert!(core::mem::offset_of!(XIDeviceInfo, classes) == 0x20);
        assert!(core::mem::size_of::<XIValuatorClassInfo>() == 0x38);
        assert!(core::mem::offset_of!(XIValuatorClassInfo, label) == 0x10);
        assert!(core::mem::offset_of!(XIValuatorClassInfo, mode) == 0x34);
        assert!(core::mem::size_of::<XIRawEvent>() == 0x60);
        assert!(core::mem::offset_of!(XIRawEvent, deviceid) == 0x30);
        assert!(core::mem::offset_of!(XIRawEvent, sourceid) == 0x34);
        assert!(core::mem::offset_of!(XIRawEvent, detail) == 0x38);
        assert!(core::mem::offset_of!(XIRawEvent, flags) == 0x3c);
        assert!(core::mem::offset_of!(XIRawEvent, valuators) == 0x40);
        assert!(core::mem::offset_of!(XIRawEvent, raw_values) == 0x58);
    };

    type XOpenDisplayFn = unsafe extern "C" fn(*const u8) -> *mut c_void;
    type XCloseDisplayFn = unsafe extern "C" fn(*mut c_void) -> c_int;
    type XDefaultScreenFn = unsafe extern "C" fn(*mut c_void) -> c_int;
    type XRootWindowFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_ulong;
    type XQueryExtensionFn = unsafe extern "C" fn(
        *mut c_void,
        *const u8,
        *mut c_int,
        *mut c_int,
        *mut c_int,
    ) -> c_int;
    type XPendingFn = unsafe extern "C" fn(*mut c_void) -> c_int;
    type XNextEventFn = unsafe extern "C" fn(*mut c_void, *mut XEventBuf) -> c_int;
    type XGetEventDataFn = unsafe extern "C" fn(*mut c_void, *mut XGenericEventCookie) -> c_int;
    type XFreeEventDataFn = unsafe extern "C" fn(*mut c_void, *mut XGenericEventCookie);
    type XFlushFn = unsafe extern "C" fn(*mut c_void) -> c_int;
    type XIQueryVersionFn = unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) -> c_int;
    type XISelectEventsFn =
        unsafe extern "C" fn(*mut c_void, c_ulong, *mut XIEventMask, c_int) -> c_int;
    type XIQueryDeviceFn =
        unsafe extern "C" fn(*mut c_void, c_int, *mut c_int) -> *mut XIDeviceInfo;
    type XIFreeDeviceInfoFn = unsafe extern "C" fn(*mut XIDeviceInfo);

    struct X11XiFns {
        x_open_display: XOpenDisplayFn,
        x_close_display: XCloseDisplayFn,
        x_default_screen: XDefaultScreenFn,
        x_root_window: XRootWindowFn,
        x_query_extension: XQueryExtensionFn,
        x_pending: XPendingFn,
        x_next_event: XNextEventFn,
        x_get_event_data: XGetEventDataFn,
        x_free_event_data: XFreeEventDataFn,
        x_flush: XFlushFn,
        xi_query_version: XIQueryVersionFn,
        xi_select_events: XISelectEventsFn,
        xi_query_device: XIQueryDeviceFn,
        xi_free_device_info: XIFreeDeviceInfoFn,
    }

    unsafe fn sym<T: Copy>(handle: *mut c_void, name: &[u8]) -> Option<T> {
        let p = unsafe { dlsym(handle, name.as_ptr()) };
        if p.is_null() {
            None
        } else {
            Some(unsafe { core::mem::transmute_copy::<*mut c_void, T>(&p) })
        }
    }

    fn load_fns() -> Option<X11XiFns> {
        let x11 = unsafe { dlopen(b"libX11.so.6\0".as_ptr(), RTLD_LAZY | RTLD_LOCAL) };
        if x11.is_null() {
            return None;
        }
        let xi = unsafe { dlopen(b"libXi.so.6\0".as_ptr(), RTLD_LAZY | RTLD_LOCAL) };
        if xi.is_null() {
            return None;
        }
        unsafe {
            Some(X11XiFns {
                x_open_display: sym(x11, b"XOpenDisplay\0")?,
                x_close_display: sym(x11, b"XCloseDisplay\0")?,
                x_default_screen: sym(x11, b"XDefaultScreen\0")?,
                x_root_window: sym(x11, b"XRootWindow\0")?,
                x_query_extension: sym(x11, b"XQueryExtension\0")?,
                x_pending: sym(x11, b"XPending\0")?,
                x_next_event: sym(x11, b"XNextEvent\0")?,
                x_get_event_data: sym(x11, b"XGetEventData\0")?,
                x_free_event_data: sym(x11, b"XFreeEventData\0")?,
                x_flush: sym(x11, b"XFlush\0")?,
                xi_query_version: sym(xi, b"XIQueryVersion\0")?,
                xi_select_events: sym(xi, b"XISelectEvents\0")?,
                xi_query_device: sym(xi, b"XIQueryDevice\0")?,
                xi_free_device_info: sym(xi, b"XIFreeDeviceInfo\0")?,
            })
        }
    }

    pub struct X11RawPointer {
        probed: bool,
        ready: bool,
        listening: bool,
        xi_opcode: c_int,
        dpy: *mut c_void,
        root: c_ulong,
        fns: Option<X11XiFns>,
        sources: RawSourceTable,
    }

    // SAFETY: `X11RawPointer` is exclusively accessed while holding `CaptureState`'s `SpinMutex`
    // and never aliases SDL's `Display*`.
    unsafe impl Send for X11RawPointer {}

    impl X11RawPointer {
        pub const fn new() -> Self {
            Self {
                probed: false,
                ready: false,
                listening: false,
                xi_opcode: 0,
                dpy: core::ptr::null_mut(),
                root: 0,
                fns: None,
                sources: RawSourceTable::new(),
            }
        }

        #[inline]
        pub fn ready(&self) -> bool {
            self.ready
        }

        pub fn ensure_init(&mut self) -> bool {
            if self.probed {
                return self.ready;
            }
            self.probed = true;
            let Some(f) = load_fns() else {
                return false;
            };
            let dpy = unsafe { (f.x_open_display)(core::ptr::null()) };
            if dpy.is_null() {
                return false;
            }
            let mut xi_opcode: c_int = 0;
            let mut first_ev: c_int = 0;
            let mut first_err: c_int = 0;
            let has_xi = unsafe {
                (f.x_query_extension)(
                    dpy,
                    b"XInputExtension\0".as_ptr(),
                    &mut xi_opcode,
                    &mut first_ev,
                    &mut first_err,
                )
            };
            let mut maj: c_int = 2;
            let mut min: c_int = 2;
            let ver_rc = if has_xi != 0 {
                unsafe { (f.xi_query_version)(dpy, &mut maj, &mut min) }
            } else {
                -1
            };
            if has_xi == 0 || ver_rc != 0 || !(maj > 2 || (maj == 2 && min >= 2)) {
                unsafe { (f.x_close_display)(dpy) };
                return false;
            }
            let screen = unsafe { (f.x_default_screen)(dpy) };
            let root = unsafe { (f.x_root_window)(dpy, screen) };
            self.dpy = dpy;
            self.root = root;
            self.xi_opcode = xi_opcode;
            self.fns = Some(f);
            self.ready = true;
            self.refresh_sources();
            true
        }

        fn refresh_sources(&mut self) {
            let Some(ref f) = self.fns else {
                return;
            };
            if self.dpy.is_null() {
                return;
            }
            self.sources = raw_source_table_new();
            let mut n: c_int = 0;
            let devs = unsafe { (f.xi_query_device)(self.dpy, XI_ALL_DEVICES_ID, &mut n) };
            if devs.is_null() || n <= 0 {
                return;
            }
            for i in 0..(n as usize) {
                let d = unsafe { &*devs.add(i) };
                if d.r#use != XI_SLAVE_POINTER || d.enabled == 0 || d.classes.is_null() || d.num_classes <= 0 {
                    continue;
                }
                let mut rel_x = false;
                let mut rel_y = false;
                for j in 0..(d.num_classes as usize) {
                    let cls = unsafe { *d.classes.add(j) };
                    if cls.is_null() {
                        continue;
                    }
                    if unsafe { (*cls).r#type } == XI_VALUATOR_CLASS {
                        let val = unsafe { &*(cls.cast::<XIValuatorClassInfo>()) };
                        if val.number == 0 && val.mode == XI_MODE_RELATIVE {
                            rel_x = true;
                        } else if val.number == 1 && val.mode == XI_MODE_RELATIVE {
                            rel_y = true;
                        }
                    }
                }
                self.sources.set(d.deviceid, rel_x, rel_y);
            }
            unsafe { (f.xi_free_device_info)(devs) };
        }

        /// Toggle `XI_RawMotion` + `XI_HierarchyChanged` selection on the root window and flush
        /// any queued events so idle gameplay incurs zero X11 socket traffic.
        pub fn set_listening(&mut self, on: bool) {
            if !self.ready || self.dpy.is_null() {
                return;
            }
            if self.listening == on {
                self.drain_discard();
                return;
            }
            let Some(ref f) = self.fns else {
                return;
            };
            let mut plan = select_request_plan(on);
            let [e0, e1] = &mut plan.entries;
            let mut evmasks = [
                XIEventMask {
                    deviceid: e0.deviceid as c_int,
                    mask_len: e0.mask.len() as c_int,
                    mask: e0.mask.as_mut_ptr(),
                },
                XIEventMask {
                    deviceid: e1.deviceid as c_int,
                    mask_len: e1.mask.len() as c_int,
                    mask: e1.mask.as_mut_ptr(),
                },
            ];
            unsafe {
                (f.xi_select_events)(
                    self.dpy,
                    self.root,
                    evmasks.as_mut_ptr(),
                    evmasks.len() as c_int,
                );
                (f.x_flush)(self.dpy);
            }
            self.listening = on;
            self.drain_discard();
        }

        fn drain_discard(&mut self) {
            if !self.ready || self.dpy.is_null() {
                return;
            }
            let mut need_refresh = false;
            if let Some(ref f) = self.fns {
                let mut count = 0usize;
                while count < MAX_DRAIN_EVENTS && unsafe { (f.x_pending)(self.dpy) } > 0 {
                    count += 1;
                    let mut buf = XEventBuf { pad: [0; 24] };
                    unsafe { (f.x_next_event)(self.dpy, &mut buf) };
                    let cookie = unsafe { &mut *(&raw mut buf).cast::<XGenericEventCookie>() };
                    if cookie.r#type == GENERIC_EVENT
                        && cookie.extension == self.xi_opcode
                        && unsafe { (f.x_get_event_data)(self.dpy, cookie) } != 0
                    {
                        if cookie.evtype == XI_HIERARCHY_CHANGED_EV {
                            need_refresh = true;
                        }
                        unsafe { (f.x_free_event_data)(self.dpy, cookie) };
                    }
                }
            }
            if need_refresh {
                self.refresh_sources();
            }
        }

        /// Non-blocking drain of pending `XI_RawMotion` events into `accum`.
        /// Returns `(dx, dy, saw_relative)`.
        pub fn drain(&mut self, accum: &mut RawAccumState) -> (i32, i32, bool) {
            if !self.ready || !self.listening || self.dpy.is_null() {
                return (0, 0, false);
            }
            let mut total_dx: i32 = 0;
            let mut total_dy: i32 = 0;
            let mut saw_rel = false;
            let mut need_refresh = false;

            if let Some(ref f) = self.fns {
                let mut count = 0usize;
                while count < MAX_DRAIN_EVENTS && unsafe { (f.x_pending)(self.dpy) } > 0 {
                    count += 1;
                    let mut buf = XEventBuf { pad: [0; 24] };
                    unsafe { (f.x_next_event)(self.dpy, &mut buf) };
                    let cookie = unsafe { &mut *(&raw mut buf).cast::<XGenericEventCookie>() };
                    if cookie.r#type != GENERIC_EVENT || cookie.extension != self.xi_opcode {
                        continue;
                    }
                    if unsafe { (f.x_get_event_data)(self.dpy, cookie) } == 0 {
                        continue;
                    }
                    if cookie.evtype == XI_HIERARCHY_CHANGED_EV {
                        need_refresh = true;
                    } else if cookie.evtype == XI_RAW_MOTION_EV && !cookie.data.is_null() {
                        let raw = unsafe { &*(cookie.data.cast::<XIRawEvent>()) };
                        if (raw.flags & XI_POINTER_EMULATED) == 0
                            && self.sources.is_relative(raw.sourceid)
                            && raw.valuators.mask_len > 0
                            && !raw.valuators.mask.is_null()
                            && !raw.valuators.values.is_null()
                        {
                            let mask0 = unsafe { *raw.valuators.mask };
                            let has_x = (mask0 & 1) != 0;
                            let has_y = (mask0 & 2) != 0;
                            if has_x || has_y {
                                let mut idx = 0usize;
                                let vx = if has_x {
                                    let v = unsafe { *raw.valuators.values.add(idx) };
                                    idx += 1;
                                    v
                                } else {
                                    0.0
                                };
                                let vy = if has_y {
                                    unsafe { *raw.valuators.values.add(idx) }
                                } else {
                                    0.0
                                };
                                if let (Some(sx), Some(sy)) =
                                    (quantize_raw_delta(vx), quantize_raw_delta(vy))
                                {
                                    let r = accum.add_scaled(sx, sy);
                                    total_dx = total_dx.saturating_add(r.dx);
                                    total_dy = total_dy.saturating_add(r.dy);
                                    saw_rel = true;
                                }
                            }
                        }
                    }
                    unsafe { (f.x_free_event_data)(self.dpy, cookie) };
                }
            }
            if need_refresh {
                self.refresh_sources();
            }
            (total_dx, total_dy, saw_rel)
        }

        pub fn shutdown(&mut self) {
            if self.ready && !self.dpy.is_null() {
                self.set_listening(false);
                if let Some(ref f) = self.fns {
                    unsafe { (f.x_close_display)(self.dpy) };
                }
            }
            self.dpy = core::ptr::null_mut();
            self.root = 0;
            self.ready = false;
            self.listening = false;
            self.probed = false;
            self.fns = None;
            self.sources = RawSourceTable::new();
        }
    }
}

#[cfg(not(all(unix, not(miri))))]
mod imp {
    use super::*;

    pub struct X11RawPointer;

    impl X11RawPointer {
        pub const fn new() -> Self {
            Self
        }

        #[inline]
        pub fn ready(&self) -> bool {
            false
        }

        #[inline]
        pub fn ensure_init(&mut self) -> bool {
            false
        }

        #[inline]
        pub fn set_listening(&mut self, _on: bool) {}

        #[inline]
        pub fn drain(&mut self, _accum: &mut RawAccumState) -> (i32, i32, bool) {
            (0, 0, false)
        }

        #[inline]
        pub fn shutdown(&mut self) {}
    }
}

pub use imp::X11RawPointer;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantize_raw_delta_rounds_and_rejects_bad_floats() {
        assert_eq!(quantize_raw_delta(0.0), Some(0));
        assert_eq!(quantize_raw_delta(1.0), Some(256));
        assert_eq!(quantize_raw_delta(-1.0), Some(-256));
        assert_eq!(quantize_raw_delta(0.5), Some(128));
        assert_eq!(quantize_raw_delta(-0.5), Some(-128));
        assert_eq!(quantize_raw_delta(1.0 / 256.0), Some(1));
        assert_eq!(quantize_raw_delta(-1.0 / 256.0), Some(-1));
        assert_eq!(quantize_raw_delta(f64::NAN), None);
        assert_eq!(quantize_raw_delta(f64::INFINITY), None);
        assert_eq!(quantize_raw_delta(f64::NEG_INFINITY), None);
        assert_eq!(quantize_raw_delta(2_000_000.0), None);
    }

    #[test]
    fn select_request_satisfies_xi2_protocol() {
        use cx_core::ui::pointer_track::{
            XI_MASK_BYTE1_HIERARCHY, XI_MASK_BYTE2_RAW_MOTION, xi2_mask_entry_valid,
            xi2_select_plan_valid,
        };

        for on in [true, false] {
            let plan = select_request_plan(on);
            assert!(
                xi2_select_plan_valid(plan),
                "invalid XI2 event mask plan for on={on}: {:?}",
                plan
            );
            let mut has_raw_motion = false;
            let mut has_hierarchy = false;
            for (i, e) in plan.entries.iter().copied().enumerate() {
                assert!(
                    xi2_mask_entry_valid(e),
                    "invalid XI2 event mask for on={on} entry[{i}]: deviceid={} mask={:02x?}",
                    e.deviceid,
                    e.mask
                );
                if (e.mask[2] & XI_MASK_BYTE2_RAW_MOTION) != 0 {
                    has_raw_motion = true;
                }
                if (e.mask[1] & XI_MASK_BYTE1_HIERARCHY) != 0 {
                    has_hierarchy = true;
                }
                if !on {
                    assert_eq!(e.mask, [0, 0, 0, 0], "clearing mask must be zeroed");
                }
            }
            if on {
                assert!(has_raw_motion, "listening request must select XI_RawMotion");
                assert!(has_hierarchy, "listening request must select XI_HierarchyChanged");
            }
        }
    }
}
