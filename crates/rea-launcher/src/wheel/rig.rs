//! The player's real devices behind the virtual wheel of [`super::dinput`]:
//! which wheel and pedals drive it, and what the game is shown for their
//! readings. The launcher's Wheel tab (live check, calibration) and the
//! in-game layer call the same functions here, so what the tab shows is
//! what the game gets.
//!
//! ```
//! use rea_launcher::wheel::dinput::Setup;
//! use rea_launcher::wheel::rig::{self, Device};
//! use rea_launcher::wheel::{DeviceId, DeviceState, Kind};
//!
//! let resting = DeviceState { axes: vec![0, 32_767, 32_767], buttons: vec![false; 8] };
//! let csl = Device {
//!     id: DeviceId { name: "FANATEC CSL DD".into(), vid: 0x0eb7, pid: 0x0020, guid: "{a}".into() },
//!     kind: Kind::Wheel,
//!     axes: 3,
//!     buttons: 8,
//!     ffb: true,
//!     initial: resting.clone(),
//!     state: resting,
//! };
//! let devices = [csl];
//! let setup = Setup::default();
//! let rig = rig::pick(&devices, &setup, None).expect("a wheel");
//! let profile = rig::profile(None, &devices, rig);
//! let controls = rig::virtual_controls(&setup, &profile, &devices[0].state, None);
//! assert_eq!((controls.steer, controls.accel), (0.0, 0.0));
//! ```

use std::time::{Duration, Instant};

use super::dinput::{Mode, NoButtons, Profile, Setup};
use super::wizard::Captures;
use super::{
    Controls, DeviceId, DeviceState, Kind, PedalAxis, Source, WheelCandidate, find_aux, known,
    pick_wheel, shape,
};
use crate::ffb::FfbSettings;

/// A game controller as DirectInput lists it, with its readings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// `guid` is the DirectInput instance GUID, as [`guid_text`] writes it.
    pub id: DeviceId,
    pub kind: Kind,
    /// How many axes, buttons it has (its state always has every axis of
    /// [`super::dinput::REAL_AXES`]).
    pub axes: usize,
    pub buttons: usize,
    /// It takes force feedback.
    pub ffb: bool,
    /// The first reading after it was opened (pedals at rest).
    pub initial: DeviceState,
    /// The latest reading.
    pub state: DeviceState,
}

