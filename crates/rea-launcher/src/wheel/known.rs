//! Wheels we know by USB VID/PID, after Wanszai's table (studied in
//! rea-rad-mobile's `docs/WANSZAI_WHEELS.md` §1; from rea-rad-mobile
//! `wheel/known.rs`).
//!
//! Only what holds on every platform is kept: the name, the wheel's full
//! rotation (for the steering-lock maths) and the shift paddles' button
//! numbers. Axis numbers differ between DirectInput and the Linux drivers,
//! so pedals are found by their resting position instead
//! ([`super::guess_pedals`]) and confirmed by the setup wizard.

/// One wheel model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownWheel {
    pub vid: u16,
    pub pid: u16,
    pub name: &'static str,
    /// Lock to lock, in degrees.
    pub rotation: u16,
    /// Shift paddle buttons (right = up, left = down) on Windows.
    pub paddles: Option<(u8, u8)>,
}

pub const LOGITECH: u16 = 0x046d;
const THRUSTMASTER: u16 = 0x044f;
const FANATEC: u16 = 0x0eb7;
const MOZA: u16 = 0x346e;
/// Lite Star, the vendor ID of PXN's older wheels (V10, V12; Linux
/// `hid-ids.h` `USB_VENDOR_ID_LITE_STAR`). It used to be labelled Simagic
/// here.
const LITE_STAR_PXN: u16 = 0x11ff;
/// PXN's own vendor ID, on its direct-drive wheel bases (the VD6 is
/// `36e6:400f`; SDL added it to its wheel list in March 2026, after the
/// SDL2 we ship).
const PXN: u16 = 0x36e6;
const SIMUCUBE: u16 = 0x16d0;
/// STMicroelectronics: Simagic's and VRS's bases use its vendor ID.
const STMICRO: u16 = 0x0483;
const ASETEK: u16 = 0x2433;
const CAMMUS: u16 = 0x3416;

const fn w(vid: u16, pid: u16, name: &'static str, rotation: u16, up: u8, down: u8) -> KnownWheel {
    KnownWheel {
        vid,
        pid,
        name,
        rotation,
        paddles: Some((up, down)),
    }
}

/// Common face/menu buttons on a wheel rim (0-based SDL button indices):
/// used when no user-calibrated `wheel.ini` exists so Start, Coin/Back and
/// A/B/X/Y work out of the box on known wheels instead of leaving wheel-only
/// rigs with no buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WheelButtons {
    pub a: u8,
    pub b: u8,
    pub x: u8,
    pub y: u8,
    pub start: u8,
    pub back: u8,
}

impl WheelButtons {
    /// Generic wheel button fallback (standard HID).
    pub const GENERIC: WheelButtons = WheelButtons {
        a: 0,
        b: 1,
        x: 2,
        y: 3,
        start: 7,
        back: 6,
    };

    /// Thrustmaster FFB wheels (`044f:*`: T150, TMX, T300RS, TX, T248, T-GT),
    /// where DirectInput buttons 0 and 1 are the shift paddles and the four
    /// rim face buttons are 5 (Cross / A), 2 (Circle / B), 4 (Square / X) and
    /// 3 (Triangle / Y), with Share / View on 6 and Options / Menu on 7
    /// (rea-outrun-2006#14).
    pub const THRUSTMASTER: WheelButtons = WheelButtons {
        a: 5,
        b: 2,
        x: 4,
        y: 3,
        start: 7,
        back: 6,
    };

    /// Fanatec CSL DD / GT DD Pro / CSL Elite (`0eb7:*`, verified on a real
    /// CSL DD `0eb7:0020` via `rea-rad-mobile`'s wizard in rea-launcher-sdk#3).
    pub const FANATEC: WheelButtons = WheelButtons {
        a: 0,
        b: 3,
        x: 2,
        y: 1,
        start: 9,
        back: 8,
    };

    /// Logitech G25 / G27 / G29 / G920 / G923 (`046d:*`).
    pub const LOGITECH: WheelButtons = WheelButtons {
        a: 0,
        b: 1,
        x: 2,
        y: 3,
        start: 9,
        back: 8,
    };

    /// Default wheel button numbers for `(vid, pid)`.
    pub fn for_device(vid: u16, _pid: u16) -> WheelButtons {
        match vid {
            FANATEC => WheelButtons::FANATEC,
            LOGITECH => WheelButtons::LOGITECH,
            THRUSTMASTER => WheelButtons::THRUSTMASTER,
            _ => WheelButtons::GENERIC,
        }
    }

