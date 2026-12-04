//! C ABI used by the Android app (through JNA). Functions that can fail return 0 on
//! success and a negative code on failure; the human-readable message is available
//! from `fm_last_error`.
//!
//! Codes: -1 null/invalid handle, -3 invalid config or bad argument, -4 not found,
//! -5 bad state, -6 limit/duplicate, -7 RAM/quota, -8 engine error, -9 parse error,
//! -99 internal panic.
//!
//! Settings travel as text `key=value;key=value` (see `VmConfig::to_pairs` for the keys),
//! so adding a setting never changes a function signature.

use crate::config::{AndroidVersion, Preset, Renderer, Thermal, VmConfig};
use crate::error::FmError;
use crate::manager::{IsolationProfile, Manager, UnsupportedEngine};
use crate::optimize::{self, HostInfo};
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

pub struct Handle {
    mgr: Manager,
    last_error: String,
}

fn code(e: &FmError) -> i32 {
    match e {
        FmError::InvalidConfig(_) => -3,
        FmError::NotFound(_) => -4,
        FmError::InvalidTransition { .. } | FmError::NotStopped(_) => -5,
        FmError::LimitReached(_) | FmError::DuplicateName(_) | FmError::DuplicateApp(_) => -6,
        FmError::RamBudget { .. } | FmError::QuotaExceeded { .. } => -7,
        FmError::Engine(_) => -8,
        FmError::Parse(_) => -9,
    }
}

/// Run `f` against the handle, converting errors and panics into codes.
unsafe fn with<F>(h: *mut Handle, f: F) -> i32
where
    F: FnOnce(&mut Handle) -> Result<(), FmError>,
{
    catch_unwind(AssertUnwindSafe(|| {
        let Some(h) = h.as_mut() else { return -1 };
        match f(h) {
            Ok(()) => 0,
            Err(e) => {
                h.last_error = e.to_string();
                code(&e)
            }
        }
    }))
    .unwrap_or(-99)
}

unsafe fn read_str(p: *const c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    CStr::from_ptr(p).to_str().ok().map(str::to_owned)
}

fn bad_arg(h: &mut Handle, what: &str) -> FmError {
    h.last_error = format!("bad argument: {what}");
    FmError::InvalidConfig(format!("bad argument: {what}"))
}

fn into_c(s: String) -> *mut c_char {
    // Interior NULs cannot occur in our output (control chars are escaped/rejected),
    // but never panic across the boundary.
    CString::new(s.replace('\0', "")).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn fm_manager_new(max_vms: u32, ram_budget_mb: u32) -> *mut Handle {
    Box::into_raw(Box::new(Handle {
        mgr: Manager::new(Box::new(UnsupportedEngine), max_vms as usize, ram_budget_mb),
        last_error: String::new(),
    }))
}

/// # Safety
/// `h` must come from `fm_manager_new`/`fm_load` and not be used afterwards.
#[no_mangle]
pub unsafe extern "C" fn fm_manager_free(h: *mut Handle) {
    if !h.is_null() {
        drop(Box::from_raw(h));
    }
}

/// Half of the phone's RAM, clamped to 512..8192 MB: a sane budget for all VMs together.
#[no_mangle]
pub extern "C" fn fm_recommended_budget_mb(total_ram_mb: u32) -> u32 {
    optimize::recommended_ram_budget_mb(total_ram_mb)
}

/// Simple creation with the most common settings; the rest are defaults.
/// Prefer `fm_create_vm_ex`.
///
/// # Safety
/// `h` valid handle or null; `name` valid NUL-terminated string or null; `out_id` valid or null.
#[no_mangle]
pub unsafe extern "C" fn fm_create_vm(
    h: *mut Handle,
    name: *const c_char,
    android: u32,
    ram_mb: u32,
    storage_mb: u32,
    max_fps: u32,
    renderer: u32,
    background: u32,
    out_id: *mut u32,
) -> i32 {
    with(h, |h| {
        let name = read_str(name).ok_or_else(|| bad_arg(h, "name"))?;
        let android = AndroidVersion::from_code(android).ok_or_else(|| bad_arg(h, "android"))?;
        let renderer = Renderer::from_code(renderer).ok_or_else(|| bad_arg(h, "renderer"))?;
        let id = h.mgr.create_vm(VmConfig {
            name,
            android,
            ram_mb,
            storage_limit_mb: storage_mb,
            max_fps,
            renderer,
            run_in_background: background != 0,
            ..VmConfig::default()
        })?;
        if !out_id.is_null() {
            *out_id = id;
        }
        Ok(())
    })
}

/// Creates a VM from defaults plus `key=value;...` settings.
///
/// # Safety
/// `h` valid or null; `name`/`settings` valid NUL-terminated strings or null; `out_id` valid or null.
#[no_mangle]
pub unsafe extern "C" fn fm_create_vm_ex(
    h: *mut Handle,
    name: *const c_char,
    settings: *const c_char,
    out_id: *mut u32,
) -> i32 {
    with(h, |h| {
        let name = read_str(name).ok_or_else(|| bad_arg(h, "name"))?;
        let settings = read_str(settings).ok_or_else(|| bad_arg(h, "settings"))?;
        let id = h.mgr.create_vm_kv(&name, &settings)?;
        if !out_id.is_null() {
            *out_id = id;
        }
        Ok(())
    })
}

/// Changes settings of a stopped VM. All-or-nothing.
///
/// # Safety
/// `h` valid or null; `settings` valid NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn fm_update_vm(h: *mut Handle, id: u32, settings: *const c_char) -> i32 {
    with(h, |h| {
        let settings = read_str(settings).ok_or_else(|| bad_arg(h, "settings"))?;
        h.mgr.update_vm_kv(id, &settings)
    })
}