/// A GUID the way [`Setup`]'s `device` and `pedals` keys hold it:
/// `{6f1d2b61-d5a0-11cf-bfc7-444553540000}`, lower case.
pub fn guid_text(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> String {
    let [a, b, c, d, e, f, g, h] = data4;
    format!(
        "{{{data1:08x}-{data2:04x}-{data3:04x}-{a:02x}{b:02x}-{c:02x}{d:02x}{e:02x}{f:02x}{g:02x}{h:02x}}}"
    )
}

/// Whether two instance GUIDs name the same device: without case or
/// surrounding blanks (hand edits, other tools), never two empty ones.
pub fn same_guid(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

/// `DI8DEVTYPE_GAMEPAD` and `DI8DEVTYPE_DRIVING`: a `dwDevType`'s low byte.
pub const DEVTYPE_GAMEPAD: u32 = 0x15;
pub const DEVTYPE_DRIVING: u32 = 0x16;

/// What a DirectInput device is: [`super::classify`] of its USB ids, with
/// `DI8DEVTYPE_DRIVING` as a wheel type and `DI8DEVTYPE_GAMEPAD` as a game
/// controller.
pub fn kind(vid: u16, pid: u16, dev_type: u32, axes: usize) -> Kind {
    let class = dev_type & 0xff;
    super::classify(&super::DeviceFacts {
        vid,
        pid,
        sdl_wheel_type: class == DEVTYPE_DRIVING,
        game_controller: class == DEVTYPE_GAMEPAD,
        axes,
    })
}

/// The USB ids in a DirectInput product GUID, when DirectInput put them
/// there (`Data1` = PID << 16 | VID, `Data4` ending in "PIDVID"); else
/// 0, 0.
pub fn product_ids(data1: u32, data4: [u8; 8]) -> (u16, u16) {
    if &data4[2..] == b"PIDVID" {
        (data1 as u16, (data1 >> 16) as u16)
    } else {
        (0, 0)
    }
}

/// A `DIJOYSTATE2` as a [`DeviceState`]: `axes` are its `lX`, `lY`, `lZ`,
/// `lRx`, `lRy`, `lRz` and `rglSlider` read at
/// [`super::dinput::REAL_RANGE`] (clamped to `i16`), then the first
/// `count` of `buttons` (`rgbButtons`).
pub fn reading(axes: [i32; 8], buttons: &[u8], count: usize) -> DeviceState {
    DeviceState {
        axes: axes
            .iter()
            .map(|&v| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16)
            .collect(),
        buttons: buttons.iter().take(count).map(|&b| b & 0x80 != 0).collect(),
    }
}

/// A `DIJOYSTATE2`'s size: what [`joystate2`] reads.
pub const JOYSTATE2_SIZE: usize = 272;

/// A `DIJOYSTATE2` as its bytes (both sides read it with
/// `c_dfDIJoystick2`, so its layout is fixed): the eight axes of
/// [`super::dinput::REAL_AXES`] at offsets 0..32 ([`reading`]), the first
/// active hat among `rgdwPOV[0..4]` at 32..48 (normalizing drivers that
/// report a centred hat as `0x0000FFFF`, `LOWORD(dwPOV) == 0xFFFF`, to
/// `u32::MAX`), and the first `buttons` buttons from 48. `None` for a
/// buffer smaller than [`JOYSTATE2_SIZE`].
pub fn joystate2(bytes: &[u8], buttons: usize) -> Option<(DeviceState, u32)> {
    if bytes.len() < JOYSTATE2_SIZE {
        return None;
    }
    let word =
        |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let axes = std::array::from_fn(|i| word(4 * i) as i32);
    let pov = (0..4)
        .map(|i| word(32 + 4 * i))
        .find(|&w| (w & 0xFFFF) != 0xFFFF)
        .unwrap_or(u32::MAX);
    Some((reading(axes, &bytes[48..176], buttons.min(128)), pov))
}

/// The devices that drive the virtual wheel, as indices into the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rig {
    pub wheel: usize,
    /// Pedals on their own USB device; `None`: on the wheel.
    pub pedals: Option<usize>,
}

/// Whether a device may drive without being picked by hand: a wheel we
/// know by model, or one that takes force feedback. A wheel maker's other
/// devices (Fanatec's USB pedals, shifters, button boxes) look like wheels
/// to [`super::classify`] but are neither.
fn drives_unasked(d: &Device) -> bool {
    d.kind == Kind::Wheel && (d.ffb || known::lookup(d.id.vid, d.id.pid).is_some())
}

/// The wheel and pedals to drive with: the wheel by [`pick_wheel`] among
/// the wheels and the device picked by hand (`setup.wheel.device`, which
/// may be one [`super::classify`] doesn't call a wheel); the pedals picked
/// by hand (`setup.pedals`; `None` while they are unplugged), else the
/// saved profile's `aux` device ([`find_aux`]), else on the wheel. `None`
/// without a wheel.
pub fn pick(devices: &[Device], setup: &Setup, saved: Option<&Profile>) -> Option<Rig> {
    let chosen = setup.wheel.device.as_str();
    let pool: Vec<usize> = (0..devices.len())
        .filter(|&i| drives_unasked(&devices[i]) || same_guid(&devices[i].id.guid, chosen))
        .collect();
    let candidates: Vec<WheelCandidate> = pool
        .iter()
        .map(|&i| WheelCandidate {
            vid: devices[i].id.vid,
            pid: devices[i].id.pid,
            path: &devices[i].id.guid,
            haptic: devices[i].ffb,
        })
        .collect();
    let wheel = pool[pick_wheel(&candidates, saved.map(|p| &p.wheel), chosen)?];
    let pedals = if setup.pedals.is_empty() {
        let ids: Vec<DeviceId> = devices.iter().map(|d| d.id.clone()).collect();
        saved
            .and_then(|p| p.aux.as_ref())
            .and_then(|aux| find_aux(&ids, aux, wheel))
    } else {
        (0..devices.len()).find(|&i| i != wheel && same_guid(&devices[i].id.guid, &setup.pedals))
    };
    Some(Rig { wheel, pedals })
}

/// The calibration to read `rig` with: `saved` when it is for the same
/// wheel model, else a guess from the wheel's resting axes; and when the
/// pedals are a device the profile doesn't know, their axes guessed from
/// where they rest (pedals rest at one end of their axis).
pub fn profile(saved: Option<&Profile>, devices: &[Device], rig: Rig) -> Profile {
    let wheel = &devices[rig.wheel];
    let same_model = |id: &DeviceId| (id.vid, id.pid) == (wheel.id.vid, wheel.id.pid);
    let mut profile = match saved {
        Some(p) if same_model(&p.wheel) => p.clone(),
        _ => {
            let mut p = Profile::guess(wheel.id.clone(), &wheel.initial, None);
            let (gas, brake) = wheel_pedals(wheel.id.vid, &wheel.initial);
            p.gas = gas.map(|a| (Source::Wheel, a));
            p.brake = brake.map(|a| (Source::Wheel, a));
            p
        }
    };
    if let Some(pedals) = rig.pedals.map(|i| &devices[i])
        && profile
            .aux
            .as_ref()
            .is_none_or(|aux| (aux.vid, aux.pid) != (pedals.id.vid, pedals.id.pid))
    {
        profile.forget_aux();
        profile.aux = Some(pedals.id.clone());
        let (gas, brake) = resting_pedals(&pedals.initial);
        profile.gas = gas.map(|p| (Source::Aux, p)).or(profile.gas);
        profile.brake = brake.map(|p| (Source::Aux, p)).or(profile.brake);
    }
    profile
}

/// How long the pedals' guessed resting positions must hold before
/// [`RestWatch`] takes them: a pedal pressed to the end of its travel reads
/// like one resting there, so a reading where the player happens to be
/// pressing one must not become its rest.
pub const REST_HOLD: Duration = Duration::from_secs(2);

/// Watches one device's readings for where its pedals rest, for a guess
/// ([`profile`] reads `initial`): a reading counts once the pedals it shows
/// resting at an end of their axes (which axes, which end) have stayed so
/// for [`REST_HOLD`]. Until then none is taken, and the pedals read
/// released. A DirectInput device's first readings can be all zeros until
/// it sends a report, which a wheel standing still may not do for a while
/// (rea-launcher-sdk#5); a pedal held down at the first report reads as
/// resting at that end until it is let go, which restarts the wait.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RestWatch {
    /// The pedals of the reading being watched: axis, resting high.
    shown: Vec<(usize, bool)>,
    since: Option<Instant>,
    rest: Option<DeviceState>,
}

