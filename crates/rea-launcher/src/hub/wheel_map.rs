//! The player's calibrated wheel (`wheel.ini`, [`crate::wheel::WheelProfile`])
//! as the emulators a hub starts read it themselves: Dolphin's control
//! expressions, lindbergh-loader's `controls.ini` axis names, a Flycast
//! mapping file and xemu's (Chihiro fork) `[chihiro.jvs]` codes.
//!
//! A hub that feeds the game itself (windowsarcadeloader's pipe, Dolphin's
//! pipe on Linux) reads the pedals with [`PedalAxis::read`]: their
//! calibrated rest and peak. An emulator that opens the wheel itself
//! only gets what its own configuration can say, so every backend is
//! written from the same [`EmuWheel`] and the same reading of a pedal
//! ([`PedalSpan`]), and an inverted pedal (resting at +32767, pressed
//! towards -32768, as a Fanatec CSL DD's pedals in the base) or a centred
//! one works everywhere (rea-launcher-sdk#5, rea-teknoparrot-sega-series#7
//! and #8). How much of the calibration each backend can keep:
//!
//! | Backend | Direction | Rest/peak (partial travel) |
//! |---|---|---|
//! | Dolphin ([`dolphin_pedal`]) | yes | yes, exactly (an expression) |
//! | lindbergh-loader ([`lindbergh_axis`]) | yes | no: the whole axis |
//! | Flycast 2.7 ([`flycast_mapping`]) | yes (a full-axis trigger) | no: the whole axis |
//! | xemu Chihiro fork ([`chihiro_jvs`]) | yes (a pedal binding) | no: the game's test menu calibrates |
//!
//! Axis and button numbers are SDL's (the hubs' `wheel.ini` is written
//! from SDL), which is what each of these emulators reads.
//!
//! ```
//! use rea_launcher::hub::wheel_map::{self, EmuWheel};
//! use rea_launcher::wheel::PedalAxis;
//!
//! let csl = EmuWheel {
//!     name: "FANATEC Wheel".into(),
//!     steer_axis: 0,
//!     gas: Some(PedalAxis { axis: 1, rest: 32_767, peak: -21_488 }),
//!     brake: Some(PedalAxis { axis: 4, rest: 32_767, peak: -32_768 }),
//!     ..EmuWheel::default()
//! };
//! assert_eq!(wheel_map::lindbergh_axis(0, csl.gas.unwrap()), "JOY0_AXIS_1_INVERTED");
//! assert!(wheel_map::flycast_mapping(&csl, wheel_map::FlycastShift::F355).contains("triggers = 1~,4~\n"));
//! ```

use std::fmt::Write as _;

use crate::wheel::{PedalAxis, RAW_MAX};

/// The wheel an emulator opens itself, from the hub's `wheel.ini` (or
/// the guess for a wheel nobody set up). Buttons are SDL button numbers
/// on the wheel; `None` leaves the backend's pad default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmuWheel {
    /// SDL's joystick name ("FANATEC Wheel"): Dolphin and Flycast name the
    /// device by it.
    pub name: String,
    /// SDL's GUID string.
    pub guid: String,
    /// The OS device path SDL reports (`\\?\HID#VID_0EB7&PID_0020&COL01#…`
    /// on Windows, `/dev/input/event…` on Linux); empty when unknown.
    pub path: String,
    pub steer_axis: usize,
    pub gas: Option<PedalAxis>,
    pub brake: Option<PedalAxis>,
    pub start: Option<usize>,
    pub coin: Option<usize>,
    /// The shift paddles: right (up) and left (down).
    pub gear_up: Option<usize>,
    pub gear_down: Option<usize>,
    /// The face buttons a cabinet's extra controls go to (A, B, X, Y).
    pub face: [Option<usize>; 4],
}

