//! Synthetic force feedback for games that had no steering motor, made
//! from the car's state the way Wanszai's Ridge Racer and Scud Race
//! wrappers do (docs/playbooks/wheels-and-ffb.md). From rea-rad-mobile
//! `ffb.rs`: the engine, settings and output; the game's telemetry stays in
//! the launcher, which maps it to a normalised [`CarState`] each frame.
//!
//! - **Centring:** a spring toward the centre that stiffens with speed
//!   (the cabinet's own spring when stopped), slew-limited like VR's 120 ms.
//! - **Damping and friction:** Scud Race's speed-dependent damper and a
//!   little friction, so the wheel has weight.
//! - **Wall scrape:** pushed away from the wall with a buzz, scaled by
//!   speed.
//! - **Collisions:** a sudden loss of speed gives a jolt held for four
//!   frames, armed only after the first second of a race (Ridge Racer
//!   Collection).
//!
//! Outside a race only the gentle centring spring remains. The numbers are
//! [`Tuning::ARCADE`]'s; a launcher may start from them and change some.
//!
//! ```
//! use rea_launcher::ffb::{CarState, FfbSettings, SyntheticFfb, Tuning};
//! let mut ffb = SyntheticFfb::new(Tuning::ARCADE);
//! let car = CarState { racing: true, speed: 1.0, contact: None };
//! let mut out = Default::default();
//! for _ in 0..250 {
//!     out = ffb.update(1.0 / 250.0, 0.5, Some(car), &FfbSettings::default());
//! }
//! assert!(out.constant < 0.0, "steered right, pulled back left");
//! ```

use std::f32::consts::TAU;

/// The player's force feedback options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FfbSettings {
    /// 0 (off) ..= 100.
    pub strength: u8,
    /// The last resort for a wheel whose driver reports its axis backwards.
    pub invert: bool,
    /// Gamepad rumble, 0 ..= 100.
    pub rumble: u8,
}

impl Default for FfbSettings {
    fn default() -> Self {
        Self {
            strength: 50,
            invert: false,
            rumble: 100,
        }
    }
}

/// The strength, in percent of the game's own force feedback, a launcher
/// that passes the game's forces through (the hubs' `force_feedback`,
/// 0..=200) starts a direct-drive base at
/// ([`crate::wheel::known::direct_drive`]) until the player sets one: the
/// same 50 the DirectInput wheel layer starts every wheel at
/// ([`FfbSettings::default`]). A cabinet's centring force at full
/// strength set a Fanatec CSL DD rocking from lock to lock until its own
/// protection cut it out (rea-teknoparrot-sega-series#6).
pub const DIRECT_DRIVE_STRENGTH: u8 = 50;

/// The strength to play the game's forces at: the player's `set` value,
/// else [`DIRECT_DRIVE_STRENGTH`] on a direct-drive base and the game's
/// own (100) on other wheels.
pub fn game_strength(set: Option<u8>, direct_drive: bool) -> u8 {
    set.unwrap_or(if direct_drive {
        DIRECT_DRIVE_STRENGTH
    } else {
        100
    })
}

/// How much stiffer a game's centring force is on the real wheel than on
/// the game's own wheel, for a wheel of `rotation` degrees read at
/// `lock` ([`crate::wheel::apply_lock`]): the game pushes back in
/// proportion to *its* steering angle, which is the real angle times
/// `rotation / lock`, so a 1080° wheel at the cabinets' 270° feels a
/// spring four times as stiff. With a direct-drive base's torque and its
/// low damping that is what turns the centring into an oscillation; a
/// wider lock (or `Full`) lowers it as much as the strength does. 1 at
/// `Full`.
pub fn centring_gain(rotation: u16, lock: crate::wheel::SteeringLock) -> f32 {
    match lock {
        crate::wheel::SteeringLock::Full => 1.0,
        crate::wheel::SteeringLock::Degrees(d) => {
            let rotation = if rotation <= 1 {
                crate::wheel::known::GENERIC_ROTATION
            } else {
                rotation
            };
            (f32::from(rotation) / f32::from(d.max(1))).max(1.0)
        }
    }
}