impl RestWatch {
    /// Sees a reading at `now`; `wheel`: the device's axis 0 is steering,
    /// not a pedal. True when it confirms the resting reading.
    pub fn see(&mut self, now: Instant, state: &DeviceState, wheel: bool) -> bool {
        self.see_for(now, state, wheel.then_some(0))
    }

    /// Like [`RestWatch::see`], passing the wheel's USB vendor ID (`Some`)
    /// so vendor-specific `DIJOYSTATE2` pedal slots ([`wheel_pedals`]) are
    /// watched instead of rim clutch paddles (`None`: separate pedal unit).
    pub fn see_for(&mut self, now: Instant, state: &DeviceState, wheel_vid: Option<u16>) -> bool {
        if self.rest.is_some() {
            return false;
        }
        let (gas, brake) = match wheel_vid {
            Some(vid) => wheel_pedals(vid, state),
            None => resting_pedals(state),
        };
        let shown: Vec<_> = [gas, brake]
            .into_iter()
            .flatten()
            .map(|p| (p.axis, p.rest > 0))
            .collect();
        if shown.is_empty() || shown != self.shown {
            self.since = (!shown.is_empty()).then_some(now);
            self.shown = shown;
            return false;
        }
        if self
            .since
            .is_some_and(|t| now.duration_since(t) >= REST_HOLD)
        {
            self.rest = Some(state.clone());
            return true;
        }
        false
    }

    /// The confirmed resting reading.
    pub fn rest(&self) -> Option<&DeviceState> {
        self.rest.as_ref()
    }
}

fn pedal_at(state: &DeviceState, axis: usize) -> Option<PedalAxis> {
    let v = *state.axes.get(axis)?;
    (v.unsigned_abs() > 24_000).then_some(PedalAxis {
        axis,
        rest: if v > 0 { 32_767 } else { -32_768 },
        peak: if v > 0 { -32_768 } else { 32_767 },
    })
}

/// The wheel's own accelerator and brake in a `DIJOYSTATE2` reading
/// (`REAL_AXES`: `lX, lY, lZ, lRx, lRy, lRz, rglSlider`). Logitech wheels
/// put the accelerator on `lY` (1) and the brake on `lRz` (5); bases with
/// dual-clutch paddles on the rim (RS50 `046d:c276`, PRO Wheel;
/// rea-outrun-2006#7) also rest `lRx` (3) and `lRy` (4) high, ahead of
/// `lRz`.
fn wheel_pedals(vid: u16, state: &DeviceState) -> (Option<PedalAxis>, Option<PedalAxis>) {
    if vid == known::LOGITECH
        && state.axes.len() >= 6
        && let (Some(gas), Some(brake)) = (pedal_at(state, 1), pedal_at(state, 5))
    {
        return (Some(gas), Some(brake));
    }
    super::guess_pedals(state)
}

/// The first two axes of a pedal device resting beyond ±24000, as
/// accelerator and brake ([`super::guess_pedals`] without the wheel's
/// steering axis to skip).
fn resting_pedals(state: &DeviceState) -> (Option<PedalAxis>, Option<PedalAxis>) {
    let mut resting = state
        .axes
        .iter()
        .enumerate()
        .filter(|(_, v)| v.unsigned_abs() > 24_000)
        .map(|(axis, &v)| PedalAxis {
            axis,
            rest: if v > 0 { 32_767 } else { -32_768 },
            peak: if v > 0 { -32_768 } else { 32_767 },
        });
    (resting.next(), resting.next())
}

