//! Wheels, pedals and pads through SDL3's joystick, gamepad, HIDAPI and
//! haptic APIs (DirectInput/XInput/HIDAPI on Windows, evdev/HIDAPI on Linux).
//! From rea-rad-mobile `input/{sdl,haptic}.rs`, with three fixes:
//! a pad from a wheel vendor keeps its pad view ([`wheel::classify`]), a
//! plug event inside the rescan throttle is not lost, and a device that
//! refuses force feedback is not reopened every tick.
//!
//! Everything here lives on one thread, the one that called
//! [`Sdl::init`]: [`Sdl`], [`Devices`] and [`Device`] are neither `Send`
//! nor `Sync`, and `Devices` borrows `Sdl`, so SDL is never shut down
//! under an open device.
//!
//! ```no_run
//! use rea_launcher_native::sdl::{Devices, Sdl};
//! use rea_launcher_native::policy::HapticPolicy;
//! let sdl = Sdl::init(&[]).expect("SDL");
//! let mut devices = Devices::new(&sdl, HapticPolicy::default());
//! loop {
//!     if devices.pump() {
//!         for d in devices.list() {
//!             println!("{:?} {} {:04x}:{:04x}", d.kind, d.id.name, d.id.vid, d.id.pid);
//!         }
//!     }
//!     std::thread::sleep(std::time::Duration::from_millis(4));
//! }
//! ```

mod haptic;

pub use crate::policy::{EffectKind, EffectParams, HapticPolicy, effect_params};
pub use haptic::Haptic;

use std::ffi::{CStr, CString, c_char, c_int};
use std::marker::PhantomData;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rea_launcher::ffb::FfbOutput;
use rea_launcher::wheel::{
    self, DeviceFacts, DeviceId, DeviceShape, DeviceState, Kind, PadState, pad_map,
};
use sdl3_sys::everything as sys;

use crate::policy::{
    RESCAN_EVERY, RUMBLE_EVERY, RUMBLE_HOLD_MS, Rescan, Retry, RumbleLimit, rumble_level,
};

/// The hints [`Sdl::init`] always sets:
/// - background events: the emulator's window has the focus while the
///   launcher reads the wheel;
/// - no RawInput on Windows (DirectInput carries wheels and their force
///   feedback, while HIDAPI handles modern controllers such as the Switch 2
///   Pro Controller);
/// - no signal handlers: SDL would turn SIGINT/SIGTERM into a quit event
///   nobody reads.
pub const HINTS: [(&str, &str); 3] = [
    ("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1"),
    ("SDL_JOYSTICK_RAWINPUT", "0"),
    ("SDL_NO_SIGNAL_HANDLERS", "1"),
];

static INITIALISED: AtomicBool = AtomicBool::new(false);

/// SDL with the joystick, gamepad, haptic and event subsystems,
/// no video. One at a time per process; dropping it shuts SDL down.
pub struct Sdl {
    /// Not `Send`/`Sync`: SDL's input lives on one thread.
    thread_bound: PhantomData<*const ()>,
}

impl Sdl {
    /// Sets [`HINTS`] and `extra_hints`, then starts SDL.
    pub fn init(extra_hints: &[(&str, &str)]) -> Result<Sdl, String> {
        if INITIALISED.swap(true, Ordering::SeqCst) {
            return Err("SDL is already started in this process".into());
        }
        let started = (|| {
            let c_string = |s: &str| CString::new(s).map_err(|e| format!("hint {s:?}: {e}"));
            for &(k, v) in HINTS.iter().chain(extra_hints) {
                let (k, v) = (c_string(k)?, c_string(v)?);
                // SAFETY: valid C strings; SDL copies them.
                unsafe { sys::SDL_SetHint(k.as_ptr(), v.as_ptr()) };
            }
            let flags = sys::SDL_INIT_JOYSTICK
                | sys::SDL_INIT_GAMEPAD
                | sys::SDL_INIT_HAPTIC
                | sys::SDL_INIT_EVENTS;
            // SAFETY: a plain init call; SDL3 returns true on success.
            if !unsafe { sys::SDL_Init(flags) } {
                return Err(format!("SDL_Init: {}", error()));
            }
            Ok(())
        })();
        match started {
            Ok(()) => Ok(Sdl {
                thread_bound: PhantomData,
            }),
            Err(e) => {
                INITIALISED.store(false, Ordering::SeqCst);
                Err(e)
            }
        }
    }