impl EmuWheel {
    /// The wheel's buttons for the paddles, Start and the coin, in that
    /// order of priority, a button already taken by an earlier one left
    /// out (`None`): one button never does two things.
    pub fn bound(&self) -> [Option<usize>; 4] {
        let mut out = [self.gear_up, self.gear_down, self.start, self.coin];
        for i in 1..out.len() {
            if out[..i].contains(&out[i]) {
                out[i] = None;
            }
        }
        out
    }

    /// The first of the face buttons `order` (indices into
    /// [`EmuWheel::face`]) that [`EmuWheel::bound`] hasn't taken, for a
    /// game's own extra control (OutRun's view, Crazy Taxi's jump).
    pub fn spare(&self, order: [usize; 4]) -> Option<usize> {
        let bound = self.bound();
        order
            .into_iter()
            .filter_map(|i| self.face[i])
            .find(|b| !bound.contains(&Some(*b)))
    }

    /// How xemu's fork names the device in `[input.bindings]`: its GUID
    /// and, when known, its path (`guid#path`), the identity that tells
    /// two HID collections of one wheel apart (a Fanatec CSL DD lists up to
    /// three on Windows).
    pub fn xemu_identity(&self) -> String {
        if self.path.is_empty() {
            self.guid.clone()
        } else {
            format!("{}#{}", self.guid, self.path)
        }
    }
}

/// A pedal's axis as a backend sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PedalSpan {
    /// It rests near the centre (a pad's trigger axis, some pedal sets):
    /// only one half of the axis moves, towards `positive`.
    Half { positive: bool },
    /// It rests at one end and travels the whole axis; `inverted` when it
    /// is pressed towards the axis minimum (it rests at the top: a CSL
    /// DD's pedals in the base, Logitech's).
    Full { inverted: bool },
}

/// A rest within this of the centre is a centred (half-axis) pedal.
pub const CENTRED_REST: u16 = 8000;

/// How a pedal travels, from its calibrated rest and peak.
pub fn span(p: PedalAxis) -> PedalSpan {
    if p.rest.unsigned_abs() < CENTRED_REST {
        PedalSpan::Half {
            positive: p.peak > p.rest,
        }
    } else {
        PedalSpan::Full {
            inverted: p.peak < p.rest,
        }
    }
}

/// The share of the travel a backend reads over the whole axis (or half
/// axis) that the calibrated pedal reaches: 1.0 for a full-travel pedal,
/// about 0.83 for a CSL DD accelerator stopping at -21488. What a player
/// gets at the floor from a backend that can't keep the calibration.
pub fn reach(p: PedalAxis) -> f32 {
    let travel = (f32::from(p.peak) - f32::from(p.rest)).abs();
    match span(p) {
        PedalSpan::Half { .. } => (travel / RAW_MAX).min(1.0),
        PedalSpan::Full { .. } => (travel / 65_535.0).min(1.0),
    }
}

/// A raw value as Dolphin's SDL backend scales it (−1..1).
fn unit(raw: i16) -> f32 {
    if raw < 0 {
        f32::from(raw) / 32_768.0
    } else {
        f32::from(raw) / RAW_MAX
    }
}

/// Dolphin's control expression for a pedal on `device` (`SDL/0/FANATEC
/// Wheel`): the axis as one value (`Axis n+` − `Axis n-`), then the
/// calibrated rest to peak stretched over 0..1 and clamped, so a pedal
/// that rests at either end, or in the middle, and stops short of full
/// scale reads 0 at rest and 1 at its peak. Dolphin 2603 and later
/// (`clamp` is a function there).
pub fn dolphin_pedal(device: &str, p: PedalAxis) -> String {
    let x = format!("(`{device}:Axis {n}+` - `{device}:Axis {n}-`)", n = p.axis);
    let (rest, peak) = (unit(p.rest), unit(p.peak));
    let num = |v: f32| format!("{:.4}", v.abs());
    let (numerator, span) = if peak > rest {
        let shifted = if rest < 0.0 {
            format!("{x} + {}", num(rest))
        } else {
            format!("{x} - {}", num(rest))
        };
        (shifted, peak - rest)
    } else {
        let shifted = if rest < 0.0 {
            format!("0 - {} - {x}", num(rest))
        } else {
            format!("{} - {x}", num(rest))
        };
        (shifted, rest - peak)
    };
    format!("clamp(({numerator}) / {}, 0, 1)", num(span.max(0.03)))
}