/// What the virtual wheel shows the game for these readings:
/// [`Profile::read`] (steering lock, pedal calibration and inversion),
/// then the steering deadzone and curve ([`shape`]). `aux` is the pedal
/// device's reading, `None` while it is unplugged or there is none.
pub fn virtual_controls(
    setup: &Setup,
    profile: &Profile,
    wheel: &DeviceState,
    aux: Option<&DeviceState>,
) -> Controls {
    let mut controls = profile.read(&setup.wheel, wheel, aux);
    controls.steer = shape(controls.steer, setup.deadzone_fraction(), setup.linearity);
    controls
}

/// Whether the in-game layer shows the game the virtual wheel, for these
/// attached devices: never when `Off`, always when `On`, and when `Auto`
/// only with a wheel to drive it ([`pick`]: a wheel, or the device picked
/// by hand). The launcher asks before it starts the game (to seed the
/// game's controls only then); the layer asks as the game starts.
pub fn shows_virtual_wheel(setup: &Setup, devices: &[Device]) -> bool {
    match setup.mode {
        Mode::Off => false,
        Mode::On => true,
        Mode::Auto => pick(devices, setup, None).is_some(),
    }
}

/// Takes what the pedal wizard captured into `profile`, `order` being the
/// devices it watched (the wheel first, as [`super::wizard`] wants), and
/// points `setup.pedals` at the pedals' device (empty: on the wheel), so
/// [`pick`] finds the pedals that were calibrated.
pub fn calibrate(
    profile: &mut Profile,
    setup: &mut Setup,
    captures: &Captures<NoButtons>,
    order: &[DeviceId],
) {
    profile.apply(captures, order);
    let on_aux = [profile.gas, profile.brake]
        .iter()
        .any(|p| p.is_some_and(|(src, _)| src == Source::Aux));
    setup.pedals = match (&profile.aux, on_aux) {
        (Some(aux), true) => aux.guid.clone(),
        _ => String::new(),
    };
}

/// The new [`super::dinput::FILE`] text: `existing` with the setup's keys
/// and, when there is one, the calibration's; `header` starts a new file.
pub fn save(existing: &str, setup: &Setup, profile: Option<&Profile>, header: &str) -> String {
    let text = setup.to_cfg(existing, header);
    match profile {
        Some(p) => p.to_cfg(&text, ""),
        None => text,
    }
}

/// The progress of a force-feedback test.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FfbTest {
    #[default]
    Idle,
    Playing,
    Done,
    /// What went wrong, for the player.
    Failed(String),
}

/// The launcher's view of the devices: DirectInput on Windows and Wine
/// (`rea_launcher_win32::dinput`), a [`Fixed`] list in tests. Calls never
/// block for long: the device work runs elsewhere.
pub trait WheelDevices {
    /// The controllers attached now, with their latest readings.
    fn devices(&mut self) -> Vec<Device>;
    /// List the devices again now instead of at the next rescan.
    fn refresh(&mut self);
    /// Play [`crate::ffb::test_pattern`] on the device with this instance
    /// GUID, at `settings`' strength and direction.
    fn ffb_test(&mut self, guid: &str, settings: FfbSettings);
    fn ffb_status(&mut self) -> FfbTest;
}

/// A device list that changes only when a test changes it, recording what
/// was asked of it.
#[derive(Debug, Clone, Default)]
pub struct Fixed {
    pub devices: Vec<Device>,
    pub refreshes: usize,
    /// Every force-feedback test asked for.
    pub tests: Vec<(String, FfbSettings)>,
    pub status: FfbTest,
}

impl WheelDevices for Fixed {
    fn devices(&mut self) -> Vec<Device> {
        self.devices.clone()
    }

    fn refresh(&mut self) {
        self.refreshes += 1;
    }

    fn ffb_test(&mut self, guid: &str, settings: FfbSettings) {
        self.tests.push((guid.to_owned(), settings));
        self.status = FfbTest::Playing;
    }