    /// The joystick instance ids SDL sees now.
    fn joystick_ids(&self) -> Vec<sys::SDL_JoystickID> {
        let mut count: c_int = 0;
        // SAFETY: SDL is started (self exists); the returned array is freed
        // with SDL_free before returning.
        unsafe {
            let ptr = sys::SDL_GetJoysticks(&mut count);
            if ptr.is_null() {
                return Vec::new();
            }
            let ids = if count > 0 {
                std::slice::from_raw_parts(ptr, count as usize).to_vec()
            } else {
                Vec::new()
            };
            sys::SDL_free(ptr.cast());
            ids
        }
    }

    /// Polls joysticks and gamepads so SDL refreshes their current axes
    /// (DirectInput8 leaves newly opened axes at 0 until its first update).
    fn update_devices(&self) {
        // SAFETY: SDL is started (self exists).
        unsafe {
            sys::SDL_UpdateJoysticks();
            sys::SDL_UpdateGamepads();
        }
    }

    /// Handles pending events and refreshes every device's state; true
    /// when a device was added or removed.
    fn pump_events(&self) -> bool {
        let mut changed = false;
        // SAFETY: SDL is started; the event is plain data SDL fills.
        unsafe {
            sys::SDL_PumpEvents();
            let mut ev = std::mem::zeroed::<sys::SDL_Event>();
            while sys::SDL_PollEvent(&mut ev) {
                let t = ev.r#type;
                if t == sys::SDL_EVENT_JOYSTICK_ADDED.0 || t == sys::SDL_EVENT_JOYSTICK_REMOVED.0 {
                    changed = true;
                }
            }
        }
        self.update_devices();
        changed
    }
}

impl Drop for Sdl {
    fn drop(&mut self) {
        // SAFETY: every Device and Haptic borrows from this Sdl's lifetime
        // through Devices, so they are closed already.
        unsafe { sys::SDL_Quit() };
        INITIALISED.store(false, Ordering::SeqCst);
    }
}

/// SDL's last error message.
pub fn error() -> String {
    cstr(sys::SDL_GetError())
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        // SAFETY: SDL returns a valid C string or null.
        unsafe { CStr::from_ptr(p).to_string_lossy().into_owned() }
    }
}

/// An opened joystick, and its gamepad view when it is a pad.
pub struct Device {
    joy: NonNull<sys::SDL_Joystick>,
    controller: Option<NonNull<sys::SDL_Gamepad>>,
    rumble: RumbleLimit,
    pub instance: u32,
    pub id: DeviceId,
    /// The OS device path: tells two collections of one wheel apart.
    pub path: String,
    /// It takes force feedback.
    pub haptic: bool,
    pub kind: Kind,
    /// The axes when SDL opened it (pedals at rest).
    pub initial: DeviceState,
    pub state: DeviceState,
    /// The gamepad view of a pad.
    pub pad: Option<PadState>,
    /// The first hat, (x, y) each −1, 0 or 1, y down.
    pub hat: (i8, i8),
}

impl Device {
    /// Opens joystick `jid`.
    fn open(jid: sys::SDL_JoystickID) -> Option<Device> {
        // SAFETY: SDL is started (Devices borrows Sdl) and every null is handled.
        unsafe {
            let joy = NonNull::new(sys::SDL_OpenJoystick(jid))?;
            let j = joy.as_ptr();
            let mut guid = [0 as c_char; 64];
            sys::SDL_GUIDToString(
                sys::SDL_GetJoystickGUID(j),
                guid.as_mut_ptr(),
                guid.len() as i32,
            );
            let id = DeviceId {
                name: cstr(sys::SDL_GetJoystickName(j)),
                vid: sys::SDL_GetJoystickVendor(j),
                pid: sys::SDL_GetJoystickProduct(j),
                guid: cstr(guid.as_ptr()),
            };
            let axes = sys::SDL_GetNumJoystickAxes(j).max(0);
            let kind = wheel::classify(&DeviceFacts {
                vid: id.vid,
                pid: id.pid,
                sdl_wheel_type: sys::SDL_GetJoystickType(j) == sys::SDL_JOYSTICK_TYPE_WHEEL,
                game_controller: sys::SDL_IsGamepad(jid),
                axes: axes as usize,
            });
            let controller = if kind == Kind::Pad {
                NonNull::new(sys::SDL_OpenGamepad(jid))
            } else {
                None
            };
            let mut initial = DeviceState {
                axes: Vec::with_capacity(axes as usize),
                buttons: vec![false; sys::SDL_GetNumJoystickButtons(j).max(0) as usize],
            };
            for a in 0..axes {
                let mut v = 0i16;
                let has = sys::SDL_GetJoystickAxisInitialState(j, a, &mut v);
                initial.axes.push(if has {
                    v
                } else {
                    sys::SDL_GetJoystickAxis(j, a)
                });
            }
            let mut dev = Device {
                joy,
                controller,
                rumble: RumbleLimit::new(RUMBLE_EVERY),
                instance: sys::SDL_GetJoystickID(j).0,
                id,
                path: cstr(sys::SDL_GetJoystickPath(j)),
                haptic: sys::SDL_IsJoystickHaptic(j),
                kind: if kind == Kind::Pad && controller.is_none() {
                    Kind::Other
                } else {
                    kind
                },
                state: initial.clone(),
                initial,
                pad: None,
                hat: (0, 0),
            };
            dev.read();
            Some(dev)
        }
    }