macro_rules! simple_op {
    ($(#[$m:meta])* $name:ident, $method:ident) => {
        $(#[$m])*
        /// # Safety
        /// `h` must be a valid handle or null.
        #[no_mangle]
        pub unsafe extern "C" fn $name(h: *mut Handle, id: u32) -> i32 {
            with(h, |h| h.mgr.$method(id))
        }
    };
}

simple_op!(fm_start, start);
simple_op!(fm_stop, stop);
simple_op!(fm_pause, pause);
simple_op!(fm_resume, resume);
simple_op!(fm_delete_vm, delete_vm);

/// The user interacted with VM `id` at `now_secs`; restarts its idle timer.
///
/// # Safety
/// `h` must be a valid handle or null.
#[no_mangle]
pub unsafe extern "C" fn fm_touch(h: *mut Handle, id: u32, now_secs: u64) -> i32 {
    with(h, |h| h.mgr.touch(id, now_secs))
}

/// Call every few seconds. Pauses idle VMs (per their settings) and returns how many were
/// paused, or a negative code.
///
/// # Safety
/// `h` must be a valid handle or null.
#[no_mangle]
pub unsafe extern "C" fn fm_tick(h: *mut Handle, now_secs: u64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| match h.as_mut() {
        Some(h) => h.mgr.tick(now_secs).len() as i32,
        None => -1,
    }))
    .unwrap_or(-99)
}

/// Latest readings from the phone. `charging`: 0/1. `thermal`: 0 normal, 1 warm, 2 hot.
///
/// # Safety
/// `h` must be a valid handle or null.
#[no_mangle]
pub unsafe extern "C" fn fm_set_host(
    h: *mut Handle,
    total_ram_mb: u32,
    cpu_cores: u32,
    battery_pct: u32,
    charging: u32,
    thermal: u32,
) -> i32 {
    with(h, |h| {
        let thermal = Thermal::from_code(thermal).ok_or_else(|| bad_arg(h, "thermal"))?;
        h.mgr.set_host(HostInfo {
            total_ram_mb,
            cpu_cores,
            battery_pct: battery_pct.min(100),
            charging: charging != 0,
            thermal,
        });
        Ok(())
    })
}

/// Settings tuned for this phone and preset (0 balanced, 1 performance, 2 battery saver),
/// as `key=value;...` text. Returns null for unknown codes. Free with `fm_string_free`.
#[no_mangle]
pub extern "C" fn fm_recommend(
    total_ram_mb: u32,
    cpu_cores: u32,
    battery_pct: u32,
    charging: u32,
    thermal: u32,
    preset: u32,
    android: u32,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(thermal), Some(preset), Some(android)) = (
            Thermal::from_code(thermal),
            Preset::from_code(preset),
            AndroidVersion::from_code(android),
        ) else {
            return std::ptr::null_mut();
        };
        let host = HostInfo { total_ram_mb, cpu_cores, battery_pct: battery_pct.min(100), charging: charging != 0, thermal };
        into_c(optimize::recommend(&host, preset, android).to_kv())
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `h` valid or null; `package`/`label` valid NUL-terminated strings or null.
#[no_mangle]
pub unsafe extern "C" fn fm_clone_app(
    h: *mut Handle,
    vm_id: u32,
    package: *const c_char,
    label: *const c_char,
    isolation_flags: u32,
) -> i32 {
    with(h, |h| {
        let package = read_str(package).ok_or_else(|| bad_arg(h, "package"))?;
        let label = read_str(label).ok_or_else(|| bad_arg(h, "label"))?;
        h.mgr.clone_app(vm_id, &package, &label, IsolationProfile::from_flags(isolation_flags))
    })
}