    fn ffb_status(&mut self) -> FfbTest {
        self.status.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wheel::wizard::{Status, Step, Wizard};
    use crate::wheel::{SteeringLock, apply_lock, known};

    fn device(name: &str, vid: u16, pid: u16, guid: &str, kind: Kind, axes: Vec<i16>) -> Device {
        let state = DeviceState {
            axes,
            buttons: vec![false; 12],
        };
        Device {
            id: DeviceId {
                name: name.into(),
                vid,
                pid,
                guid: guid.into(),
            },
            kind,
            axes: state.axes.len(),
            buttons: 12,
            ffb: kind == Kind::Wheel,
            initial: state.clone(),
            state,
        }
    }

    /// A CSL DD (pedals into the base on axes 1 and 2, resting high), a
    /// pad, and separate pedals resting low on axes 0 and 1.
    fn rig() -> Vec<Device> {
        vec![
            device("Xbox pad", 0x045e, 0x028e, "{pad}", Kind::Pad, vec![0; 8]),
            device(
                "FANATEC CSL DD",
                0x0eb7,
                0x0020,
                "{csl}",
                Kind::Wheel,
                vec![0, 32_767, 32_767, 0, 0, 0, 0, 0],
            ),
            device(
                "Heusinkveld Sprint",
                0x30b7,
                0x1001,
                "{pedals}",
                Kind::Other,
                vec![-32_768, -32_768, 0, 0, 0, 0, 0, 0],
            ),
        ]
    }

    #[test]
    fn guids_are_written_as_the_contract_keeps_them() {
        let text = guid_text(
            0x6f1d2b61,
            0xd5a0,
            0x11cf,
            [0xbf, 0xc7, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00],
        );
        assert_eq!(text, "{6f1d2b61-d5a0-11cf-bfc7-444553540000}");
        assert_eq!(
            guid_text(1, 2, 3, [0; 8]),
            "{00000001-0002-0003-0000-000000000000}"
        );
    }

    #[test]
    fn directinput_facts_become_kinds_ids_and_readings() {
        assert_eq!(kind(0x0eb7, 0x0020, 0x0001_0216, 6), Kind::Wheel);
        assert_eq!(kind(0x1209, 0x0001, DEVTYPE_DRIVING, 3), Kind::Wheel);
        assert_eq!(kind(0x045e, 0x028e, DEVTYPE_GAMEPAD, 4), Kind::Pad);
        assert_eq!(kind(0x1209, 0x0001, 0x14, 2), Kind::Other);
        let pidvid = [0, 0, b'P', b'I', b'D', b'V', b'I', b'D'];
        assert_eq!(product_ids(0x0020_0eb7, pidvid), (0x0eb7, 0x0020));
        assert_eq!(product_ids(0x0020_0eb7, [0; 8]), (0, 0));
        let r = reading(
            [-40_000, 0, 0, 0, 0, 0, 5, 70_000],
            &[0, 0x80, 0, 0, 0, 0x80],
            4,
        );
        assert_eq!(r.axes, vec![-32_768, 0, 0, 0, 0, 0, 5, 32_767]);
        assert_eq!(r.buttons, vec![false, true, false, false]);

        let mut raw = vec![0u8; JOYSTATE2_SIZE];
        for (i, v) in [-40_000i32, 1, 2, 3, 4, 5, 6, 70_000].iter().enumerate() {
            raw[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
        raw[32..36].copy_from_slice(&9_000u32.to_le_bytes());
        raw[48 + 2] = 0x80;
        let (state, pov) = joystate2(&raw, 3).unwrap();
        assert_eq!(state.axes, vec![-32_768, 1, 2, 3, 4, 5, 6, 32_767]);
        assert_eq!((state.buttons, pov), (vec![false, false, true], 9_000));
        assert_eq!(joystate2(&raw[..100], 3), None);

        // Some Windows DirectInput drivers report centred hats as 0x0000FFFF
        // (LOWORD == 0xFFFF), and multi-hat rims may put the D-pad on rgdwPOV[1].
        for i in 0..4 {
            raw[32 + 4 * i..36 + 4 * i].copy_from_slice(&0x0000_FFFFu32.to_le_bytes());
        }
        assert_eq!(joystate2(&raw, 3).unwrap().1, u32::MAX);
        raw[36..40].copy_from_slice(&18_000u32.to_le_bytes());
        assert_eq!(joystate2(&raw, 3).unwrap().1, 18_000);
    }

    #[test]
    fn the_wheel_is_picked_and_the_pedals_follow_the_setup() {
        let devices = rig();
        let mut setup = Setup::default();
        assert_eq!(
            pick(&devices, &setup, None),
            Some(Rig {
                wheel: 1,
                pedals: None
            })
        );
        setup.pedals = "{pedals}".into();
        assert_eq!(pick(&devices, &setup, None).unwrap().pedals, Some(2));
        setup.pedals = "{unplugged}".into();
        assert_eq!(pick(&devices, &setup, None).unwrap().pedals, None);
        // the wheel itself is never its own pedals
        setup.pedals = "{csl}".into();
        assert_eq!(pick(&devices, &setup, None).unwrap().pedals, None);
    }

    #[test]
    fn guids_compare_without_case() {
        let devices = rig();
        let mut setup = Setup::default();
        setup.wheel.device = "{CSL}".into();
        setup.pedals = " {Pedals} ".into();
        assert_eq!(
            pick(&devices, &setup, None),
            Some(Rig {
                wheel: 1,
                pedals: Some(2)
            })
        );
        assert!(same_guid("{AbC}", "{abc}"));
        assert!(!same_guid("", ""), "no GUID is no match");
    }

    #[test]
    fn a_device_picked_by_hand_drives_even_when_it_isnt_called_a_wheel() {
        let devices = rig();
        let mut setup = Setup::default();
        setup.wheel.device = "{pedals}".into();
        assert_eq!(pick(&devices, &setup, None).unwrap().wheel, 2);
        setup.wheel.device = "{gone}".into();
        assert_eq!(
            pick(&devices, &setup, None).unwrap().wheel,
            1,
            "unplugged: automatic"
        );
    }

    #[test]
    fn the_virtual_wheel_shows_by_mode_and_by_what_is_attached() {
        let devices = rig();
        let pad_only = &devices[..1];
        let mut setup = Setup::default();
        assert!(shows_virtual_wheel(&setup, &devices));
        assert!(!shows_virtual_wheel(&setup, pad_only));
        assert!(!shows_virtual_wheel(&setup, &[]));
        setup.wheel.device = "{pad}".into();
        assert!(shows_virtual_wheel(&setup, pad_only), "picked by hand");
        setup.mode = Mode::On;
        assert!(shows_virtual_wheel(&setup, &[]));
        setup.mode = Mode::Off;
        assert!(!shows_virtual_wheel(&setup, &devices));
    }

    #[test]
    fn a_wheel_makers_pedals_alone_are_not_a_wheel() {
        // Fanatec ClubSport pedals on their own USB: a wheel vendor, axes,
        // no force feedback, not a wheel model.
        let mut pedals = device(
            "ClubSport Pedals",
            0x0eb7,
            0x183b,
            "{p}",
            Kind::Wheel,
            vec![0; 8],
        );
        pedals.ffb = false;
        let setup = Setup::default();
        assert_eq!(pick(std::slice::from_ref(&pedals), &setup, None), None);
        assert!(!shows_virtual_wheel(&setup, std::slice::from_ref(&pedals)));
        let by_hand = Setup {
            wheel: crate::wheel::WheelSettings {
                device: "{p}".into(),
                ..setup.wheel.clone()
            },
            ..setup
        };
        assert!(
            pick(&[pedals], &by_hand, None).is_some(),
            "a hand pick still drives"
        );
    }

    #[test]
    fn no_wheel_no_rig() {
        let devices = vec![rig().remove(0)];
        assert_eq!(pick(&devices, &Setup::default(), None), None);
        assert_eq!(pick(&[], &Setup::default(), None), None);
    }

    #[test]
    fn calibrated_aux_pedals_are_found_without_a_hand_pick() {
        let devices = rig();
        let mut saved = profile(
            None,
            &devices,
            Rig {
                wheel: 1,
                pedals: Some(2),
            },
        );
        saved.aux.as_mut().unwrap().guid = "{other port}".into();
        let rig = pick(&devices, &Setup::default(), Some(&saved)).unwrap();
        assert_eq!(rig.pedals, Some(2), "same model on another port");
    }

    #[test]
    fn a_profile_is_guessed_or_taken_from_the_saved_one() {
        let devices = rig();
        let guessed = profile(
            None,
            &devices,
            Rig {
                wheel: 1,
                pedals: None,
            },
        );
        assert_eq!(guessed.rotation, 1080);
        assert_eq!(
            guessed.gas.map(|(s, p)| (s, p.axis)),
            Some((Source::Wheel, 1))
        );
        assert_eq!(
            guessed.brake.map(|(s, p)| (s, p.axis)),
            Some((Source::Wheel, 2))
        );

        let mut saved = guessed.clone();
        saved.rotation = 900;
        assert_eq!(
            profile(
                Some(&saved),
                &devices,
                Rig {
                    wheel: 1,
                    pedals: None
                }
            ),
            saved
        );
        let mut other = saved.clone();
        other.wheel.pid = 0x0e03;
        assert_eq!(
            profile(
                Some(&other),
                &devices,
                Rig {
                    wheel: 1,
                    pedals: None
                }
            ),
            guessed,
            "another model's profile is not used"
        );
    }

    #[test]
    fn new_separate_pedals_are_guessed_from_where_they_rest() {
        let devices = rig();
        let p = profile(
            None,
            &devices,
            Rig {
                wheel: 1,
                pedals: Some(2),
            },
        );
        assert_eq!(p.aux.as_ref().map(|a| a.guid.as_str()), Some("{pedals}"));
        let gas = p.gas.unwrap();
        assert_eq!((gas.0, gas.1.axis, gas.1.rest), (Source::Aux, 0, -32_768));
        assert_eq!(p.brake.map(|(s, a)| (s, a.axis)), Some((Source::Aux, 1)));
    }

    /// The live check and the game see the same numbers: the lock, then
    /// the deadzone and curve, for the same readings.
    #[test]
    fn virtual_controls_compose_lock_deadzone_and_curve() {
        let devices = rig();
        let setup = Setup {
            mode: Mode::On,
            deadzone: 10,
            linearity: 50,
            ..Setup::default()
        };
        let p = profile(
            None,
            &devices,
            Rig {
                wheel: 1,
                pedals: None,
            },
        );
        let mut wheel = devices[1].state.clone();
        wheel.axes[0] = 4_000;
        wheel.axes[1] = 0; // throttle half way
        let c = virtual_controls(&setup, &p, &wheel, None);
        let locked = apply_lock(4_000.0 / 32_767.0, 1080, SteeringLock::DEFAULT);
        let expected = shape(locked, 0.10, 50);
        assert!(
            (c.steer - expected).abs() < 1e-6,
            "{} vs {expected}",
            c.steer
        );
        assert!(c.steer > 0.0 && c.steer < locked);
        assert!((c.accel - 0.49).abs() < 0.02, "{}", c.accel);
        assert_eq!(c.brake, 0.0);

        wheel.axes[0] = 500; // inside the deadzone after the lock
        assert_eq!(virtual_controls(&setup, &p, &wheel, None).steer, 0.0);
        assert_eq!(known::lookup(0x0eb7, 0x0020).unwrap().rotation, 1080);
    }

    /// The guess reads only the first reading: a later one may show a pedal
    /// pressed to the end of its travel, which would read as its rest
    /// (the in-game layer confirms a rest with [`RestWatch`]).
    #[test]
    fn a_guess_never_takes_a_pressed_pedal_from_a_later_reading() {
        let mut csl = device(
            "FANATEC CSL DD",
            0x0eb7,
            0x0020,
            "{csl}",
            Kind::Wheel,
            vec![0; 8],
        );
        // the first report: accelerator at rest, brake floored
        csl.state.axes = vec![0, 32_767, 0, 0, -32_768, 0, 0, 0];
        let devices = [csl];
        let rig = pick(&devices, &Setup::default(), None).unwrap();
        let p = profile(None, &devices, rig);
        assert_eq!((p.gas, p.brake), (None, None));
    }

    fn csl_state(axes: [i16; 8]) -> DeviceState {
        DeviceState {
            axes: axes.to_vec(),
            buttons: vec![false; 8],
        }
    }

    /// rea-launcher-sdk#5 and its review: a CSL DD's pedals rest at +32767
    /// on axes 1 and 4. All zeros first; then a first report with the
    /// brake floored, which must not become its rest; once let go, the
    /// real rest is taken after it has held for REST_HOLD.
    #[test]
    fn a_rest_is_taken_only_once_it_has_held() {
        let t = Instant::now();
        let s = |ms: u64| t + Duration::from_millis(ms);
        let mut w = RestWatch::default();
        let zeros = csl_state([0; 8]);
        let braking = csl_state([0, 32_767, 0, 0, -32_768, 0, 0, 0]);
        let resting = csl_state([0, 32_767, 0, 0, 32_767, 0, 0, 0]);
        assert!(!w.see(s(0), &zeros, true));
        assert!(!w.see(s(5_000), &braking, true));
        assert!(!w.see(s(6_500), &braking, true), "held 1.5 s only");
        assert!(
            !w.see(s(6_600), &resting, true),
            "let go: the wait starts again"
        );
        assert!(!w.see(s(8_000), &resting, true));
        assert!(w.see(s(8_600), &resting, true));
        assert_eq!(w.rest(), Some(&resting));
        // taken: a pressed pedal changes nothing afterwards
        assert!(!w.see(s(20_000), &braking, true));
        assert_eq!(w.rest(), Some(&resting));
        let p = Profile::guess(
            DeviceId {
                name: "csl".into(),
                vid: 0x0eb7,
                pid: 0x0020,
                guid: "{csl}".into(),
            },
            w.rest().unwrap(),
            None,
        );
        assert_eq!(p.brake.map(|(_, a)| (a.axis, a.rest)), Some((4, 32_767)));
        // a combined pedal (one centred axis) pressed fully at the first
        // report is no rest either: back at the centre it shows no pedal
        let mut w = RestWatch::default();
        let floored = csl_state([0, -32_768, 0, 0, 0, 0, 0, 0]);
        assert!(!w.see(s(0), &floored, true));
        assert!(!w.see(s(1_000), &csl_state([0; 8]), true));
        assert!(!w.see(s(10_000), &csl_state([0; 8]), true));
        assert_eq!(w.rest(), None);
    }

    #[test]
    fn unplugged_pedals_read_as_released() {
        let devices = rig();
        let p = profile(
            None,
            &devices,
            Rig {
                wheel: 1,
                pedals: Some(2),
            },
        );
        let mut aux = devices[2].state.clone();
        aux.axes[0] = 32_767;
        let setup = Setup::default();
        assert!(virtual_controls(&setup, &p, &devices[1].state, Some(&aux)).accel > 0.99);
        assert_eq!(
            virtual_controls(&setup, &p, &devices[1].state, None).accel,
            0.0
        );
    }

    /// The wizard on the separate pedals, through to the saved file and
    /// back.
    #[test]
    fn a_wizard_run_becomes_the_saved_calibration() {
        let devices = rig();
        let mut setup = Setup::default();
        let mut p = profile(
            None,
            &devices,
            Rig {
                wheel: 1,
                pedals: None,
            },
        );
        let order = [devices[1].id.clone(), devices[2].id.clone()];
        let mut states = [devices[1].state.clone(), devices[2].state.clone()];
        let mut wizard = Wizard::<NoButtons>::new(vec![Step::Accelerator, Step::Brake], 0);
        let mut now = 0;
        let mut tick = |states: &[DeviceState]| {
            now += 16;
            wizard.tick(now, states)
        };
        for _ in 0..12 {
            tick(&states);
        }
        for (axis, peak) in [(1, 30_000), (0, 31_000)] {
            states[1].axes[axis] = peak;
            tick(&states);
            states[1].axes[axis] = -32_768;
            tick(&states);
        }
        let Status::Done(captures) = tick(&states) else {
            panic!("the wizard is done");
        };
        calibrate(&mut p, &mut setup, &captures, &order);
        assert_eq!(setup.pedals, "{pedals}");
        let gas = p.gas.unwrap();
        assert_eq!((gas.0, gas.1.axis, gas.1.peak), (Source::Aux, 1, 30_000));
        assert_eq!(p.brake.map(|(s, a)| (s, a.axis)), Some((Source::Aux, 0)));

        let text = save("", &setup, Some(&p), "rea_wheel.ini");
        assert_eq!(Setup::from_cfg(&text), setup);
        assert_eq!(Profile::from_cfg(&text), Some(p.clone()));
        assert_eq!(pick(&devices, &setup, Some(&p)).unwrap().pedals, Some(2));
        // saved again over itself: nothing changes
        assert_eq!(save(&text, &setup, Some(&p), "x"), text);
    }

    #[test]
    fn pedals_calibrated_on_the_wheel_clear_the_hand_pick() {
        let devices = rig();
        let mut setup = Setup {
            pedals: "{pedals}".into(),
            ..Setup::default()
        };
        let mut p = profile(
            None,
            &devices,
            Rig {
                wheel: 1,
                pedals: Some(2),
            },
        );
        let captures = Captures {
            gas: Some((
                0,
                PedalAxis {
                    axis: 1,
                    rest: 32_767,
                    peak: -32_768,
                },
            )),
            brake: Some((
                0,
                PedalAxis {
                    axis: 2,
                    rest: 32_767,
                    peak: -32_768,
                },
            )),
            ..Captures::default()
        };
        calibrate(
            &mut p,
            &mut setup,
            &captures,
            &[devices[1].id.clone(), devices[2].id.clone()],
        );
        assert_eq!(setup.pedals, "");
        assert_eq!(p.gas.map(|(s, _)| s), Some(Source::Wheel));
    }

    #[test]
    fn a_setup_alone_saves_without_profile_keys() {
        let text = save("# mine\n", &Setup::default(), None, "x");
        assert!(text.starts_with("# mine\n"));
        assert!(!text.contains("wheel_vid"));
    }

    #[test]
    fn the_fixed_list_records_what_was_asked() {
        let mut fixed = Fixed {
            devices: rig(),
            ..Fixed::default()
        };
        assert_eq!(fixed.devices().len(), 3);
        fixed.refresh();
        fixed.ffb_test("{csl}", FfbSettings::default());
        assert_eq!(fixed.refreshes, 1);
        assert_eq!(
            fixed.tests,
            vec![("{csl}".to_owned(), FfbSettings::default())]
        );
        assert_eq!(fixed.ffb_status(), FfbTest::Playing);
    }

    #[test]
    fn logitech_rs50_picks_rz_for_brake_past_resting_rim_paddles() {
        let resting = DeviceState {
            axes: vec![0, 32_767, 0, 32_767, 32_767, 32_767, 32_767, 32_767],
            buttons: vec![false; 92],
        };
        let rs50 = Device {
            id: DeviceId {
                name: "RS50 Base for PC".into(),
                vid: 0x046d,
                pid: 0xc276,
                guid: "{rs50}".into(),
            },
            kind: Kind::Wheel,
            axes: 8,
            buttons: 92,
            ffb: true,
            initial: resting.clone(),
            state: resting,
        };
        let devices = [rs50];
        let p = profile(
            None,
            &devices,
            Rig {
                wheel: 0,
                pedals: None,
            },
        );
        assert_eq!(p.gas.map(|(_, a)| a.axis), Some(1));
        assert_eq!(p.brake.map(|(_, a)| a.axis), Some(5));
        let braking = DeviceState {
            axes: vec![0, 32_767, 0, 32_767, 32_767, -32_768, 32_767, 32_767],
            buttons: vec![false; 92],
        };
        let c = virtual_controls(&Setup::default(), &p, &braking, None);
        assert_eq!((c.accel, c.brake), (0.0, 1.0));
    }
}