/// lindbergh-loader's name for a pedal axis of joystick `joy`
/// (`controls.ini`): the whole axis, `_INVERTED` when it is pressed
/// towards the minimum; one half for a centred pedal.
pub fn lindbergh_axis(joy: u8, p: PedalAxis) -> String {
    let base = format!("JOY{joy}_AXIS_{}", p.axis);
    match span(p) {
        PedalSpan::Half { positive: true } => format!("{base}_POSITIVE_HALF"),
        PedalSpan::Half { positive: false } => format!("{base}_NEGATIVE_HALF"),
        PedalSpan::Full { inverted: true } => format!("{base}_INVERTED"),
        PedalSpan::Full { inverted: false } => base,
    }
}

/// The name of the mapping file Flycast looks for an SDL device's
/// arcade (NAOMI, Atomiswave) controls under, in its `mappings` folder
/// (`GamepadDevice::make_mapping_filename`, Flycast 2.7): `SDL_<name>_arcade.cfg`,
/// with the characters a file name can't hold as `-`.
pub fn flycast_mapping_file(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '?' | '*' | '|' | '"' | '<' | '>' => '-',
            c => c,
        })
        .collect();
    format!("SDL_{clean}_arcade.cfg")
}

/// Which Dreamcast pad buttons a NAOMI driving game reads as its gear
/// shift (Flycast's `naomi_roms_input.h`): the right paddle shifts up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlycastShift {
    pub up: &'static str,
    pub down: &'static str,
}

impl FlycastShift {
    /// F355 Challenge (`f355_inputs`): `WING SHIFT R` is BTN1 (B), `L`
    /// BTN0 (A).
    pub const F355: FlycastShift = FlycastShift {
        up: "btn_b",
        down: "btn_a",
    };
    /// Initial D Arcade Stage (`initd_inputs`): `GEAR UP` is BTN0 (A),
    /// `GEAR DOWN` BTN1 (B).
    pub const INITIAL_D: FlycastShift = FlycastShift {
        up: "btn_a",
        down: "btn_b",
    };
}

/// A Flycast 2.7 mapping file (version 4) for the wheel on a NAOMI
/// driving cabinet, in Flycast's names for the Dreamcast pad the cabinet
/// is read through: steering on the stick's X (the cabinet's `HANDLE`),
/// the accelerator on the right trigger (`ACCEL`), the brake on the left
/// (`BRAKE`); the paddles on A and B the way the game's cabinet has its
/// shift buttons ([`FlycastShift`]), Start, and the coin on D. A pedal
/// resting at an end is a full-axis trigger (`[emulator] triggers`, `~`
/// when it rests at the top), so its whole travel counts; a centred one
/// reads its half.
pub fn flycast_mapping(w: &EmuWheel, shift: FlycastShift) -> String {
    let mut analog = vec![
        format!("{}-:btn_analog_left", w.steer_axis),
        format!("{}+:btn_analog_right", w.steer_axis),
    ];
    let mut triggers = Vec::new();
    for (pedal, key) in [(w.gas, "btn_trigger_right"), (w.brake, "btn_trigger_left")] {
        let Some(p) = pedal else { continue };
        match span(p) {
            PedalSpan::Half { positive } => {
                analog.push(format!(
                    "{}{}:{key}",
                    p.axis,
                    if positive { '+' } else { '-' }
                ));
            }
            PedalSpan::Full { inverted } => {
                analog.push(format!("{}+:{key}", p.axis));
                triggers.push(format!("{}{}", p.axis, if inverted { "~" } else { "" }));
            }
        }
    }
    let [gear_up, gear_down, start, coin] = w.bound();
    let digital: Vec<String> = [
        (gear_up, shift.up),
        (gear_down, shift.down),
        (start, "btn_start"),
        (coin, "btn_d"),
    ]
    .into_iter()
    .filter_map(|(b, key)| b.map(|b| format!("{b}:{key}")))
    .collect();
    let mut out = String::from("# Written by the launcher from wheel.ini before every start.\n");
    let mut section = |name: &str, binds: &[String]| {
        let _ = writeln!(out, "[{name}]");
        for (i, b) in binds.iter().enumerate() {
            let _ = writeln!(out, "bind{i} = {b}");
        }
        out.push('\n');
    };
    section("analog", &analog);
    section("digital", &digital);
    let _ = write!(
        out,
        "[emulator]\ndead_zone = 0\nmapping_name = {}\nrumble_power = 100\nsaturation = 100\n\
         triggers = {}\nversion = 4\n",
        w.name,
        triggers.join(",")
    );
    out
}