/// How a game's own force feedback is shaped before a wheel plays it, the
/// way Wanszai's wrappers shape a drive board's (docs/playbooks/
/// wheels-and-ffb.md, "Shaping a game's forces"): the constant force is
/// slew-limited and a damper and a little friction are always under it.
///
/// Why: a game that pushes the wheel back in proportion to the steering it
/// read closes the centring loop itself, through its own frame and the
/// pipes to and from it (tens of milliseconds). A delayed spring with no
/// damping is unstable at *any* strength: a cabinet's geared, belted motor
/// damped it, a direct-drive base does not, and a Fanatec CSL DD rocked
/// from lock to lock in SEGA Rally 3 and Daytona Championship USA until
/// its own protection cut it out (rea-teknoparrot-sega-series#6). Halving
/// the strength halves the spring and the damper alike, so the loop stays
/// as stable as at full strength: the floors scale with the strength.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shaping {
    /// Full-scale changes of the constant force per second
    /// (`f32::INFINITY`: none).
    pub slew_per_sec: f32,
    /// The least damper coefficient (0..1) played at the game's strength;
    /// the game's own when it asks for more.
    pub damper: f32,
    /// The least friction coefficient (0..1), likewise.
    pub friction: f32,
    /// Software velocity damping subtracted directly from the 250 Hz
    /// constant-force channel per unit of normalised steering velocity
    /// (`d(steer)/dt`, in half-locks per second). Works even when the OS or
    /// wheel driver ignores `SDL_HAPTIC_DAMPER` (Linux `ff-memless`, or a
    /// base with hardware damper turned off) and scales automatically with
    /// narrow steering locks.
    pub velocity_damping: f32,
    /// Steering fraction around centre (`0..0.2`) inside which small
    /// opposing centring steps from a quantised drive board (Daytona /
    /// SEGA Rally 3's 15-step byte, whose smallest nonzero step is 6.7 %)
    /// ramp linearly to zero instead of chattering across centre.
    pub center_deadband: f32,
}

impl Shaping {
    /// The game's forces as they come (the SDK before v0.14.0).
    pub const NONE: Shaping = Shaping {
        slew_per_sec: f32::INFINITY,
        damper: 0.0,
        friction: 0.0,
        velocity_damping: 0.0,
        center_deadband: 0.0,
    };

    /// Geared and belted wheels: Wanszai's Daytona USA 2 defaults (slew
    /// 16 full scales a second, the middle of its three rates; damper
    /// 0.05, the stopped car's; friction 0.04), the same in his Scud Race.
    pub const GEARED: Shaping = Shaping {
        slew_per_sec: 16.0,
        damper: 0.05,
        friction: 0.04,
        velocity_damping: 0.0,
        center_deadband: 0.0,
    };

    /// Direct-drive bases ([`crate::wheel::known::direct_drive`]): slew 16,
    /// hardware damper 0.35, friction 0.04, software velocity damping 0.14
    /// on the 250 Hz constant-force channel, and a 3 % centre ramp so a
    /// 15-step arcade centring byte settles cleanly even without hardware
    /// damper support (rea-teknoparrot-sega-series#6).
    pub const DIRECT_DRIVE: Shaping = Shaping {
        slew_per_sec: 16.0,
        damper: 0.35,
        friction: 0.04,
        velocity_damping: 0.14,
        center_deadband: 0.03,
    };

    /// [`Shaping::DIRECT_DRIVE`] or [`Shaping::GEARED`].
    pub fn for_wheel(direct_drive: bool) -> Shaping {
        if direct_drive {
            Shaping::DIRECT_DRIVE
        } else {
            Shaping::GEARED
        }
    }
}

/// Time constant (seconds) of the low-pass filter on `d(steer)/dt` so
/// single-count ADC jitter on a 16-bit wheel encoder does not buzz the motor.
const VELOCITY_TAU_SEC: f32 = 0.012;
/// Forces above this magnitude pass through [`Shaping::center_deadband`]
/// untouched so crash jolts and kerb hits are never softened at centre.
const CENTER_RAMP_MAX_FORCE: f32 = 0.22;

/// Plays a game's forces through a [`Shaping`]; one per game run.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameShaper {
    constant: f32,
    last_steer: Option<f32>,
    steer_vel: f32,
}

impl GameShaper {
    /// Shapes `game` without steering-angle feedback (equivalent to
    /// [`Self::shape_with_steer`] at `steer = 0.0`).
    pub fn shape(&mut self, dt: f32, game: FfbOutput, gain: f32, s: &Shaping) -> FfbOutput {
        self.last_steer = None;
        self.steer_vel = 0.0;
        self.shape_inner(dt, None, game, gain, s)
    }

    /// The forces for the wheel `dt` seconds after the last call, given the
    /// wheel's current normalised `steer` (`−1..1` over the active steering
    /// lock): `game` as the game last set it (unscaled, as
    /// [`crate::wal::Ffb`] keeps it), shaped by `s` (centre ramp, slew
    /// limit, 250 Hz software velocity damping, hardware damper/friction
    /// floors), then scaled by `gain` (`0` turns everything off).
    pub fn shape_with_steer(
        &mut self,
        dt: f32,
        steer: f32,
        game: FfbOutput,
        gain: f32,
        s: &Shaping,
    ) -> FfbOutput {
        self.shape_inner(dt, Some(steer.clamp(-1.0, 1.0)), game, gain, s)
    }