/// Replaces the privacy flags (1 contacts, 2 SMS, 4 device id, 8 network) of an imported app.
///
/// # Safety
/// `h` valid or null; `package` valid NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn fm_set_app_isolation(
    h: *mut Handle,
    vm_id: u32,
    package: *const c_char,
    isolation_flags: u32,
) -> i32 {
    with(h, |h| {
        let package = read_str(package).ok_or_else(|| bad_arg(h, "package"))?;
        h.mgr.set_app_isolation(vm_id, &package, IsolationProfile::from_flags(isolation_flags))
    })
}

/// # Safety
/// `h` valid or null; `package` valid NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn fm_remove_app(h: *mut Handle, vm_id: u32, package: *const c_char) -> i32 {
    with(h, |h| {
        let package = read_str(package).ok_or_else(|| bad_arg(h, "package"))?;
        h.mgr.remove_app(vm_id, &package)
    })
}

/// Returns a JSON snapshot, or null. Free with `fm_string_free`.
///
/// # Safety
/// `h` must be a valid handle or null.
#[no_mangle]
pub unsafe extern "C" fn fm_state_json(h: *mut Handle) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| match h.as_ref() {
        Some(h) => into_c(h.mgr.to_json()),
        None => std::ptr::null_mut(),
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Returns the text to persist, or null. Free with `fm_string_free`.
///
/// # Safety
/// `h` must be a valid handle or null.
#[no_mangle]
pub unsafe extern "C" fn fm_save(h: *mut Handle) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| match h.as_ref() {
        Some(h) => into_c(h.mgr.save()),
        None => std::ptr::null_mut(),
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Restores a manager from `fm_save` text. Returns null if the text is invalid.
///
/// # Safety
/// `text` must be a valid NUL-terminated string or null.
#[no_mangle]
pub unsafe extern "C" fn fm_load(text: *const c_char, max_vms: u32, ram_budget_mb: u32) -> *mut Handle {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(t) = read_str(text) else { return std::ptr::null_mut() };
        match Manager::load(&t, Box::new(UnsupportedEngine), max_vms as usize, ram_budget_mb) {
            Ok(mgr) => Box::into_raw(Box::new(Handle { mgr, last_error: String::new() })),
            Err(_) => std::ptr::null_mut(),
        }
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Message of the last failed call on this handle. Free with `fm_string_free`.
///
/// # Safety
/// `h` must be a valid handle or null.
#[no_mangle]
pub unsafe extern "C" fn fm_last_error(h: *mut Handle) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| match h.as_ref() {
        Some(h) => into_c(h.last_error.clone()),
        None => std::ptr::null_mut(),
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `s` must come from one of this library's string-returning functions, or be null.
#[no_mangle]
pub unsafe extern "C" fn fm_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe fn take(p: *mut c_char) -> String {
        assert!(!p.is_null());
        let s = CStr::from_ptr(p).to_str().unwrap().to_owned();
        fm_string_free(p);
        s
    }

    fn c(s: &str) -> CString {
        CString::new(s).unwrap()
    }

    #[test]
    fn end_to_end_through_c_abi() {
        unsafe {
            let h = fm_manager_new(4, 4096);
            let name = c("Gry");
            let mut id = 0u32;
            assert_eq!(fm_create_vm(h, name.as_ptr(), 11, 1536, 8192, 60, 0, 1, &mut id), 0);
            assert_eq!(id, 1);

            // duplicate name
            assert_eq!(fm_create_vm(h, name.as_ptr(), 11, 1536, 8192, 60, 0, 1, &mut id), -6);
            assert!(take(fm_last_error(h)).contains("already exists"));

            // bad android code
            let other = c("Inna");
            assert_eq!(fm_create_vm(h, other.as_ptr(), 42, 1536, 8192, 60, 0, 0, &mut id), -3);

            // null handle / null name
            assert_eq!(fm_start(std::ptr::null_mut(), 1), -1);
            assert_eq!(fm_create_vm(h, std::ptr::null(), 11, 1536, 8192, 60, 0, 0, &mut id), -3);

            // the placeholder engine refuses to boot, honestly
            assert_eq!(fm_start(h, id), -8);
            assert!(take(fm_last_error(h)).contains("not implemented"));
            assert_eq!(fm_start(h, 99), -4);

            // apps
            let pkg = c("com.whatsapp");
            let label = c("WhatsApp");
            assert_eq!(fm_clone_app(h, 1, pkg.as_ptr(), label.as_ptr(), 7), 0);
            assert_eq!(fm_clone_app(h, 1, pkg.as_ptr(), label.as_ptr(), 7), -6);

            // change the privacy flags of an imported app
            assert_eq!(fm_set_app_isolation(h, 1, pkg.as_ptr(), 8), 0);
            assert_eq!(fm_set_app_isolation(h, 1, c("com.no.app").as_ptr(), 8), -3);
            assert_eq!(fm_set_app_isolation(h, 7, pkg.as_ptr(), 8), -4);
            assert!(take(fm_state_json(h)).contains("\"block_network\":true"));

            let json = take(fm_state_json(h));
            assert!(json.contains("\"state\":\"error\""));
            assert!(json.contains("\"package\":\"com.whatsapp\""));

            // save -> load keeps data, resets state
            let saved = c(&take(fm_save(h)));
            let h2 = fm_load(saved.as_ptr(), 4, 4096);
            assert!(!h2.is_null());
            assert!(take(fm_state_json(h2)).contains("\"state\":\"stopped\""));

            let junk = c("garbage");
            assert!(fm_load(junk.as_ptr(), 4, 4096).is_null());

            assert_eq!(fm_delete_vm(h2, 1), 0);
            fm_manager_free(h);
            fm_manager_free(h2);
            fm_manager_free(std::ptr::null_mut());
        }
    }

    #[test]
    fn settings_recommendations_and_host_through_c_abi() {
        unsafe {
            let h = fm_manager_new(4, fm_recommended_budget_mb(8192));
            assert_eq!(fm_recommended_budget_mb(8192), 4096);

            // recommend -> create -> read back from JSON
            let kv = take(fm_recommend(8192, 8, 80, 0, 0, 2, 9)); // battery saver, Android 9
            assert!(kv.contains("android=9") && kv.contains("max_fps=30"));
            let name = c("Oszczednosci");
            let kvc = c(&kv);
            let mut id = 0u32;
            assert_eq!(fm_create_vm_ex(h, name.as_ptr(), kvc.as_ptr(), &mut id), 0);
            let json = take(fm_state_json(h));
            assert!(json.contains("\"android\":\"9\""));
            assert!(json.contains("\"cpu_priority\":\"low\""));

            // bad codes / bad settings
            assert!(fm_recommend(8192, 8, 80, 0, 9, 0, 9).is_null());
            assert!(fm_recommend(8192, 8, 80, 0, 0, 0, 6).is_null());
            let bogus = c("bogus=1");
            let n2 = c("X");
            assert_eq!(fm_create_vm_ex(h, n2.as_ptr(), bogus.as_ptr(), &mut id), -3);
            assert!(take(fm_last_error(h)).contains("unknown setting"));

            // update while stopped
            let upd = c("max_fps=90;audio=0");
            assert_eq!(fm_update_vm(h, 1, upd.as_ptr()), 0);
            assert!(take(fm_state_json(h)).contains("\"audio\":\"0\""));
            let too_small = c("android=13;ram_mb=600");
            assert_eq!(fm_update_vm(h, 1, too_small.as_ptr()), -3);

            // host readings change effective values
            assert_eq!(fm_set_host(h, 8192, 8, 50, 1, 2), 0); // hot
            assert!(take(fm_state_json(h)).contains("\"effective_fps\":30"));
            assert_eq!(fm_set_host(h, 8192, 8, 50, 1, 7), -3);
            assert_eq!(fm_set_host(std::ptr::null_mut(), 1, 1, 1, 1, 1), -1);

            // tick / touch with nothing running
            assert_eq!(fm_tick(h, 1000), 0);
            assert_eq!(fm_tick(std::ptr::null_mut(), 1000), -1);
            assert_eq!(fm_touch(h, 1, 1000), 0);
            assert_eq!(fm_touch(h, 99, 1000), -4);

            fm_manager_free(h);
        }
    }
}