/// xemu's (Tovarichtch's Chihiro fork, `ui/xemu-input.h`) binding codes
/// for `[chihiro.jvs]`: an SDL gamepad's buttons and half axes, and a raw
/// joystick's (a wheel SDL doesn't map as a gamepad) buttons, steering
/// half axes and pedals, on the device bound to port 1.
pub mod chihiro {
    /// A gamepad button (SDL's numbering: A 0, B 1, X 2, Y 3, Back 4,
    /// Start 6, shoulders 9 and 10).
    pub const fn pad_button(b: usize) -> usize {
        2001 + b
    }
    /// One half of a gamepad axis (left X 0, triggers 4 and 5).
    pub const fn pad_axis(axis: usize, positive: bool) -> usize {
        3001 + axis * 2 + positive as usize
    }
    /// A raw joystick button.
    pub const fn joy_button(b: usize) -> usize {
        4001 + b
    }
    /// One half of a raw joystick axis, read from the centre (steering).
    pub const fn joy_half_axis(axis: usize, positive: bool) -> usize {
        5001 + axis * 2 + positive as usize
    }
    /// A raw joystick axis read whole as a pedal, pressed towards the
    /// axis maximum when `press_positive`.
    pub const fn joy_pedal(axis: usize, press_positive: bool) -> usize {
        6001 + axis * 2 + press_positive as usize
    }
}

/// The Chihiro games a hub runs on xemu, each with its own keys
/// (`[chihiro.jvs.<profile>]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChihiroGame {
    /// OutRun 2 / OutRun 2 SP: `or2` (view change).
    OutRun2,
    /// Crazy Taxi High Roller: `ctx` (drive gear, reverse, jump).
    CrazyTaxi,
    /// A Chihiro game with only the shared driving keys.
    Other,
}