    /// Default wheel button numbers for `(vid, pid)`, overridden by any
    /// `btn_{a,b,x,y,start,back,exit}=wheel:N` entries present in a
    /// `wheel.ini` file (including `rea-rad-mobile`'s `btn_exit`).
    pub fn from_cfg(vid: u16, pid: u16, text: &str) -> WheelButtons {
        let mut out = Self::for_device(vid, pid);
        let keys = super::Keys::of(text);
        let wheel_btn = |key: &str| -> Option<u8> {
            let b = super::Binding::parse(keys.get(key)?)?;
            (b.source == super::Source::Wheel)
                .then(|| u8::try_from(b.button).ok())
                .flatten()
        };
        if let Some(n) = wheel_btn("btn_a") {
            out.a = n;
        }
        if let Some(n) = wheel_btn("btn_b") {
            out.b = n;
        }
        if let Some(n) = wheel_btn("btn_x") {
            out.x = n;
        }
        if let Some(n) = wheel_btn("btn_y") {
            out.y = n;
        }
        if let Some(n) = wheel_btn("btn_start") {
            out.start = n;
        }
        if let Some(n) = wheel_btn("btn_back").or_else(|| wheel_btn("btn_exit")) {
            out.back = n;
        }
        out
    }
}

/// Every wheel model we know.
pub const KNOWN: &[KnownWheel] = &[
    w(LOGITECH, 0xc298, "Logitech Driving Force Pro", 900, 4, 5),
    w(LOGITECH, 0xc299, "Logitech G25", 900, 4, 5),
    w(LOGITECH, 0xc29a, "Logitech Driving Force GT", 900, 4, 5),
    w(LOGITECH, 0xc29b, "Logitech G27", 900, 4, 5),
    w(LOGITECH, 0xc24f, "Logitech G29", 900, 4, 5),
    w(LOGITECH, 0xc262, "Logitech G920", 900, 4, 5),
    w(LOGITECH, 0xc266, "Logitech G923 (PS)", 900, 4, 5),
    w(LOGITECH, 0xc26e, "Logitech G923 (Xbox)", 900, 4, 5),
    w(THRUSTMASTER, 0xb677, "Thrustmaster T150", 900, 0, 1),
    w(THRUSTMASTER, 0xb67f, "Thrustmaster TMX", 900, 0, 1),
    w(THRUSTMASTER, 0xb66e, "Thrustmaster T300RS", 1080, 0, 1),
    w(THRUSTMASTER, 0xb669, "Thrustmaster TX", 900, 0, 1),
    w(THRUSTMASTER, 0xb696, "Thrustmaster T248", 900, 0, 1),
    w(THRUSTMASTER, 0xb684, "Thrustmaster T-GT", 1080, 0, 1),
    w(FANATEC, 0x0e03, "Fanatec CSL Elite", 1080, 0, 1),
    w(
        FANATEC,
        0x0004,
        "Fanatec CSL DD (Compatibility)",
        1080,
        0,
        1,
    ),
    w(FANATEC, 0x0005, "Fanatec CSL Elite (PS4)", 1080, 0, 1),
    w(FANATEC, 0x0020, "Fanatec CSL DD / GT DD Pro", 1080, 0, 1),
    w(MOZA, 0x0005, "MOZA R3", 900, 13, 12),
];

/// Rotation assumed for a wheel we don't know.
pub const GENERIC_ROTATION: u16 = 900;

/// Shift paddles (up, down) assumed for a wheel we don't know: Wanszai's
/// generic row.
pub const GENERIC_PADDLES: (u8, u8) = (0, 1);

/// The row for a model, if we know it.
pub fn lookup(vid: u16, pid: u16) -> Option<&'static KnownWheel> {
    KNOWN.iter().find(|k| k.vid == vid && k.pid == pid)
}

/// A direct-drive wheel base: the motor turns the rim itself, with far
/// more torque and far less damping than the belt- or gear-driven
/// wheels arcade cabinets and old PC games tuned their force feedback
/// for, so a game's centring force at full strength can rock it from
/// lock to lock (rea-teknoparrot-sega-series#6, a CSL DD cutting out).
/// Launchers start such a wheel at [`crate::ffb::DIRECT_DRIVE_STRENGTH`]
/// until the player picks a strength.
///
/// The IDs are SDL's wheel list (`SDL_joystick.c`, `wheel_devices`, 2026)
/// and Linux's `hid-ids.h`: every MOZA base (both lists; `_2` IDs too) and
/// PXN's own vendor ID (the VD series); Fanatec's Podium DD1 (`0006`) and
/// DD2 (`0007`) and CSL DD / GT DD Pro (`0020`); Logitech's PRO Racing
/// Wheel (`c268` PC, `c269` PlayStation, `c272` Xbox) and RS50 (`c276`
/// "RS50 Base for PC", rea-outrun-2006#7); Simucube 1 and 2 (`16d0` is
/// shared by open-hardware makers, so only their products); Simagic
/// (`0483:0522`) and VRS DirectForce Pro (`0483:a355`) under
/// STMicroelectronics' ID; Asetek and Cammus bases.
///
/// Fanatec `0004` is the ClubSport Wheel Base V2.5, a belt drive, but a
/// CSL DD in compatibility mode reports it too (rea-teknoparrot-sega-series#8
/// saw it): it is counted as direct drive, since starting a belt base at
/// half strength only makes it lighter, while a direct-drive base at full
/// strength can oscillate until it cuts out. Not listed, for want of an ID
/// in either source: Thrustmaster T818.
pub fn direct_drive(vid: u16, pid: u16) -> bool {
    match vid {
        MOZA | PXN => true,
        FANATEC => matches!(pid, 0x0004 | 0x0006 | 0x0007 | 0x0020),
        LOGITECH => matches!(pid, 0xc268 | 0xc269 | 0xc272 | 0xc276),
        SIMUCUBE => matches!(pid, 0x0d5a | 0x0d5f | 0x0d60 | 0x0d61),
        STMICRO => matches!(pid, 0x0522 | 0xa355),
        ASETEK => matches!(pid, 0xf300 | 0xf301 | 0xf303 | 0xf306),
        CAMMUS => matches!(pid, 0x0301 | 0x0302),
        _ => false,
    }
}