    fn raw(&self) -> *mut sys::SDL_Joystick {
        self.joy.as_ptr()
    }

    pub fn is_attached(&self) -> bool {
        // SAFETY: the joystick is open while self lives.
        unsafe { sys::SDL_JoystickConnected(self.raw()) }
    }

    /// Copies the current readings (after a pump).
    fn read(&mut self) {
        let j = self.raw();
        // SAFETY: the joystick and gamepad are open while self lives.
        unsafe {
            for (i, v) in self.state.axes.iter_mut().enumerate() {
                *v = sys::SDL_GetJoystickAxis(j, i as i32);
            }
            for (i, b) in self.state.buttons.iter_mut().enumerate() {
                *b = sys::SDL_GetJoystickButton(j, i as i32);
            }
            let hat = if sys::SDL_GetNumJoystickHats(j) > 0 {
                sys::SDL_GetJoystickHat(j, 0)
            } else {
                0
            };
            let dir = |neg: u8, pos: u8| -> i8 {
                if hat & neg != 0 {
                    -1
                } else if hat & pos != 0 {
                    1
                } else {
                    0
                }
            };
            self.hat = (
                dir(sys::SDL_HAT_LEFT, sys::SDL_HAT_RIGHT),
                dir(sys::SDL_HAT_UP, sys::SDL_HAT_DOWN),
            );
            if let Some(pad) = self.controller {
                let p = pad.as_ptr();
                let axis = |a: sys::SDL_GamepadAxis| sys::SDL_GetGamepadAxis(p, a);
                let button = |b: sys::SDL_GamepadButton| sys::SDL_GetGamepadButton(p, b);
                self.pad = Some(PadState {
                    left_x: axis(sys::SDL_GAMEPAD_AXIS_LEFTX),
                    left_y: axis(sys::SDL_GAMEPAD_AXIS_LEFTY),
                    left_trigger: axis(sys::SDL_GAMEPAD_AXIS_LEFT_TRIGGER),
                    right_trigger: axis(sys::SDL_GAMEPAD_AXIS_RIGHT_TRIGGER),
                    a: button(sys::SDL_GAMEPAD_BUTTON_SOUTH),
                    b: button(sys::SDL_GAMEPAD_BUTTON_EAST),
                    x: button(sys::SDL_GAMEPAD_BUTTON_WEST),
                    y: button(sys::SDL_GAMEPAD_BUTTON_NORTH),
                    start: button(sys::SDL_GAMEPAD_BUTTON_START),
                    back: button(sys::SDL_GAMEPAD_BUTTON_BACK),
                    guide: button(sys::SDL_GAMEPAD_BUTTON_GUIDE),
                    left_shoulder: button(sys::SDL_GAMEPAD_BUTTON_LEFT_SHOULDER),
                    right_shoulder: button(sys::SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER),
                    left_stick: button(sys::SDL_GAMEPAD_BUTTON_LEFT_STICK),
                    right_stick: button(sys::SDL_GAMEPAD_BUTTON_RIGHT_STICK),
                    dpad_left: button(sys::SDL_GAMEPAD_BUTTON_DPAD_LEFT),
                    dpad_right: button(sys::SDL_GAMEPAD_BUTTON_DPAD_RIGHT),
                    dpad_up: button(sys::SDL_GAMEPAD_BUTTON_DPAD_UP),
                    dpad_down: button(sys::SDL_GAMEPAD_BUTTON_DPAD_DOWN),
                });
            }
        }
    }