/// `[chihiro.jvs]` and the game's own subsection, written from the wheel
/// when there is one (its steering half axes, its pedals by the direction
/// they are pressed, its paddles and buttons), else for an SDL gamepad on
/// port 1. A key holds one code, so with a wheel its keys are the wheel's;
/// keys the wheel has no button for keep the gamepad's. The pedals'
/// partial travel can't be told to xemu (it feeds the raw axis to the
/// cabinet's I/O board, whose test menu calibrates the range).
pub fn chihiro_jvs(w: Option<&EmuWheel>, game: ChihiroGame) -> String {
    use chihiro::*;
    let button = |b: Option<usize>, pad: usize| b.map_or(pad_button(pad), joy_button);
    let pedal = |p: Option<PedalAxis>, pad_axis_n: usize| match p {
        Some(p) => match span(p) {
            PedalSpan::Half { positive } => joy_half_axis(p.axis, positive),
            PedalSpan::Full { inverted } => joy_pedal(p.axis, !inverted),
        },
        None => pad_axis(pad_axis_n, true),
    };
    let (steer_left, steer_right) = match w {
        Some(w) => (
            joy_half_axis(w.steer_axis, false),
            joy_half_axis(w.steer_axis, true),
        ),
        None => (pad_axis(0, false), pad_axis(0, true)),
    };
    // one button never does two things: a later control whose button an
    // earlier one took keeps the gamepad's code
    let bound = w.map(EmuWheel::bound).unwrap_or_default();
    let start = button(bound[2], 6);
    let coin = button(bound[3], 4);
    let gear_up = button(bound[0], 10);
    let gear_down = button(bound[1], 9);
    let mut out = format!(
        "[chihiro.jvs]\nstart = {start}\ncoin = {coin}\n\
         steer_left = {steer_left}\nsteer_right = {steer_right}\n\
         gas = {gas}\nbrake = {brake}\n\
         gear_up = {gear_up}\ngear_down = {gear_down}\n",
        gas = pedal(w.and_then(|w| w.gas), 5),
        brake = pedal(w.and_then(|w| w.brake), 4),
    );
    match game {
        ChihiroGame::OutRun2 => {
            // Y, else another face button the paddles, Start and the
            // coin don't use
            let view = button(w.and_then(|w| w.spare([3, 2, 1, 0])), 3);
            let _ = write!(out, "[chihiro.jvs.or2]\nview_change = {view}\n");
        }
        ChihiroGame::CrazyTaxi => {
            let jump = button(w.and_then(|w| w.spare([0, 1, 2, 3])), 0);
            let _ = write!(
                out,
                "[chihiro.jvs.ctx]\ndrive_gear = {gear_up}\nreverse = {gear_down}\njump = {jump}\n"
            );
        }
        ChihiroGame::Other => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The calibration rea-rad-mobile's wizard saved for a Fanatec CSL DD
    /// with the pedals in the base (rea-launcher-sdk#5).
    fn csl() -> EmuWheel {
        EmuWheel {
            name: "FANATEC Wheel".into(),
            guid: "03001464b70e00002000000000000000".into(),
            path: r"\\?\HID#VID_0EB7&PID_0020&COL01#8&1&0000".into(),
            steer_axis: 0,
            gas: Some(PedalAxis {
                axis: 1,
                rest: 32_767,
                peak: -21_488,
            }),
            brake: Some(PedalAxis {
                axis: 4,
                rest: 32_767,
                peak: -32_768,
            }),
            start: Some(9),
            coin: Some(8),
            gear_up: Some(0),
            gear_down: Some(1),
            face: [Some(0), Some(3), Some(2), Some(1)],
        }
    }

    /// A Logitech-style pedal resting at the bottom, and a centred one.
    const LOW: PedalAxis = PedalAxis {
        axis: 2,
        rest: -32_768,
        peak: 32_767,
    };
    const CENTRED: PedalAxis = PedalAxis {
        axis: 5,
        rest: 0,
        peak: -30_000,
    };

    #[test]
    fn pedals_are_told_apart_by_rest_and_peak() {
        let csl = csl();
        assert_eq!(span(csl.gas.unwrap()), PedalSpan::Full { inverted: true });
        assert_eq!(span(LOW), PedalSpan::Full { inverted: false });
        assert_eq!(span(CENTRED), PedalSpan::Half { positive: false });
        assert!((reach(csl.gas.unwrap()) - 0.828).abs() < 0.01);
        assert!((reach(csl.brake.unwrap()) - 1.0).abs() < 1e-3);
    }

    /// Dolphin's expression, evaluated the way Dolphin would.
    fn dolphin(p: PedalAxis, raw: i16) -> f32 {
        let x = unit(raw);
        let (r, k) = (unit(p.rest), unit(p.peak));
        ((x - r) / (k - r)).clamp(0.0, 1.0)
    }

    #[test]
    fn dolphin_reads_the_calibrated_travel() {
        let gas = csl().gas.unwrap();
        let e = dolphin_pedal("SDL/0/FANATEC Wheel", gas);
        assert_eq!(
            e,
            "clamp((1.0000 - (`SDL/0/FANATEC Wheel:Axis 1+` - `SDL/0/FANATEC Wheel:Axis 1-`)) \
             / 1.6558, 0, 1)"
        );
        assert_eq!(dolphin(gas, 32_767), 0.0);
        assert!((dolphin(gas, -21_488) - 1.0).abs() < 1e-3);
        let low = dolphin_pedal("SDL/0/G29", LOW);
        assert_eq!(
            low,
            "clamp(((`SDL/0/G29:Axis 2+` - `SDL/0/G29:Axis 2-`) + 1.0000) / 2.0000, 0, 1)"
        );
        let centred = dolphin_pedal("SDL/0/P", CENTRED);
        assert!(
            centred.starts_with("clamp((0.0000 - (`SDL/0/P:Axis 5+`"),
            "{centred}"
        );
    }

    #[test]
    fn lindbergh_names_follow_the_pedal() {
        let csl = csl();
        assert_eq!(
            lindbergh_axis(0, csl.brake.unwrap()),
            "JOY0_AXIS_4_INVERTED"
        );
        assert_eq!(lindbergh_axis(0, LOW), "JOY0_AXIS_2");
        assert_eq!(lindbergh_axis(1, CENTRED), "JOY1_AXIS_5_NEGATIVE_HALF");
    }

    /// Golden: F355 Challenge's mapping for the CSL DD.
    #[test]
    fn flycast_gets_the_wheels_axes_triggers_and_buttons() {
        assert_eq!(
            flycast_mapping(&csl(), FlycastShift::F355),
            "# Written by the launcher from wheel.ini before every start.\n\
             [analog]\nbind0 = 0-:btn_analog_left\nbind1 = 0+:btn_analog_right\n\
             bind2 = 1+:btn_trigger_right\nbind3 = 4+:btn_trigger_left\n\n\
             [digital]\nbind0 = 0:btn_b\nbind1 = 1:btn_a\nbind2 = 9:btn_start\nbind3 = 8:btn_d\n\n\
             [emulator]\ndead_zone = 0\nmapping_name = FANATEC Wheel\nrumble_power = 100\n\
             saturation = 100\ntriggers = 1~,4~\nversion = 4\n"
        );
        let mut g29 = csl();
        g29.gas = Some(LOW);
        g29.brake = Some(CENTRED);
        let m = flycast_mapping(&g29, FlycastShift::INITIAL_D);
        assert!(
            m.contains("bind2 = 2+:btn_trigger_right\nbind3 = 5-:btn_trigger_left\n"),
            "{m}"
        );
        assert!(m.contains("triggers = 2\n"), "{m}");
        // Initial D shifts up on BTN0 (A), F355 on BTN1 (B)
        assert!(
            m.contains("[digital]\nbind0 = 0:btn_a\nbind1 = 1:btn_b\n"),
            "{m}"
        );
        assert_eq!(flycast_mapping_file("A/B: C"), "SDL_A-B- C_arcade.cfg");
    }

    /// Golden: OutRun 2 SP and Crazy Taxi each get their own subsection,
    /// the wheel's codes with a wheel and the gamepad's without.
    #[test]
    fn chihiro_keys_come_from_the_wheel_per_game() {
        let or2 = chihiro_jvs(Some(&csl()), ChihiroGame::OutRun2);
        assert_eq!(
            or2,
            "[chihiro.jvs]\nstart = 4010\ncoin = 4009\nsteer_left = 5001\nsteer_right = 5002\n\
             gas = 6003\nbrake = 6009\ngear_up = 4001\ngear_down = 4002\n\
             [chihiro.jvs.or2]\nview_change = 4003\n",
            "the view on X: Y (button 1) is the left paddle"
        );
        let ctx = chihiro_jvs(Some(&csl()), ChihiroGame::CrazyTaxi);
        assert!(!ctx.contains("or2"), "{ctx}");
        assert!(
            ctx.ends_with("[chihiro.jvs.ctx]\ndrive_gear = 4001\nreverse = 4002\njump = 4004\n"),
            "jump on B (button 3): A (button 0) is the right paddle\n{ctx}"
        );
        // no wheel: the SDL gamepad, as before
        let pad = chihiro_jvs(None, ChihiroGame::OutRun2);
        assert_eq!(
            pad,
            "[chihiro.jvs]\nstart = 2007\ncoin = 2005\nsteer_left = 3001\nsteer_right = 3002\n\
             gas = 3012\nbrake = 3010\ngear_up = 2011\ngear_down = 2010\n\
             [chihiro.jvs.or2]\nview_change = 2004\n"
        );
        assert!(
            chihiro_jvs(None, ChihiroGame::CrazyTaxi)
                .ends_with("[chihiro.jvs.ctx]\ndrive_gear = 2011\nreverse = 2010\njump = 2001\n")
        );
        // a pedal pressed towards the maximum, and a centred one
        let mut w = csl();
        w.gas = Some(LOW);
        w.brake = Some(CENTRED);
        let jvs = chihiro_jvs(Some(&w), ChihiroGame::Other);
        assert!(jvs.contains("gas = 6006\nbrake = 5011\n"), "{jvs}");
        assert_eq!(
            csl().xemu_identity(),
            format!("{}#{}", csl().guid, csl().path)
        );
    }

    /// One button never does two things, for every known wheel's paddles
    /// (and the generic and unknown ones) with every button table, in
    /// every Chihiro game and in Flycast. Crazy Taxi's `drive_gear` and
    /// `reverse` are the shift's own controls under its names, so they
    /// share the paddles by design.
    #[test]
    fn no_button_does_two_things_on_any_wheel() {
        use crate::wheel::known::{self, WheelButtons};
        let mut paddles: Vec<Option<(u8, u8)>> = known::KNOWN.iter().map(|k| k.paddles).collect();
        paddles.extend([Some(known::GENERIC_PADDLES), None]);
        let tables = [
            WheelButtons::GENERIC,
            WheelButtons::FANATEC,
            WheelButtons::LOGITECH,
        ];
        let codes = |text: &str, keys: &[&str]| -> Vec<String> {
            text.lines()
                .filter_map(|l| l.split_once(" = "))
                .filter(|(k, _)| keys.contains(k))
                .map(|(_, v)| v.to_string())
                .collect()
        };
        for b in tables {
            for p in &paddles {
                let w = EmuWheel {
                    start: Some(usize::from(b.start)),
                    coin: Some(usize::from(b.back)),
                    gear_up: p.map(|p| usize::from(p.0)),
                    gear_down: p.map(|p| usize::from(p.1)),
                    face: [b.a, b.b, b.x, b.y].map(|n| Some(usize::from(n))),
                    ..csl()
                };
                for (game, extra) in [
                    (ChihiroGame::OutRun2, "view_change"),
                    (ChihiroGame::CrazyTaxi, "jump"),
                    (ChihiroGame::Other, "none"),
                ] {
                    let jvs = chihiro_jvs(Some(&w), game);
                    let mut c = codes(&jvs, &["start", "coin", "gear_up", "gear_down", extra]);
                    let n = c.len();
                    c.sort();
                    c.dedup();
                    assert_eq!(c.len(), n, "{b:?} {p:?} {game:?}\n{jvs}");
                }
                let map = flycast_mapping(&w, FlycastShift::F355);
                let digital = map
                    .split("[digital]")
                    .nth(1)
                    .unwrap()
                    .split("\n\n")
                    .next()
                    .unwrap();
                let mut buttons: Vec<_> = digital
                    .lines()
                    .filter_map(|l| l.split_once(" = ")?.1.split_once(':').map(|(b, _)| b))
                    .collect();
                let n = buttons.len();
                buttons.sort();
                buttons.dedup();
                assert_eq!(buttons.len(), n, "{b:?} {p:?}\n{map}");
            }
        }
    }
}