/// A vendor that makes wheels. Only a hint: Logitech and Thrustmaster make
/// gamepads too, so [`super::classify`] asks it last, after the known
/// rows, SDL's wheel type and the game-controller test.
pub fn wheel_vendor(vid: u16) -> bool {
    matches!(
        vid,
        LOGITECH | THRUSTMASTER | FANATEC | MOZA | LITE_STAR_PXN | PXN | SIMUCUBE
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owners_wheel_is_known() {
        let csl = lookup(0x0eb7, 0x0020).unwrap();
        assert_eq!(csl.name, "Fanatec CSL DD / GT DD Pro");
        assert_eq!(csl.rotation, 1080);
    }

    #[test]
    fn ids_are_unique() {
        for (i, a) in KNOWN.iter().enumerate() {
            for b in &KNOWN[i + 1..] {
                assert!(
                    (a.vid, a.pid) != (b.vid, b.pid),
                    "{} and {}",
                    a.name,
                    b.name
                );
            }
        }
    }

    #[test]
    fn unknown_ids_fall_through() {
        assert_eq!(lookup(0x1234, 0x5678), None);
        assert!(wheel_vendor(0x046d));
        assert!(wheel_vendor(0x16d0));
        assert!(!wheel_vendor(0x045e)); // Microsoft (Xbox pads)
        assert!(wheel_vendor(0x11ff)); // PXN V10 / V12
        assert!(wheel_vendor(0x36e6)); // PXN VD6
    }

    #[test]
    fn direct_drive_bases_are_told_from_geared_wheels() {
        assert!(direct_drive(0x0eb7, 0x0020), "CSL DD, PC mode");
        assert!(direct_drive(0x0eb7, 0x0004), "CSL DD, compatibility mode");
        assert!(direct_drive(0x346e, 0x0005), "MOZA R3");
        assert!(direct_drive(0x36e6, 0x400f), "PXN VD6");
        assert!(!direct_drive(0x0eb7, 0x0e03), "CSL Elite: belt");
        assert!(!direct_drive(0x046d, 0xc24f), "G29: gears");
        assert!(!direct_drive(0x16d0, 0x0001), "someone else on 16d0");
        // the review's additions, from SDL's wheel list and hid-ids.h
        for (vid, pid, name) in [
            (0x0eb7, 0x0006, "Podium DD1"),
            (0x0eb7, 0x0007, "Podium DD2"),
            (0x046d, 0xc268, "Logitech PRO Racing Wheel, PC"),
            (0x046d, 0xc272, "Logitech PRO Racing Wheel, Xbox"),
            (0x046d, 0xc276, "Logitech RS50 Base for PC"),
            (0x0483, 0x0522, "Simagic"),
            (0x2433, 0xf301, "Asetek Forte"),
            (0x3416, 0x0302, "Cammus C12"),
        ] {
            assert!(direct_drive(vid, pid), "{name}");
        }
        assert!(!direct_drive(0x0eb7, 0x0001), "ClubSport V2: belt");
        assert!(!direct_drive(0x0483, 0x5750), "another STM device");
    }

    #[test]
    fn wheel_buttons_from_cfg_overrides_defaults_with_wheel_ini() {
        let ini = "\
wheel_name=Custom DD
wheel_vid=1234
wheel_pid=5678
btn_start=wheel:11
btn_exit=wheel:10
btn_a=wheel:4
btn_b=aux:2
";
        let b = WheelButtons::from_cfg(0x1234, 0x5678, ini);
        assert_eq!(b.a, 4);
        assert_eq!(b.b, WheelButtons::GENERIC.b, "aux button ignored");
        assert_eq!(b.start, 11);
        assert_eq!(b.back, 10);
    }

    #[test]
    fn thrustmaster_face_buttons_do_not_collide_with_shift_paddles() {
        let t300 = lookup(0x044f, 0xb66e).unwrap();
        assert_eq!(t300.paddles, Some((0, 1)));
        let b = WheelButtons::for_device(t300.vid, t300.pid);
        for face in [b.a, b.b, b.x, b.y, b.start, b.back] {
            assert!(
                face != 0 && face != 1,
                "Thrustmaster face/menu button {face} collided with shift paddles (0, 1)"
            );
        }
        assert_eq!((b.a, b.b, b.x, b.y, b.back, b.start), (5, 2, 4, 3, 6, 7));
    }
}