    fn shape_inner(
        &mut self,
        dt: f32,
        steer: Option<f32>,
        game: FfbOutput,
        gain: f32,
        s: &Shaping,
    ) -> FfbOutput {
        let dt_clamped = dt.clamp(0.0, 0.25);
        let mut target = game.constant.clamp(-1.0, 1.0);
        if let Some(st) = steer {
            if s.center_deadband > 0.0
                && st.abs() < s.center_deadband
                && target.abs() <= CENTER_RAMP_MAX_FORCE
                && target * st <= 0.0
            {
                target *= st.abs() / s.center_deadband;
            }
            if let Some(prev) = self.last_steer
                && dt_clamped > 1e-5
            {
                let raw_vel = ((st - prev) / dt_clamped).clamp(-40.0, 40.0);
                let alpha = (dt_clamped / (VELOCITY_TAU_SEC + dt_clamped)).clamp(0.0, 1.0);
                self.steer_vel += (raw_vel - self.steer_vel) * alpha;
            } else {
                self.steer_vel = 0.0;
            }
            self.last_steer = Some(st);
        }

        let step = s.slew_per_sec * dt_clamped;
        self.constant = if step.is_finite() {
            self.constant + (target - self.constant).clamp(-step, step)
        } else {
            target
        };
        let gain = gain.max(0.0);
        if gain == 0.0 {
            return FfbOutput::default();
        }
        // When the player lowers FFB strength below 50 % on a wheel with
        // damping floors, keep at least the 50 % damping floor so reducing
        // strength makes the loop calmer rather than undamped.
        let floor_gain = if s.damper > 0.0 || s.velocity_damping > 0.0 {
            gain.max(0.5)
        } else {
            gain
        };
        let soft_damper = s.velocity_damping * self.steer_vel * floor_gain;
        FfbOutput {
            constant: (self.constant * gain - soft_damper).clamp(-1.0, 1.0),
            damper: (game.damper.max(s.damper) * floor_gain).clamp(0.0, 1.0),
            friction: (game.friction.max(s.friction) * gain).clamp(0.0, 1.0),
            rumble: (game.rumble * gain).clamp(0.0, 1.0),
        }
    }
}

/// Forces for the device, each already scaled by the settings.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FfbOutput {
    /// −1 pushes the wheel left, +1 right.
    pub constant: f32,
    /// 0..1 damper coefficient.
    pub damper: f32,
    /// 0..1 friction coefficient.
    pub friction: f32,
    /// 0..1 for gamepads.
    pub rumble: f32,
}

/// A side of the car.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// −1 for left, 1 for right, as the wheel counts.
    pub fn sign(self) -> f32 {
        match self {
            Side::Left => -1.0,
            Side::Right => 1.0,
        }
    }
}

/// What the launcher learnt from the game this frame, normalised.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CarState {
    /// A player's race is on (not the attract demo or a test menu).
    pub racing: bool,
    /// 0..1 of the game's top speed (more is clamped).
    pub speed: f32,
    /// The wall the car is scraping, if any.
    pub contact: Option<Side>,
}

/// The engine's numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tuning {
    /// Centring spring when stopped and at top speed, in a race.
    pub spring_stopped: f32,
    pub spring_top: f32,
    /// Centring spring outside a race.
    pub spring_idle: f32,
    pub damper_stopped: f32,
    pub damper_top: f32,
    pub friction: f32,
    /// Full-scale changes of the constant force per second.
    pub slew_per_sec: f32,
    /// Smoothed speed loss, in top speeds per second, that counts as a hit
    /// (hard braking stays far below it).
    pub hit_decel: f32,
    /// How long a jolt is held.
    pub jolt_hold_sec: f32,
    /// No jolts for this long after a race starts (the speed jumps from
    /// the demo's to zero).
    pub jolt_arm_sec: f32,
    /// Push away from a wall, and the buzz on top, at top speed.
    pub scrape_force: f32,
    pub scrape_buzz: f32,
    pub scrape_hz: f32,
    /// Speed is smoothed over this time before the hit test.
    pub speed_window_sec: f32,
}

impl Tuning {
    /// rea-rad-mobile's numbers: Ridge Racer Collection's jolts, Scud
    /// Race's damper, Virtua Racing's slew. `hit_decel` was 600 game units
    /// a second against Rad Mobile's top speed of 430.
    pub const ARCADE: Tuning = Tuning {
        spring_stopped: 0.25,
        spring_top: 1.0,
        spring_idle: 0.2,
        damper_stopped: 0.05,
        damper_top: 0.30,
        friction: 0.04,
        slew_per_sec: 1.0 / 0.120,
        hit_decel: 600.0 / 430.0,
        jolt_hold_sec: 4.0 / 60.0,
        jolt_arm_sec: 1.0,
        scrape_force: 0.3,
        scrape_buzz: 0.2,
        scrape_hz: 14.0,
        speed_window_sec: 0.05,
    };
}

/// Below this speed (of top speed) a wall contact doesn't scrape.
const SCRAPE_MIN_SPEED: f32 = 0.05;
/// Pad rumble per unit of scrape.
const SCRAPE_RUMBLE: f32 = 0.6;

/// The synthetic force feedback engine; one per race session.
#[derive(Debug, Clone)]
pub struct SyntheticFfb {
    tuning: Tuning,
    constant: f32,
    smoothed_speed: Option<f32>,
    jolt: f32,
    jolt_left: f32,
    phase: f32,
    racing_for: f32,
}

impl SyntheticFfb {
    pub fn new(tuning: Tuning) -> Self {
        Self {
            tuning,
            constant: 0.0,
            smoothed_speed: None,
            jolt: 0.0,
            jolt_left: 0.0,
            phase: 0.0,
            racing_for: 0.0,
        }
    }