    /// Menu navigation in XInput bits ([`rea_launcher::pad`]): the pad's
    /// buttons and stick, and the hat (a wheel's d-pad).
    pub fn nav_bits(&self) -> u16 {
        self.pad.map_or(0, |p| p.nav_bits()) | pad_map::hat_bits(self.hat)
    }

    /// The d-pad or hat switch alone (never the left stick), in XInput bits
    /// ([`rea_launcher::pad::DPAD_UP`]..[`rea_launcher::pad::DPAD_RIGHT`]).
    pub fn dpad_bits(&self) -> u16 {
        self.pad.map_or(0, |p| p.dpad_bits()) | pad_map::hat_bits(self.hat)
    }

    /// Pad rumble, both motors at `strength` (0..1). Called every tick, it
    /// reaches the pad only on a start, a stop, or every
    /// [`RUMBLE_EVERY`](crate::policy::RUMBLE_EVERY).
    pub fn rumble(&mut self, strength: f32) {
        let level = rumble_level(strength);
        if let Some(pad) = self.controller
            && self.rumble.due(level, Instant::now())
        {
            // SAFETY: the gamepad is open while self lives.
            unsafe { sys::SDL_RumbleGamepad(pad.as_ptr(), level, level, RUMBLE_HOLD_MS) };
        }
    }

    fn shape(&self) -> DeviceShape {
        DeviceShape {
            vid: self.id.vid,
            pid: self.id.pid,
            kind: self.kind,
            axes: self.state.axes.len(),
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: we opened these and close each once.
        unsafe {
            if let Some(pad) = self.controller {
                sys::SDL_CloseGamepad(pad.as_ptr());
            }
            sys::SDL_CloseJoystick(self.raw());
        }
    }
}

/// Every device SDL sees (spare HID interfaces left out), kept current by
/// [`Devices::pump`], and the force feedback of the one wheel in use.
pub struct Devices<'sdl> {
    sdl: &'sdl Sdl,
    /// Declared first: dropped (closed) before the devices it came from.
    haptic: Option<Haptic>,
    retry: Retry,
    policy: HapticPolicy,
    list: Vec<Device>,
    skipped: Vec<DeviceId>,
    rescan: Rescan,
}

