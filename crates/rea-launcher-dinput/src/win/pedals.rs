//! Throttle and brake for a game that doesn't read DirectInput 8 itself
//! ([`crate::PEDALS_EXPORT`]): Colin McRae Rally (1998) steers through
//! WinMM, and its own hook library writes the pedals into the game. On the
//! first call the layer opens the player's wheel and pedals through the
//! system's DirectInput 8, the same plan, calibration and settings as the
//! virtual wheel ([`Source::open_plan`], [`Rig`]), held shared in the
//! background (the game keeps its own access); every call then reads them.

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use rea_launcher::wheel::dinput::{Axis, Mode};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryA};
use windows_sys::core::{GUID, HRESULT};

use super::com::{Com, DirectInputVtbl, IID_DIRECTINPUT8A};
use super::rig::{Rig, Source};
use super::{config, guard, hr, lock, log};
use crate::state::pedal_level;

type Create = unsafe extern "system" fn(
    *mut c_void,
    u32,
    *const GUID,
    *mut *mut c_void,
    *mut c_void,
) -> HRESULT;

/// The rig, opened on the first call; `None` when the layer is off.
static PEDALS: OnceLock<Option<Mutex<Rig>>> = OnceLock::new();

/// The system's `IDirectInput8A`.
fn direct_input() -> Option<Com<DirectInputVtbl>> {
    // SAFETY: plain Win32 calls; the export has DirectInput8Create's type.
    unsafe {
        let module = LoadLibraryA(c"dinput8.dll".as_ptr().cast());
        if module.is_null() {
            return None;
        }
        let create = GetProcAddress(module, c"DirectInput8Create".as_ptr().cast())?;
        let create = std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(create);
        let mut raw: *mut c_void = std::ptr::null_mut();
        let code = create(
            GetModuleHandleW(std::ptr::null()).cast(),
            0x0800,
            &IID_DIRECTINPUT8A,
            &mut raw,
            std::ptr::null_mut(),
        );
        if !hr::ok(code) {
            log!("pedals: DirectInput8Create failed ({code:#x})");
            return None;
        }
        Com::from_raw(raw)
    }
}

fn open() -> Option<Mutex<Rig>> {
    let config = config();
    if config.mode == Mode::Off {
        log!("pedals: off");
        return None;
    }
    let mut source = Source::new(direct_input()?);
    let attached = source.attached();
    let Some(opened) = source.open_plan(&attached, config.mode) else {
        log!("pedals: no wheel");
        return None;
    };
    log!(
        "pedals: from {} and {}",
        opened
            .wheel
            .as_ref()
            .map_or("no wheel yet", |w| w.device.id.name.as_str()),
        opened
            .pedals
            .as_ref()
            .map_or("the wheel's pedals", |p| p.device.id.name.as_str()),
    );
    let mut rig = Rig::new(source, opened);
    // No window: shared in the background, never exclusive (the game may
    // hold the wheel itself, and the pedals need no force feedback).
    rig.acquire();
    Some(Mutex::new(rig))
}

/// Writes throttle and brake, each 0 (released) ..= 65535 (pressed),
/// after the calibration and the pedal settings, to `out[0]` and `out[1]`
/// and returns 1. With `mode = on` and no wheel attached yet that is both
/// released, and a wheel plugged in later drives (the rig's rescan, as
/// for the virtual wheel). Returns 0 and writes nothing when the layer is
/// off, (`auto`, decided once like the virtual wheel) no wheel was
/// attached at the first call, or `out` is null. The first call opens the
/// devices (a few milliseconds).
///
/// # Safety
/// `out` is null or points to two writable `u16`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn rea_dinput_pedals(out: *mut u16) -> i32 {
    if out.is_null() {
        return 0;
    }
    guard(0, || {
        let Some(rig) = PEDALS.get_or_init(open) else {
            return 0;
        };
        let reading = lock(rig).read(Instant::now());
        let throttle = pedal_level(reading.axes[Axis::Z as usize]);
        let brake = pedal_level(reading.axes[Axis::Rz as usize]);
        // SAFETY: the caller's contract.
        unsafe {
            out.write(throttle);
            out.add(1).write(brake);
        }
        1
    })
}