    /// Advance by `dt` seconds. `steer` is the wheel's position within the
    /// steering lock (−1..1); `car` is `None` when the game is not
    /// reporting (not running, or stale).
    pub fn update(
        &mut self,
        dt: f32,
        steer: f32,
        car: Option<CarState>,
        s: &FfbSettings,
    ) -> FfbOutput {
        let t = self.tuning;
        let dt = dt.clamp(0.0, 0.1);
        let steer = steer.clamp(-1.0, 1.0);
        let racing = car.filter(|c| c.racing);

        let (target, damper, scrape) = match racing {
            Some(c) => {
                let speed = c.speed.clamp(0.0, 1.0);
                let spring = t.spring_stopped + (t.spring_top - t.spring_stopped) * speed;
                let mut target = -steer * spring;
                let side = c.contact.map_or(0.0, Side::sign);
                let scrape = if side != 0.0 && speed > SCRAPE_MIN_SPEED {
                    speed
                } else {
                    0.0
                };
                if scrape > 0.0 {
                    self.phase = (self.phase + dt * t.scrape_hz).fract();
                    let buzz = (self.phase * TAU).sin() * t.scrape_buzz * scrape;
                    target += -side * t.scrape_force * scrape + buzz;
                }
                (
                    target,
                    t.damper_stopped + (t.damper_top - t.damper_stopped) * speed,
                    scrape,
                )
            }
            None => (-steer * t.spring_idle, t.damper_stopped, 0.0),
        };

        self.detect_hit(dt, steer, racing);

        let max_step = t.slew_per_sec * dt;
        self.constant += (target - self.constant).clamp(-max_step, max_step);

        let mut constant = self.constant;
        let mut rumble = scrape * SCRAPE_RUMBLE;
        if self.jolt_left > 0.0 {
            self.jolt_left -= dt;
            constant = self.jolt;
            rumble = rumble.max(self.jolt.abs());
        }

        let gain = f32::from(s.strength.min(100)) / 100.0;
        let sign = if s.invert { -1.0 } else { 1.0 };
        FfbOutput {
            constant: (constant * gain * sign).clamp(-1.0, 1.0),
            damper: (damper * gain).clamp(0.0, 1.0),
            friction: (t.friction * gain).clamp(0.0, 1.0),
            rumble: (rumble * f32::from(s.rumble.min(100)) / 100.0).clamp(0.0, 1.0),
        }
    }

    fn detect_hit(&mut self, dt: f32, steer: f32, racing: Option<CarState>) {
        let t = self.tuning;
        let Some(car) = racing else {
            self.smoothed_speed = None;
            self.racing_for = 0.0;
            return;
        };
        self.racing_for += dt;
        let prev = self.smoothed_speed.unwrap_or(car.speed);
        let alpha = if dt > 0.0 {
            (dt / t.speed_window_sec).min(1.0)
        } else {
            0.0
        };
        let now = prev + (car.speed - prev) * alpha;
        self.smoothed_speed = Some(now);
        if dt <= 0.0 || self.jolt_left > 0.0 || self.racing_for < t.jolt_arm_sec {
            return;
        }
        let decel = (prev - now) / dt;
        if decel > t.hit_decel {
            let size = (decel / (t.hit_decel * 4.0)).min(1.0);
            let magnitude = (size * 0.5 + 0.5) * 0.8;
            // throw the wheel against the way it is turned
            let dir = if steer.abs() < 0.05 {
                1.0
            } else {
                -steer.signum()
            };
            self.jolt = dir * magnitude;
            self.jolt_left = t.jolt_hold_sec;
        }
    }
}

/// How long [`test_pattern`] runs.
pub const TEST_PATTERN_MS: u64 = 1_500;