impl<'sdl> Devices<'sdl> {
    /// Opens every device now.
    pub fn new(sdl: &'sdl Sdl, policy: HapticPolicy) -> Devices<'sdl> {
        let mut devices = Devices {
            sdl,
            haptic: None,
            retry: Retry::default(),
            policy,
            list: Vec::new(),
            skipped: Vec::new(),
            rescan: Rescan::new(RESCAN_EVERY),
        };
        sdl.pump_events();
        devices.scan();
        devices.rescan.done(Instant::now());
        devices
    }

    /// Handles SDL's events and reads every device; true when the list
    /// changed (a rescan at most every [`RESCAN_EVERY`], and an event
    /// inside that window is kept for the next one).
    pub fn pump(&mut self) -> bool {
        let changed = self.sdl.pump_events();
        let lost = self.list.iter().any(|d| !d.is_attached());
        self.rescan.note(changed || lost);
        let rescanned = self.rescan.due(Instant::now());
        if rescanned {
            self.scan();
        }
        for d in &mut self.list {
            d.read();
        }
        rescanned
    }

    fn scan(&mut self) {
        // force feedback first: SDL wants it closed before its joystick
        self.haptic = None;
        self.retry.clear();
        self.list.clear();
        let mut all: Vec<Device> = self
            .sdl
            .joystick_ids()
            .into_iter()
            .filter_map(Device::open)
            .collect();
        if !all.is_empty() {
            // DirectInput8 populates axis values on its first update pass
            // rather than inside SDL_OpenJoystick. Refresh once so initial
            // resting pedal positions are visible immediately on open/rescan.
            self.sdl.update_devices();
            for d in &mut all {
                d.read();
                if wheel::guess_pedals(&d.initial) == (None, None)
                    && wheel::guess_pedals(&d.state) != (None, None)
                {
                    d.initial = d.state.clone();
                }
            }
        }
        let shapes: Vec<DeviceShape> = all.iter().map(Device::shape).collect();
        self.skipped.clear();
        for (i, d) in all.into_iter().enumerate() {
            if wheel::is_spare_interface(&shapes, i) {
                self.skipped.push(d.id.clone());
            } else {
                self.list.push(d);
            }
        }
    }

    pub fn list(&self) -> &[Device] {
        &self.list
    }

    /// Devices left out as spare interfaces of another one (for the log).
    pub fn skipped(&self) -> &[DeviceId] {
        &self.skipped
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut Device> {
        self.list.get_mut(index)
    }

    /// Drives the force feedback of the wheel at `index`, opening it the
    /// first time (or after a rescan, or [`HapticPolicy::retry_after`]
    /// after it refused). Returns a line for the log when it opened, or
    /// the first time a device refused; a device without force feedback
    /// is left alone, without a line.
    pub fn force_feedback(&mut self, index: usize, out: &FfbOutput) -> Option<String> {
        let device = self.list.get(index)?;
        if !device.haptic {
            // Nothing to open: no note, no retries (a wheel without a motor).
            self.haptic = None;
            return None;
        }
        let mut note = None;
        if self
            .haptic
            .as_ref()
            .is_none_or(|h| h.instance() != device.instance)
        {
            self.haptic = None;
            let now = Instant::now();
            if !self
                .retry
                .may_try(device.instance, now, self.policy.retry_after)
            {
                return None;
            }
            match Haptic::open(device, self.policy) {
                Ok(h) => {
                    note = Some(format!(
                        "ffb: {} on \"{}\"",
                        h.description(),
                        device.id.name
                    ));
                    self.retry.clear();
                    self.haptic = Some(h);
                }
                Err(e) => {
                    // Said once per device; the retries stay quiet.
                    let news = self.retry.failed(device.instance, now);
                    return news.then(|| format!("ffb: \"{}\": {e}", device.id.name));
                }
            }
        }
        if let Some(h) = &mut self.haptic {
            h.apply(out);
        }
        note
    }

    /// Releases the wheel: no force, effects stopped and closed (a pad
    /// took over, the game ended).
    pub fn release_force_feedback(&mut self) {
        if let Some(mut h) = self.haptic.take() {
            h.stop();
        }
    }

    /// The effects running on the device at `index`, if it is the one
    /// with force feedback open.
    pub fn force_feedback_description(&self, index: usize) -> Option<&str> {
        let device = self.list.get(index)?;
        self.haptic
            .as_ref()
            .filter(|h| h.instance() == device.instance)
            .map(Haptic::description)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SDL starts without a display (no video subsystem), once per
    /// process; device lists are whatever this machine has, so only the
    /// shape is checked.
    #[test]
    fn sdl_starts_headless_once_and_lists_devices() {
        let sdl = Sdl::init(&[("SDL_JOYSTICK_HIDAPI", "0")]).expect("SDL starts without a display");
        assert!(Sdl::init(&[]).is_err(), "a second SDL is refused");
        #[cfg(windows)]
        {
            // Regression test for rea-teknoparrot-initial-d-series#53:
            // SDL3's CMake gates HAVE_DINPUT_H behind SDL_DIRECTX (off when
            // both SDL_AUDIO and SDL_VIDEO are disabled), which dropped
            // SDL_JOYSTICK_DINPUT and SDL_HAPTIC_DINPUT on Windows. When the
            // DirectInput8 backend is compiled in, SDL_Init loads dinput8.dll.
            let dinput8 = unsafe {
                windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(windows_sys::w!(
                    "dinput8.dll"
                ))
            };
            assert!(
                !dinput8.is_null(),
                "SDL3 must compile and initialise its DirectInput8 joystick and haptic backend on Windows"
            );
        }
        let mut devices = Devices::new(&sdl, HapticPolicy::default());
        devices.pump();
        for (i, d) in devices.list().iter().enumerate() {
            assert!(d.is_attached());
            assert_eq!(d.state.axes.len(), d.initial.axes.len());
            assert_eq!(d.pad.is_some(), d.kind == Kind::Pad);
            assert!(
                devices.force_feedback_description(i).is_none(),
                "nothing opened yet"
            );
        }
        assert!(
            devices
                .force_feedback(usize::MAX, &FfbOutput::default())
                .is_none()
        );
        devices.release_force_feedback();
        drop(devices);
        drop(sdl);
        let again = Sdl::init(&[]).expect("SDL starts again after a drop");
        drop(again);
        assert!(Sdl::init(&[("bad\0hint", "1")]).is_err());
        assert!(Sdl::init(&[]).is_ok(), "a refused start leaves SDL free");
    }
}