/// A menu's "test force feedback": half a second pushing left, half a
/// second right, half a second at rest, with rumble, at the player's
/// strength (25 at least, so it is felt). `None` once it is over. The
/// launcher replaces the engine's constant force and rumble with it.
pub fn test_pattern(elapsed_ms: u64, s: &FfbSettings) -> Option<FfbOutput> {
    if elapsed_ms >= TEST_PATTERN_MS {
        return None;
    }
    let push = f32::from(s.strength.clamp(25, 100)) / 100.0 * 0.6;
    let constant = match elapsed_ms {
        0..500 => -push,
        500..1000 => push,
        _ => 0.0,
    };
    Some(FfbOutput {
        constant,
        rumble: 0.6,
        ..FfbOutput::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_direct_drive_base_starts_at_half_the_games_strength() {
        assert_eq!(game_strength(None, true), DIRECT_DRIVE_STRENGTH);
        assert_eq!(game_strength(None, false), 100);
        assert_eq!(
            game_strength(Some(150), true),
            150,
            "the player's choice stays"
        );
    }

    #[test]
    fn a_narrow_lock_stiffens_the_games_centring() {
        use crate::wheel::SteeringLock;
        assert_eq!(centring_gain(1080, SteeringLock::Degrees(270)), 4.0);
        assert_eq!(centring_gain(1080, SteeringLock::Degrees(540)), 2.0);
        assert_eq!(centring_gain(1080, SteeringLock::Full), 1.0);
        assert_eq!(centring_gain(270, SteeringLock::Degrees(900)), 1.0);
        assert_eq!(centring_gain(0, SteeringLock::Degrees(450)), 2.0);
    }

    /// A wheel on a game that closes the centring loop itself, as SEGA Rally
    /// 3 and Daytona Championship USA do through windowsarcadeloader:
    ///
    /// - the feeder reads the wheel every 4 ms and hands the game its
    ///   steering, which the game sees `IN_DELAY` later;
    /// - the game, 60 times a second, pushes back in proportion to the
    ///   steering it read (full force at full lock), quantised to the 15
    ///   steps of its port byte, and the force reaches the feeder
    ///   `OUT_DELAY` later (the loader's 4 ms sampler, the pipe);
    /// - the feeder shapes it and the wheel plays it: a constant force, a
    ///   damper (DirectInput's: the coefficient times the base's torque,
    ///   in proportion to the speed up to `DAMPER_FULL_SPEED`) and
    ///   friction.
    ///
    /// The bases' numbers are assumptions, not measurements (we have no CSL
    /// DD): a direct-drive base with a rim (8 N·m, 0.04 kg·m², almost no
    /// damping of its own), and a cabinet's geared motor on a 270° wheel (3
    /// N·m, a heavy column, strongly damped).
    mod plant {
        use super::*;

        const H: f32 = 0.000_5;
        const TICK: f32 = 0.004;
        const FRAME: f32 = 1.0 / 60.0;
        const IN_DELAY: f32 = 0.008;
        const OUT_DELAY: f32 = 0.008;
        /// The speed (rad/s) at which a DirectInput damper gives its whole
        /// coefficient; device-defined, [U] for the CSL DD.
        const DAMPER_FULL_SPEED: f32 = std::f32::consts::TAU;

        #[derive(Clone, Copy)]
        pub struct Base {
            pub torque: f32,
            pub inertia: f32,
            pub damping: f32,
            pub coulomb: f32,
            pub rotation_deg: f32,
        }

        pub const CSL_DD: Base = Base {
            torque: 8.0,
            inertia: 0.04,
            damping: 0.005,
            coulomb: 0.02,
            rotation_deg: 1080.0,
        };

        pub const CABINET: Base = Base {
            torque: 3.0,
            inertia: 0.15,
            damping: 0.5,
            coulomb: 0.1,
            rotation_deg: 270.0,
        };

        /// The game's force for the steering it read: −steer, in 15 steps
        /// (SEGA Rally 3's `16 − |force| × 15` byte), toward zero.
        fn game_force(steer: f32) -> f32 {
            let f = (-steer).clamp(-1.0, 1.0);
            (f.abs() * 15.0).floor() / 15.0 * f.signum()
        }

        /// What a run did after the driver let go of the wheel turned
        /// `start_deg` with the cabinets' 270° lock: the swing (peak to
        /// peak, degrees) and the largest angle over the last two seconds
        /// of `secs`.
        pub struct Run {
            pub swing_deg: f32,
            pub max_deg: f32,
        }

        pub fn run(base: Base, shaping: Shaping, gain: f32, start_deg: f32, secs: f32) -> Run {
            run_late(base, shaping, gain, start_deg, secs, 0.0)
        }

        /// [`run`] with the game's force reaching the feeder `late` seconds
        /// later still (a slower host, Wine, a busy pipe), and `hw_conditions`
        /// controlling whether the wheel driver plays `SDL_HAPTIC_DAMPER` and
        /// `SDL_HAPTIC_FRICTION` (`false` simulates Linux `ff-memless` or a
        /// Windows wheel profile with hardware damper disabled).
        pub fn run_late(
            base: Base,
            shaping: Shaping,
            gain: f32,
            start_deg: f32,
            secs: f32,
            late: f32,
        ) -> Run {
            run_with_driver(base, shaping, gain, start_deg, secs, late, true)
        }

        pub fn run_constant_only(
            base: Base,
            shaping: Shaping,
            gain: f32,
            start_deg: f32,
            secs: f32,
            late: f32,
        ) -> Run {
            run_with_driver(base, shaping, gain, start_deg, secs, late, false)
        }

        fn run_with_driver(
            base: Base,
            shaping: Shaping,
            gain: f32,
            start_deg: f32,
            secs: f32,
            late: f32,
            hw_conditions: bool,
        ) -> Run {
            let half_lock = 135f32.to_radians();
            let stop = (base.rotation_deg / 2.0).to_radians();
            let (mut theta, mut omega) = (start_deg.to_radians(), 0.0f32);
            let mut shaper = GameShaper::default();
            let mut game = FfbOutput::default();
            let mut out = FfbOutput::default();
            // (time it arrives, value)
            let mut to_game: Vec<(f32, f32)> = Vec::new();
            let mut to_feeder: Vec<(f32, f32)> = Vec::new();
            let (mut steer_seen, mut next_tick, mut next_frame) = (0.0f32, 0.0f32, 0.0f32);
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            let mut t = 0.0f32;
            while t < secs {
                if t >= next_tick {
                    next_tick += TICK;
                    let steer_now = (theta / half_lock).clamp(-1.0, 1.0);
                    to_game.push((t + IN_DELAY, steer_now));
                    while let Some(&(at, f)) = to_feeder.first() {
                        if at > t {
                            break;
                        }
                        game.constant = f;
                        to_feeder.remove(0);
                    }
                    out = shaper.shape_with_steer(TICK, steer_now, game, gain, &shaping);
                }
                if t >= next_frame {
                    next_frame += FRAME;
                    while let Some(&(at, s)) = to_game.first() {
                        if at > t {
                            break;
                        }
                        steer_seen = s;
                        to_game.remove(0);
                    }
                    to_feeder.push((t + OUT_DELAY + late, game_force(steer_seen)));
                }
                let hw_damper = if hw_conditions { out.damper } else { 0.0 };
                let hw_friction = if hw_conditions { out.friction } else { 0.0 };
                let damper = hw_damper * base.torque * (omega / DAMPER_FULL_SPEED).clamp(-1.0, 1.0);
                let drive = out.constant * base.torque - damper - base.damping * omega;
                let grip = hw_friction * base.torque + base.coulomb;
                // friction holds a wheel at rest that it can hold, and
                // stops one rather than turning it around
                if omega == 0.0 {
                    if drive.abs() > grip {
                        omega = (drive - grip * drive.signum()) / base.inertia * H;
                    }
                } else {
                    let next = omega + (drive - grip * omega.signum()) / base.inertia * H;
                    omega = if next.signum() == omega.signum() {
                        next
                    } else {
                        0.0
                    };
                }
                theta += omega * H;
                if theta.abs() > stop {
                    theta = theta.clamp(-stop, stop);
                    omega = 0.0;
                }
                if t > secs - 2.0 {
                    lo = lo.min(theta);
                    hi = hi.max(theta);
                }
                t += H;
            }
            Run {
                swing_deg: (hi - lo).to_degrees(),
                max_deg: lo.abs().max(hi.abs()).to_degrees(),
            }
        }
    }

    #[test]
    fn the_games_delayed_centring_rocks_an_unshaped_direct_drive_base_at_any_strength() {
        use plant::*;
        for gain in [1.0, 0.5, 0.25] {
            let r = run(CSL_DD, Shaping::NONE, gain, 45.0, 8.0);
            assert!(
                r.swing_deg > 90.0,
                "strength {gain}: the wheel keeps swinging ({} degrees)",
                r.swing_deg
            );
        }
    }

    #[test]
    fn the_cabinets_own_damping_kept_the_same_loop_still() {
        let r = plant::run(plant::CABINET, Shaping::NONE, 1.0, 45.0, 8.0);
        assert!(r.swing_deg < 1.0, "{} degrees", r.swing_deg);
    }

    #[test]
    fn shaped_the_direct_drive_base_settles_at_every_strength_and_latency() {
        use plant::*;
        for late in [0.0, 0.02, 0.04, 0.06] {
            for gain in [2.0, 1.0, 0.5, 0.25] {
                let r = run_late(CSL_DD, Shaping::DIRECT_DRIVE, gain, 45.0, 8.0, late);
                assert!(
                    r.swing_deg < 1.0 && r.max_deg < 12.0,
                    "strength {gain}, {late} s later: swing {} max {} degrees",
                    r.swing_deg,
                    r.max_deg
                );
            }
        }
        let r = run(CSL_DD, Shaping::DIRECT_DRIVE, 0.5, 540.0, 8.0);
        assert!(
            r.swing_deg < 1.0 && r.max_deg < 12.0,
            "from full lock: {}",
            r.max_deg
        );
    }

    #[test]
    fn software_velocity_damping_settles_direct_drive_even_without_hardware_damper() {
        use plant::*;
        // Without velocity_damping, dropping SDL_HAPTIC_DAMPER/FRICTION
        // (Linux ff-memless or Fanatec DPR=0) rocks lock to lock.
        let hw_only = Shaping {
            velocity_damping: 0.0,
            ..Shaping::DIRECT_DRIVE
        };
        let unbound = run_constant_only(CSL_DD, hw_only, 0.5, 45.0, 8.0, 0.02);
        assert!(
            unbound.swing_deg > 90.0,
            "without software velocity damping, constant-only swings {} deg",
            unbound.swing_deg
        );
        // With software velocity damping, constant-force alone settles cleanly.
        for late in [0.0, 0.02, 0.04, 0.06] {
            for gain in [1.0, 0.5, 0.25] {
                let r = run_constant_only(CSL_DD, Shaping::DIRECT_DRIVE, gain, 45.0, 8.0, late);
                assert!(
                    r.swing_deg < 2.0 && r.max_deg < 12.0,
                    "constant-only strength {gain}, {late} s later: swing {} max {} degrees",
                    r.swing_deg,
                    r.max_deg
                );
            }
        }
    }

    #[test]
    fn a_geared_wheels_floor_is_too_little_for_a_direct_drive_base() {
        use plant::*;
        let r = run_late(CSL_DD, Shaping::GEARED, 0.5, 45.0, 8.0, 0.04);
        assert!(r.swing_deg > 90.0, "{} degrees", r.swing_deg);
        // and slew limiting alone does nothing for the loop
        let slew = Shaping {
            damper: 0.0,
            friction: 0.0,
            velocity_damping: 0.0,
            center_deadband: 0.0,
            ..Shaping::DIRECT_DRIVE
        };
        let r = run(CSL_DD, slew, 0.5, 45.0, 8.0);
        assert!(r.swing_deg > 90.0, "{} degrees", r.swing_deg);
    }

    #[test]
    fn shaping_keeps_the_cabinet_still() {
        let r = plant::run(plant::CABINET, Shaping::GEARED, 1.0, 45.0, 8.0);
        assert!(r.swing_deg < 1.0, "{} degrees", r.swing_deg);
    }

    #[test]
    fn the_shapings_effect_parameters() {
        assert_eq!(
            Shaping::GEARED,
            Shaping {
                slew_per_sec: 16.0,
                damper: 0.05,
                friction: 0.04,
                velocity_damping: 0.0,
                center_deadband: 0.0,
            }
        );
        assert_eq!(
            Shaping::DIRECT_DRIVE,
            Shaping {
                slew_per_sec: 16.0,
                damper: 0.35,
                friction: 0.04,
                velocity_damping: 0.14,
                center_deadband: 0.03,
            }
        );
        assert_eq!(Shaping::for_wheel(true), Shaping::DIRECT_DRIVE);
        assert_eq!(Shaping::for_wheel(false), Shaping::GEARED);

        // a full push from the game, at the direct-drive base's 50 %
        let push = FfbOutput {
            constant: 1.0,
            ..FfbOutput::default()
        };
        let mut s = GameShaper::default();
        let first = s.shape(0.004, push, 0.5, &Shaping::DIRECT_DRIVE);
        assert_eq!(
            first,
            FfbOutput {
                constant: 16.0 * 0.004 * 0.5,
                damper: 0.35 * 0.5,
                friction: 0.02,
                rumble: 0.0
            }
        );
        // lowering gain to 25 % keeps at least the 50 % damper floor
        let low = GameShaper::default().shape(0.004, push, 0.25, &Shaping::DIRECT_DRIVE);
        assert!((low.damper - 0.35 * 0.5).abs() < 1e-6);
        // full scale after 1/16 s
        let mut out = first;
        for _ in 0..15 {
            out = s.shape(0.004, push, 0.5, &Shaping::DIRECT_DRIVE);
        }
        assert!((out.constant - 0.5).abs() < 1e-5, "{}", out.constant);

        // the game's damper (Initial D's centring) wins when stronger
        let id = FfbOutput {
            damper: 0.8,
            rumble: 0.5,
            ..FfbOutput::default()
        };
        let out = GameShaper::default().shape(0.004, id, 1.0, &Shaping::DIRECT_DRIVE);
        assert_eq!((out.damper, out.friction, out.rumble), (0.8, 0.04, 0.5));

        // strength 0 is off, floors included; NONE passes the game through
        let off = GameShaper::default().shape(0.004, push, 0.0, &Shaping::DIRECT_DRIVE);
        assert_eq!(off, FfbOutput::default());
        let raw = GameShaper::default().shape(0.004, push, 1.0, &Shaping::NONE);
        assert_eq!(raw, push);
        let raw = GameShaper::default().shape(0.0, push, 1.0, &Shaping::NONE);
        assert_eq!(raw.constant, 1.0, "no slew even at dt 0");
    }

    const DT: f32 = 1.0 / 250.0;
    /// rea-rad-mobile's top speed, in its game units.
    const RAD_TOP: f32 = 430.0;

    fn run(
        e: &mut SyntheticFfb,
        secs: f32,
        steer: f32,
        car: Option<CarState>,
        s: &FfbSettings,
    ) -> FfbOutput {
        let mut out = FfbOutput::default();
        for _ in 0..(secs / DT) as usize {
            out = e.update(DT, steer, car, s);
        }
        out
    }

    fn engine() -> SyntheticFfb {
        SyntheticFfb::new(Tuning::ARCADE)
    }

    /// A race at `speed` in rea-rad-mobile's units.
    fn racing(speed: f32) -> Option<CarState> {
        Some(CarState {
            racing: true,
            speed: speed / RAD_TOP,
            contact: None,
        })
    }

    fn full() -> FfbSettings {
        FfbSettings {
            strength: 100,
            ..Default::default()
        }
    }

    #[test]
    fn the_hit_threshold_is_rad_mobiles_in_top_speeds() {
        // 600 units/s at a top speed of 430
        assert!((Tuning::ARCADE.hit_decel * RAD_TOP - 600.0).abs() < 1e-3);
        assert!((Tuning::ARCADE.hit_decel - 1.395).abs() < 1e-3);
    }

    #[test]
    fn centring_stiffens_with_speed() {
        let slow = run(&mut engine(), 0.5, 0.5, racing(0.0), &full());
        let fast = run(&mut engine(), 0.5, 0.5, racing(RAD_TOP), &full());
        assert!(
            slow.constant < 0.0 && fast.constant < 0.0,
            "pulls back to the left"
        );
        assert!((slow.constant + 0.125).abs() < 1e-3);
        assert!((fast.constant + 0.5).abs() < 1e-3);
        assert!(fast.damper > slow.damper);
        assert!((fast.friction - Tuning::ARCADE.friction).abs() < 1e-6);
    }

    #[test]
    fn the_force_is_slew_limited() {
        let first = engine().update(0.01, 1.0, racing(RAD_TOP), &full());
        assert!((first.constant + 0.01 * Tuning::ARCADE.slew_per_sec).abs() < 1e-4);
    }

    #[test]
    fn strength_and_invert_scale_everything() {
        let with = |s: FfbSettings| run(&mut engine(), 0.5, 0.5, racing(200.0), &s);
        let full_out = with(full());
        let half = with(FfbSettings {
            strength: 50,
            ..Default::default()
        });
        let inv = with(FfbSettings {
            strength: 100,
            invert: true,
            rumble: 100,
        });
        let off = with(FfbSettings {
            strength: 0,
            ..Default::default()
        });
        assert!((half.constant - full_out.constant / 2.0).abs() < 1e-4);
        assert!((half.damper - full_out.damper / 2.0).abs() < 1e-4);
        assert!((inv.constant + full_out.constant).abs() < 1e-4);
        assert_eq!(off.constant, 0.0);
        assert_eq!(off.damper, 0.0);
    }

    #[test]
    fn outside_a_race_only_the_idle_spring_remains() {
        let demo = Some(CarState {
            racing: false,
            speed: 1.0,
            contact: Some(Side::Right),
        });
        let out = run(&mut engine(), 0.5, 1.0, demo, &full());
        assert!((out.constant + Tuning::ARCADE.spring_idle).abs() < 1e-3);
        assert_eq!(out.rumble, 0.0);
        let none = run(&mut engine(), 0.5, 1.0, None, &full());
        assert_eq!(none, out);
    }

    #[test]
    fn a_crash_jolts_but_braking_does_not() {
        let s = full();
        let mut e = engine();
        run(&mut e, 0.5, 0.3, racing(400.0), &s);
        // hard braking: about 80 units a second
        let mut speed = 400.0;
        for _ in 0..250 {
            speed -= 80.0 * DT;
            let out = e.update(DT, 0.3, racing(speed), &s);
            assert!(out.rumble == 0.0, "braking must not jolt");
        }
        // a wall: 250 units lost in a tenth of a second
        let mut jolted = false;
        for _ in 0..25 {
            speed = (speed - 10.0).max(50.0);
            let out = e.update(DT, 0.3, racing(speed), &s);
            jolted |= out.rumble > 0.5 && out.constant < -0.4;
        }
        assert!(jolted, "the hit throws the wheel against the turn");
    }

    #[test]
    fn a_new_race_does_not_jolt() {
        let s = full();
        let mut e = engine();
        // the attract demo drives fast, then a player's race starts from zero
        let demo = Some(CarState {
            racing: false,
            speed: 400.0 / RAD_TOP,
            contact: None,
        });
        run(&mut e, 1.0, 0.0, demo, &s);
        let out = run(&mut e, 0.5, 0.0, racing(0.0), &s);
        assert_eq!(out.rumble, 0.0);
        assert!(out.constant.abs() < 0.01);
    }

    #[test]
    fn scraping_the_wall_pushes_away_and_buzzes() {
        let s = full();
        let right_wall = Some(CarState {
            racing: true,
            speed: 300.0 / RAD_TOP,
            contact: Some(Side::Right),
        });
        let out = run(&mut engine(), 0.3, 0.0, right_wall, &s);
        assert!(out.rumble > 0.3);
        let mut e = engine();
        let mut sum = 0.0;
        for _ in 0..250 {
            sum += e.update(DT, 0.0, right_wall, &s).constant;
        }
        assert!(
            sum / 250.0 < -0.1,
            "on average pushed left, away from the wall"
        );
        assert_eq!(Side::Left.sign(), -1.0);
    }

    #[test]
    fn the_test_pattern_pushes_left_then_right_then_rests() {
        let s = FfbSettings {
            strength: 10,
            ..Default::default()
        };
        let at = |ms| test_pattern(ms, &s).map(|o| o.constant);
        let push = 0.25 * 0.6; // at least 25 %
        assert!((at(0).unwrap() + push).abs() < 1e-6);
        assert!((at(499).unwrap() + push).abs() < 1e-6);
        assert!((at(500).unwrap() - push).abs() < 1e-6);
        assert_eq!(at(1200), Some(0.0));
        assert_eq!(at(TEST_PATTERN_MS), None);
        assert_eq!(test_pattern(0, &s).unwrap().rumble, 0.6);
        let strong = test_pattern(600, &FfbSettings { strength: 100, ..s }).unwrap();
        assert!((strong.constant - 0.6).abs() < 1e-6);
    }
}
