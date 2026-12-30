//! The input thread of the TeknoParrot hubs: it owns SDL, reads wheels and
//! pads, merges them into the cabinet's controls and, while a game runs,
//! writes them to the game's input in the game's line format (a [`Wire`]:
//! windowsarcadeloader's stick lines, Dolphin's pipe commands) and plays
//! the force feedback the game sends back. Between games it only reports
//! what it sees ([`Snapshot`]). From sega's `input.rs`, the best of the
//! three copies, with nintendo's wire and pitch.
//!
//! The game knowledge stays in the launcher: its buttons and pad map, the
//! [`Wire`] (line format, aim, synthetic force feedback), the sink when it
//! isn't the loader's stdin (Dolphin's FIFO), and its settings turned into
//! a [`Tuning`]. A run hands the thread its input through [`Feeding`] (a
//! [`supervise::Feed`]) or, in a headless test, plays a [`Script`] through
//! [`Scripted`].

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rea_launcher::ffb::{FfbOutput, GameShaper, Shaping};
use rea_launcher::hub::HubPaths;
use rea_launcher::wal::{Ffb, Out};
use rea_launcher::wheel::{
    Action, Binding, Control, Controls, DeviceId, DeviceState, KeyMap, KeyboardDriver, Kind,
    PadInput, PadMap, PadSettings, PedalAxis, Script, Source, SteeringLock, WheelButtons,
    WheelCandidate, WheelProfile, WheelSettings, dinput::NoButtons, find_aux, guess_pedals,
    pick_wheel, read_pad,
};

use crate::keyboard::{KeyboardReader, SessionFocus};
use crate::policy::HapticPolicy;
use crate::sdl::{Device, Devices, Sdl};
use crate::supervise::{self, Outputs};

/// How often devices are read and the force feedback refreshed.
pub const TICK: Duration = Duration::from_millis(4);
/// The game's input is written at least this often even without a change.
pub const REFRESH: Duration = Duration::from_millis(100);
/// A script's line is written at least this often (Dolphin's pipe drops
/// what came before it opened).
const SCRIPT_REFRESH: Duration = Duration::from_millis(200);

/// One look at the controls.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Frame {
    pub controls: Controls,
    /// The first pad's left stick, up/down (−1 up … 1 down), dead zone
    /// applied: Dolphin's handle pitch, a gun's crosshair height.
    pub pitch: f32,
    /// The d-pad or hat switch on any connected pad or wheel (never the
    /// left stick), in XInput bits ([`rea_launcher::pad::DPAD_UP`]..
    /// [`rea_launcher::pad::DPAD_RIGHT`]), for cabinets with menu buttons.
    pub dpad: u16,
    /// Seconds since the last frame.
    pub dt: f32,
}

/// A game's input format, and what it does with force feedback.
pub trait Wire: Send + 'static {
    /// The text to write for `frame`: whole lines, each ending in `\n`.
    fn encode(&mut self, frame: &Frame) -> String;
    /// One line the game wrote (`out …`), into its force feedback state;
    /// whether it was one. The default reads windowsarcadeloader's
    /// ([`Ffb::apply`]).
    fn output(&mut self, line: &str, ffb: &mut Ffb) -> bool {
        ffb.apply(line)
    }
    /// What the wheel plays this tick: by default the game's own force
    /// (`game`, already scaled by the player's strength).
    fn force(&mut self, game: FfbOutput, _frame: &Frame) -> FfbOutput {
        game
    }
    /// What a script writes before letting go of the input (`quit` for
    /// windowsarcadeloader).
    fn quit(&self) -> Option<&'static str> {
        None
    }
}

/// The player's wheel and pad options for one run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tuning {
    /// Stick dead zone, fraction of the travel (0–0.3).
    pub deadzone: f32,
    pub lock: SteeringLock,
    /// Force feedback strength (1.0 = the game's).
    pub ffb_gain: f32,
    /// Flip the sign of the constant force (for wheel bases or Windows
    /// DirectInput drivers that report the steering motor backwards, such as
    /// Thrustmaster T300RS in rea-teknoparrot-sega-series#17). Hardware
    /// damper, friction and pad rumble stay unsigned.
    pub ffb_invert: bool,
    /// The strength used instead of `ffb_gain` when the wheel driving is a
    /// direct-drive base ([`rea_launcher::wheel::known::direct_drive`]);
    /// `None` plays `ffb_gain` on every wheel (the player set a strength).
    /// The default is [`rea_launcher::ffb::DIRECT_DRIVE_STRENGTH`]: a
    /// cabinet's forces at full strength rock a direct-drive base from
    /// lock to lock (rea-teknoparrot-sega-series#6).
    pub direct_drive_gain: Option<f32>,
    /// How the game's own forces are shaped on a geared or belted wheel
    /// ([`Shaping::GEARED`]) and on a direct-drive base
    /// ([`Shaping::DIRECT_DRIVE`]): slew-limited, over a damper and
    /// friction floor, once the game has sent force feedback. A game that
    /// centres the wheel itself through its frame and the pipes is a
    /// delayed spring: undamped, it rocks a direct-drive base from lock to
    /// lock at any strength (rea-teknoparrot-sega-series#6).
    /// [`Shaping::NONE`] plays the game's forces as they come.
    pub shaping: Shaping,
    pub direct_drive_shaping: Shaping,
}

impl Tuning {
    /// No force feedback at all (a feed without a wheel to push).
    fn silent() -> Tuning {
        Tuning {
            ffb_gain: 0.0,
            direct_drive_gain: None,
            ..Tuning::default()
        }
    }

    /// The shaping for the driving wheel `vid`:`pid`.
    pub fn shaping_for(&self, vid: u16, pid: u16) -> Shaping {
        if rea_launcher::wheel::known::direct_drive(vid, pid) {
            self.direct_drive_shaping
        } else {
            self.shaping
        }
    }

    /// The strength for the driving wheel `vid`:`pid`.
    pub fn gain_for(&self, vid: u16, pid: u16) -> f32 {
        match self.direct_drive_gain {
            Some(g) if rea_launcher::wheel::known::direct_drive(vid, pid) => g,
            _ => self.ffb_gain,
        }
    }
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            deadzone: 0.0,
            lock: SteeringLock::DEFAULT,
            ffb_gain: 1.0,
            ffb_invert: false,
            direct_drive_gain: Some(f32::from(rea_launcher::ffb::DIRECT_DRIVE_STRENGTH) / 100.0),
            shaping: Shaping::GEARED,
            direct_drive_shaping: Shaping::DIRECT_DRIVE,
        }
    }
}

/// The settings' dead zone (0–0.3 of the stick's travel) in raw stick units.
pub fn stick_deadzone(fraction: f32) -> u16 {
    (fraction.clamp(0.0, 0.3) * 32767.0).round() as u16
}

/// A stick axis (raw −32768..32767) as −1..1, zero inside the dead zone
/// and rescaled outside it.
pub fn stick_axis(raw: i16, deadzone: u16) -> f32 {
    let v = f32::from(raw).max(-32767.0);
    let dz = f32::from(deadzone).min(32000.0);
    if v.abs() <= dz {
        0.0
    } else {
        (v.signum() * (v.abs() - dz) / (32767.0 - dz)).clamp(-1.0, 1.0)
    }
}

pub enum Command {
    /// Start feeding a game: `sink` is its input.
    Attach {
        sink: Box<dyn Write + Send>,
        wire: Box<dyn Wire>,
        tuning: Tuning,
    },
    /// A force feedback line from the game.
    Output(String),
    /// Stop feeding; the sink is closed and the force feedback released.
    Detach,
    /// A new pad layout: the `PadMap<B>` of the buttons the thread was
    /// started with ([`InputService::set_pad_map`]); another type is
    /// ignored.
    PadMap(Box<dyn std::any::Any + Send>),
    /// A new keyboard layout: the `KeyMap<B>` of the buttons the thread was
    /// started with ([`InputService::set_key_map`]); another type is
    /// ignored.
    KeyMap(Box<dyn std::any::Any + Send>),
    /// A refreshed focus snapshot of the running session
    /// ([`Feeding`] -> `supervise::Feed::tick_group`).
    SessionFocus(SessionFocus),
    /// A remapped wheel profile: the `WheelProfile<B>` of the buttons the
    /// thread was started with ([`InputService::set_wheel_profile`]).
    WheelProfile(Box<dyn std::any::Any + Send>),
    /// Reloads the wheel profile from disk / defaults
    /// ([`InputService::reset_wheel_profile`]).
    ResetWheelProfile,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    pub name: String,
    pub kind: Kind,
    pub haptic: bool,
}

/// The wheel driving the car, as its profile reads it (a loader that reads
/// the wheel itself is told which one and how: Dolphin, lindbergh-loader).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WheelInfo {
    pub name: String,
    pub guid: String,
    /// The OS device path SDL reports (which of a wheel's HID collections
    /// this is); empty when SDL can't say.
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub steer_axis: usize,
    pub gas: Option<PedalAxis>,
    pub brake: Option<PedalAxis>,
    pub buttons: WheelButtons,
}

impl WheelInfo {
    /// The wheel as an emulator that opens it itself is told about it
    /// ([`rea_launcher::hub::wheel_map`]): its axes with their calibrated
    /// rest and peak, Start and the coin from its buttons, the face
    /// buttons, and `paddles` (right/up, left/down) when the hub knows
    /// them (its `wheel.ini`'s gear buttons, else
    /// [`rea_launcher::wheel::known`]).
    pub fn emu(&self, paddles: Option<(usize, usize)>) -> rea_launcher::hub::wheel_map::EmuWheel {
        let b = self.buttons;
        let paddles = paddles.or_else(|| {
            rea_launcher::wheel::known::lookup(self.vid, self.pid)
                .and_then(|k| k.paddles)
                .map(|(up, down)| (usize::from(up), usize::from(down)))
        });
        rea_launcher::hub::wheel_map::EmuWheel {
            name: self.name.clone(),
            guid: self.guid.clone(),
            path: self.path.clone(),
            steer_axis: self.steer_axis,
            gas: self.gas,
            brake: self.brake,
            start: Some(usize::from(b.start)),
            coin: Some(usize::from(b.back)),
            gear_up: paddles.map(|p| p.0),
            gear_down: paddles.map(|p| p.1),
            face: [b.a, b.b, b.x, b.y].map(|n| Some(usize::from(n))),
        }
    }

    fn of_with_buttons<B: Control>(
        d: &crate::sdl::Device,
        p: &WheelProfile<B>,
        buttons: WheelButtons,
    ) -> WheelInfo {
        WheelInfo {
            name: d.id.name.clone(),
            guid: d.id.guid.clone(),
            path: d.path.clone(),
            vid: p.wheel.vid,
            pid: p.wheel.pid,
            steer_axis: p.steer_axis,
            gas: p.gas.map(|(_, a)| a),
            brake: p.brake.map(|(_, a)| a),
            buttons,
        }
    }
}

/// What the window shows.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub devices: Vec<DeviceInfo>,
    /// The device driving the car (the first wheel, else the first pad),
    /// by index into `devices`.
    pub driver: Option<usize>,
    pub wheel: Option<WheelInfo>,
    pub controls: Controls,
    pub feeding: bool,
    pub error: Option<String>,
    /// The menu buttons down on any device, in XInput bits
    /// ([`rea_launcher::pad`]; a wheel's d-pad too), for the hub's pad
    /// navigation: `hub::Input::from_pad(&mut pad_nav, snapshot.nav)`.
    pub nav: u16,
    /// The first pad input held now on any pad (a trigger past half way
    /// counts), for the hub's rebinding (`PadCapture::tick_held`).
    pub held: Option<PadInput>,
}

/// Raw `(id, state)` pairs of the active wheel (index 0) and up to three
/// candidate auxiliary devices.
pub type WheelLiveDevices = Vec<(DeviceId, DeviceState)>;

#[derive(Default)]
struct LiveWheel {
    profile: Option<Box<dyn std::any::Any + Send>>,
    devices: WheelLiveDevices,
}

/// The input thread.
pub struct InputService {
    tx: Sender<Command>,
    snapshot: Arc<Mutex<Snapshot>>,
    wheel_live: Arc<Mutex<LiveWheel>>,
    /// Set on drop: the thread ends even while senders live.
    quit: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl InputService {
    /// Starts the thread with the launcher's pad layout and the buttons a
    /// wheel's shift paddles press (right, left).
    pub fn start<B: Control + Send>(pad_map: PadMap<B>, paddles: Option<(B, B)>) -> InputService {
        Self::start_with_wheel_file(pad_map, paddles, None)
    }

    /// Starts the thread, preferring a saved `wheel.ini` profile at
    /// `wheel_file` when present and matching the connected wheel's
    /// `(vid, pid)`.
    pub fn start_with_wheel_file<B: Control + Send>(
        pad_map: PadMap<B>,
        paddles: Option<(B, B)>,
        wheel_file: Option<PathBuf>,
    ) -> InputService {
        let (tx, rx) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let shared = Arc::clone(&snapshot);
        let wheel_live = Arc::new(Mutex::new(LiveWheel::default()));
        let shared_wheel = Arc::clone(&wheel_live);
        let quit = Arc::new(AtomicBool::new(false));
        let quitting = Arc::clone(&quit);
        let thread = std::thread::Builder::new()
            .name("input".into())
            .spawn(move || {
                run(
                    rx,
                    shared,
                    shared_wheel,
                    &quitting,
                    pad_map,
                    paddles,
                    wheel_file,
                )
            })
            .expect("spawn input thread");
        InputService {
            tx,
            snapshot,
            wheel_live,
            quit,
            thread: Some(thread),
        }
    }

    pub fn sender(&self) -> Sender<Command> {
        self.tx.clone()
    }

    /// Reads pads with `map` from now on (the player changed the layout);
    /// `B` must be the buttons the thread was started with.
    pub fn set_pad_map<B: Control + Send>(&self, map: PadMap<B>) {
        let _ = self.tx.send(Command::PadMap(Box::new(map)));
    }

    /// Reads the focused session's keyboard with `map` from now on (for
    /// example after loading `key_*` overrides from `controls.cfg`); `B`
    /// must be the buttons the thread was started with.
    pub fn set_key_map<B: Control + Send>(&self, map: KeyMap<B>) {
        let _ = self.tx.send(Command::KeyMap(Box::new(map)));
    }

    /// Reads the connected wheel with `profile` from now on (the player
    /// remapped a wheel axis or button); `B` must be the buttons the thread
    /// was started with.
    pub fn set_wheel_profile<B: Control + Send>(&self, profile: WheelProfile<B>) {
        let _ = self.tx.send(Command::WheelProfile(Box::new(profile)));
    }

    /// Reloads the wheel profile from disk or defaults (after the player
    /// reset their wheel layout).
    pub fn reset_wheel_profile(&self) {
        let _ = self.tx.send(Command::ResetWheelProfile);
    }

    /// The connected wheel's active profile and the raw readings of the
    /// wheel plus up to three candidate auxiliary devices, for remapping on
    /// the Controls page (`rea_launcher::hub::bindings::WheelRebind`).
    pub fn wheel_state<B: Control>(&self) -> Option<(WheelProfile<B>, WheelLiveDevices)> {
        let guard = self.wheel_live.lock().ok()?;
        let profile = guard
            .profile
            .as_ref()?
            .downcast_ref::<WheelProfile<B>>()?
            .clone();
        if guard.devices.is_empty() {
            return None;
        }
        Some((profile, guard.devices.clone()))
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

impl Drop for InputService {
    fn drop(&mut self) {
        self.quit.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// What the feeder's force reaches: the force feedback of the one wheel
/// open ([`Devices::force_feedback`]) and the motors of a pad
/// ([`Device::rumble`]). [`Devices`] in the input thread; a recording fake
/// in the tests.
trait Actuators {
    /// Drives the force feedback of the device at `index`.
    fn force_feedback(&mut self, index: usize, out: &FfbOutput);
    /// Releases the wheel's force feedback.
    fn release_force_feedback(&mut self);
    /// Both motors of the pad at `index` at `strength` (0..1; 0 stops).
    fn rumble(&mut self, index: usize, strength: f32);
}

impl Actuators for Devices<'_> {
    fn force_feedback(&mut self, index: usize, out: &FfbOutput) {
        Devices::force_feedback(self, index, out);
    }

    fn release_force_feedback(&mut self) {
        Devices::release_force_feedback(self);
    }

    fn rumble(&mut self, index: usize, strength: f32) {
        if let Some(d) = self.get_mut(index) {
            d.rumble(strength);
        }
    }
}

/// Sends the game's force to the device driving: a wheel (or any device
/// that is not a pad) plays it as force feedback, a pad as rumble, as
/// rea-rad-mobile does. Until v0.14.1 a pad driving got the wheel's path,
/// which opens SDL's haptic for a constant force a pad doesn't have, so
/// the game's vibration never reached it (rea-launcher-sdk#7).
#[derive(Debug, Default)]
struct Feedback {
    /// The pad rumbling, to stop when another device drives or the game
    /// ends.
    rumbling: Option<usize>,
}

impl Feedback {
    /// Plays `out` on device `index`, of kind `kind`.
    fn play(&mut self, a: &mut impl Actuators, index: usize, kind: Kind, out: &FfbOutput) {
        if kind == Kind::Pad {
            if self.rumbling.is_some_and(|p| p != index) {
                self.stop_rumble(a);
            }
            // a pad has no wheel to hold: let go of one held before
            a.release_force_feedback();
            a.rumble(index, out.rumble);
            self.rumbling = Some(index);
        } else {
            self.stop_rumble(a);
            a.force_feedback(index, out);
        }
    }

    /// Nothing drives (or the game ended): no force, no rumble.
    fn stop(&mut self, a: &mut impl Actuators) {
        a.release_force_feedback();
        self.stop_rumble(a);
    }

    fn stop_rumble(&mut self, a: &mut impl Actuators) {
        if let Some(p) = self.rumbling.take() {
            a.rumble(p, 0.0);
        }
    }
}

/// A game being fed.
struct Fed {
    sink: Box<dyn Write + Send>,
    wire: Box<dyn Wire>,
    tuning: Tuning,
    ffb: Ffb,
    /// The game has sent force feedback (the shaping's floors wait for
    /// it: a game without a motor leaves the wheel alone).
    forcing: bool,
    shaper: GameShaper,
    last: String,
    sent: Option<Instant>,
}

impl Fed {
    fn new(sink: Box<dyn Write + Send>, wire: Box<dyn Wire>, tuning: Tuning) -> Fed {
        Fed {
            sink,
            wire,
            tuning,
            ffb: Ffb::default(),
            forcing: false,
            shaper: GameShaper::default(),
            last: String::new(),
            sent: None,
        }
    }

    /// Writes `frame` when it changed, or `refresh` after the last write.
    fn send(&mut self, frame: &Frame, refresh: Duration) -> io::Result<()> {
        let text = self.wire.encode(frame);
        if text != self.last || self.sent.is_none_or(|t| t.elapsed() >= refresh) {
            self.sink.write_all(text.as_bytes())?;
            self.sink.flush()?;
            self.last = text;
            self.sent = Some(Instant::now());
        }
        Ok(())
    }

    /// One line the game wrote.
    fn output(&mut self, line: &str) {
        self.forcing |= self.wire.output(line, &mut self.ffb);
    }

    /// The force for the driving device `vid`:`pid` ([`Tuning::gain_for`],
    /// [`Tuning::shaping_for`]).
    fn force(&mut self, frame: &Frame, vid: u16, pid: u16) -> FfbOutput {
        let shaping = if self.forcing {
            self.tuning.shaping_for(vid, pid)
        } else {
            Shaping::NONE
        };
        let gain = self.tuning.gain_for(vid, pid);
        let game = self.shaper.shape_with_steer(
            frame.dt,
            frame.controls.steer,
            self.ffb.0,
            gain,
            &shaping,
        );
        let mut out = self.wire.force(game, frame);
        if self.tuning.ffb_invert {
            out.constant = -out.constant;
        }
        out
    }
}

fn run<B: Control + Send>(
    rx: Receiver<Command>,
    shared: Arc<Mutex<Snapshot>>,
    shared_wheel: Arc<Mutex<LiveWheel>>,
    quit: &AtomicBool,
    pad_map: PadMap<B>,
    paddles: Option<(B, B)>,
    wheel_file: Option<PathBuf>,
) {
    let sdl = match Sdl::init(&[]) {
        Ok(s) => s,
        Err(e) => {
            if let Ok(mut s) = shared.lock() {
                s.error = Some(format!("controllers unavailable: {e}"));
            }
            // still feed a game (neutral input) so it never waits on us
            idle_without_sdl(rx, &shared, quit);
            return;
        }
    };
    let mut saved_cfgs: Vec<(WheelProfile<B>, String)> =
        load_saved_profiles(wheel_file.as_deref(), Some(&HubPaths::shared_wheel_file()));
    let mut devices = Devices::new(&sdl, HapticPolicy::default());
    let mut key_map = KeyMap::defaults(&pad_map);
    let mut custom_key_map = false;
    let mut kb_driver = KeyboardDriver::default();
    let mut kb_reader = KeyboardReader::new();
    let mut session_focus = SessionFocus::default();
    let mut pads = PadSettings::new(pad_map);
    let mut wheels = WheelSettings::default();
    let mut profile: Option<WheelProfile<B>> = None;
    let mut wheel_buttons = WheelButtons::GENERIC;
    let mut fed: Option<Fed> = None;
    let mut feedback = Feedback::default();
    let mut last = Instant::now();
    while !quit.load(Ordering::SeqCst) {
        loop {
            match rx.try_recv() {
                Ok(Command::Attach { sink, wire, tuning }) => {
                    pads.stick_deadzone = stick_deadzone(tuning.deadzone);
                    wheels.lock = tuning.lock;
                    kb_driver.reset();
                    fed = Some(Fed::new(sink, wire, tuning));
                }
                Ok(Command::Output(line)) => {
                    if let Some(f) = fed.as_mut() {
                        f.output(&line);
                    }
                }
                Ok(Command::Detach) => {
                    fed = None;
                    session_focus = SessionFocus::default();
                    kb_reader.detach();
                    kb_driver.reset();
                    feedback.stop(&mut devices);
                }
                Ok(Command::PadMap(map)) => {
                    if let Ok(map) = map.downcast::<PadMap<B>>() {
                        pads.map = *map;
                        if !custom_key_map {
                            key_map = KeyMap::defaults(&pads.map);
                        }
                    }
                }
                Ok(Command::KeyMap(map)) => {
                    if let Ok(map) = map.downcast::<KeyMap<B>>() {
                        key_map = *map;
                        custom_key_map = true;
                    }
                }
                Ok(Command::SessionFocus(focus)) => {
                    session_focus = focus;
                }
                Ok(Command::WheelProfile(next)) => {
                    if let Ok(next) = next.downcast::<WheelProfile<B>>() {
                        let text = next.to_cfg("", "");
                        wheel_buttons =
                            WheelButtons::from_cfg(next.wheel.vid, next.wheel.pid, &text);
                        saved_cfgs.retain(|(p, _)| {
                            (p.wheel.vid, p.wheel.pid) != (next.wheel.vid, next.wheel.pid)
                        });
                        saved_cfgs.insert(0, ((*next).clone(), text));
                        profile = Some(*next);
                    }
                }
                Ok(Command::ResetWheelProfile) => {
                    saved_cfgs = load_saved_profiles(
                        wheel_file.as_deref(),
                        Some(&HubPaths::shared_wheel_file()),
                    );
                    profile = None;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        devices.pump();
        let list = devices.list();
        let saved_id = saved_cfgs.first().map(|(p, _)| &p.wheel);
        let wheel = pick_wheel_index(list, saved_id);
        let mut controls = Controls::default();
        if let Some((w, d)) = wheel.map(|w| (w, &list[w])) {
            let fresh = profile
                .as_ref()
                .is_none_or(|p| p.wheel.vid != d.id.vid || p.wheel.pid != d.id.pid);
            if fresh {
                let (mut resolved, buttons) =
                    resolve_wheel_profile(&d.id, &d.initial, &d.state, paddles, &saved_cfgs);
                add_wheel_buttons(&mut resolved, &pads.map);
                wheel_buttons = buttons;
                profile = Some(resolved);
            } else if let Some(p) = profile.as_mut() {
                fill_missing_pedals(p, &d.state);
            }
            if let Some(p) = &profile {
                let aux_state = p.aux.as_ref().and_then(|aux_id| {
                    let ids: Vec<DeviceId> = list.iter().map(|dev| dev.id.clone()).collect();
                    find_aux(&ids, aux_id, w).map(|idx| &list[idx].state)
                });
                controls = p.read(&wheels, &d.state, aux_state);
            }
        }
        if let Ok(mut wl) = shared_wheel.lock() {
            if let (Some(w), Some(p)) = (wheel, &profile) {
                let mut devs = Vec::with_capacity(4);
                devs.push((list[w].id.clone(), list[w].state.clone()));
                for (i, d) in list.iter().enumerate() {
                    if i != w && d.kind != Kind::Pad && devs.len() < 4 {
                        devs.push((d.id.clone(), d.state.clone()));
                    }
                }
                wl.profile = Some(Box::new(p.clone()));
                wl.devices = devs;
            } else {
                wl.profile = None;
                wl.devices.clear();
            }
        }
        let mut pad_driver = None;
        let mut pitch = 0.0;
        for (i, d) in list.iter().enumerate() {
            if let Some(pad) = d.pad {
                controls = controls.merge(read_pad(&pads, &pad, None));
                if pad_driver.is_none() {
                    pitch = stick_axis(pad.left_y, pads.stick_deadzone);
                    pad_driver = Some(i);
                }
            }
        }
        let driver = wheel.or(pad_driver);
        let dt = since(&mut last);
        let mut dpad = list.iter().fold(0, |bits, d| bits | d.dpad_bits());
        if fed.is_some() {
            match kb_reader.poll(&session_focus, key_map.bound_keys()) {
                Some(keys) => {
                    let (kb_controls, kb_pitch, kb_dpad) = kb_driver.step(dt, keys, &key_map);
                    controls = controls.merge(kb_controls);
                    if kb_pitch.abs() > pitch.abs() {
                        pitch = kb_pitch;
                    }
                    dpad |= kb_dpad;
                }
                None => kb_driver.reset(),
            }
        } else {
            kb_driver.reset();
        }
        let snapshot = Snapshot {
            devices: list
                .iter()
                .map(|d| DeviceInfo {
                    name: d.id.name.clone(),
                    kind: d.kind,
                    haptic: d.haptic,
                })
                .collect(),
            driver,
            wheel: wheel
                .zip(profile.as_ref())
                .map(|(w, p)| WheelInfo::of_with_buttons(&list[w], p, wheel_buttons)),
            controls,
            feeding: false,
            error: None,
            nav: list.iter().fold(0, |bits, d| bits | d.nav_bits()),
            held: list
                .iter()
                .filter_map(|d| d.pad)
                .find_map(|p| PadInput::held(&p)),
        };
        let frame = Frame {
            controls,
            pitch,
            dpad,
            dt,
        };
        if let Some(f) = fed.as_mut() {
            if f.send(&frame, REFRESH).is_err() {
                // the game is gone: nothing may keep pulling the wheel
                fed = None;
                session_focus = SessionFocus::default();
                kb_reader.detach();
                kb_driver.reset();
                feedback.stop(&mut devices);
            } else if let Some(d) = driver {
                let out = f.force(&frame, list[d].id.vid, list[d].id.pid);
                let kind = list[d].kind;
                feedback.play(&mut devices, d, kind, &out);
            } else {
                feedback.stop(&mut devices);
            }
        }
        if let Ok(mut s) = shared.lock() {
            *s = Snapshot {
                feeding: fed.is_some(),
                ..snapshot
            };
        }
        std::thread::sleep(TICK);
    }
}

/// Adds default wheel button bindings (A/B/X/Y/Start/Back from
/// [`WheelButtons::for_device`]) for any cabinet button bound to those pad
/// inputs in `pad_map` that is not already bound on the wheel (e.g. paddles).
fn add_wheel_buttons<B: Control>(profile: &mut WheelProfile<B>, pad_map: &PadMap<B>) {
    let wb = WheelButtons::for_device(profile.wheel.vid, profile.wheel.pid);
    for &b in B::ALL {
        if profile.buttons.iter().any(|(existing, _)| *existing == b) {
            continue;
        }
        let wheel_btn = pad_map.inputs(Action::Press(b)).find_map(|inp| match inp {
            PadInput::A => Some(wb.a),
            PadInput::B => Some(wb.b),
            PadInput::X => Some(wb.x),
            PadInput::Y => Some(wb.y),
            PadInput::Start => Some(wb.start),
            PadInput::Back => Some(wb.back),
            _ => None,
        });
        if let Some(btn) = wheel_btn {
            profile.buttons.push((
                b,
                Binding {
                    source: Source::Wheel,
                    button: usize::from(btn),
                },
            ));
        }
    }
    profile.buttons.sort_by_key(|(b, _)| *b);
}

/// Seconds since `last`, which becomes now.
fn since(last: &mut Instant) -> f32 {
    let now = Instant::now();
    let dt = now.duration_since(*last).as_secs_f32();
    *last = now;
    dt
}

/// Without SDL: a game still gets neutral input, so it never waits on us.
fn idle_without_sdl(rx: Receiver<Command>, shared: &Mutex<Snapshot>, quit: &AtomicBool) {
    let mut fed: Option<Fed> = None;
    let mut last = Instant::now();
    while !quit.load(Ordering::SeqCst) {
        match rx.recv_timeout(REFRESH) {
            Ok(Command::Attach { sink, wire, .. }) => {
                fed = Some(Fed::new(sink, wire, Tuning::silent()))
            }
            Ok(Command::Detach) => fed = None,
            Ok(
                Command::Output(_)
                | Command::PadMap(_)
                | Command::KeyMap(_)
                | Command::SessionFocus(_)
                | Command::WheelProfile(_)
                | Command::ResetWheelProfile,
            )
            | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        let neutral = Frame {
            dt: since(&mut last),
            ..Frame::default()
        };
        if fed
            .as_mut()
            .is_some_and(|f| f.send(&neutral, REFRESH).is_err())
        {
            fed = None;
        }
        if let Ok(mut s) = shared.lock() {
            s.feeding = fed.is_some();
        }
    }
}

/// The first wheel SDL sees and its guessed profile: a short look before a
/// game that reads the wheel itself starts (SDL is closed again before the
/// game opens it). `None` while the input thread holds SDL.
pub fn find_wheel() -> Option<WheelInfo> {
    find_wheel_with_profile(None)
}

/// Like [`find_wheel`], but prefers a saved `wheel.ini` profile at
/// `wheel_file` (falling back to [`HubPaths::shared_wheel_file`]) when
/// present and matching the connected wheel's `(vid, pid)`.
pub fn find_wheel_with_profile(wheel_file: Option<&Path>) -> Option<WheelInfo> {
    let saved_cfgs: Vec<(WheelProfile<NoButtons>, String)> =
        load_saved_profiles(wheel_file, Some(&HubPaths::shared_wheel_file()));
    let sdl = Sdl::init(&[]).ok()?;
    let mut devices = Devices::new(&sdl, HapticPolicy::default());
    for _ in 0..5 {
        devices.pump();
        std::thread::sleep(Duration::from_millis(60));
    }
    let list = devices.list();
    let idx = pick_wheel_index(list, saved_cfgs.first().map(|(p, _)| &p.wheel))?;
    let d = &list[idx];
    let (profile, buttons) = resolve_wheel_profile(&d.id, &d.initial, &d.state, None, &saved_cfgs);
    Some(WheelInfo::of_with_buttons(d, &profile, buttons))
}

fn load_saved_profile<B: Control>(path: &Path) -> Option<(WheelProfile<B>, String)> {
    let text = std::fs::read_to_string(path).ok()?;
    let profile = WheelProfile::<B>::from_cfg(&text)?;
    Some((profile, text))
}

/// Loads saved `wheel.ini` profiles in priority order: per-launcher first,
/// then the shared profile across all `rea` launchers.
fn load_saved_profiles<B: Control>(
    primary: Option<&Path>,
    shared: Option<&Path>,
) -> Vec<(WheelProfile<B>, String)> {
    let mut out = Vec::new();
    for path in [primary, shared].into_iter().flatten() {
        if let Some(loaded) = load_saved_profile(path) {
            out.push(loaded);
        }
    }
    out
}

/// Picks the best wheel in `list` via [`pick_wheel`] (preferring the haptic
/// HID collection on multi-collection wheels like Fanatec CSL DD on Windows).
fn pick_wheel_index(list: &[Device], saved: Option<&DeviceId>) -> Option<usize> {
    let wheels: Vec<(usize, WheelCandidate<'_>)> = list
        .iter()
        .enumerate()
        .filter(|(_, d)| d.kind == Kind::Wheel)
        .map(|(i, d)| {
            (
                i,
                WheelCandidate {
                    vid: d.id.vid,
                    pid: d.id.pid,
                    path: &d.path,
                    haptic: d.haptic,
                },
            )
        })
        .collect();
    let candidates: Vec<WheelCandidate<'_>> = wheels.iter().map(|(_, c)| *c).collect();
    pick_wheel(&candidates, saved, "").map(|w| wheels[w].0)
}

/// Picks the axis sample (`state` after pumping vs `initial` at device open)
/// that actually carries resting pedal values (Windows DirectInput often
/// reports zeros at open before the first poll).
fn best_pedal_sample<'a>(initial: &'a DeviceState, state: &'a DeviceState) -> &'a DeviceState {
    let (sg, sb) = guess_pedals(state);
    if sg.is_some() || sb.is_some() {
        return state;
    }
    let (ig, ib) = guess_pedals(initial);
    if ig.is_some() || ib.is_some() {
        return initial;
    }
    state
}

/// Fills any missing gas or brake pedal on `profile` from resting axes
/// beyond +/-24000 in `sample`, skipping `profile.steer_axis` and any wheel
/// axis already bound to the other pedal. Returns true if either pedal was
/// populated.
fn fill_missing_pedals<B: Control>(profile: &mut WheelProfile<B>, sample: &DeviceState) -> bool {
    if profile.gas.is_some() && profile.brake.is_some() {
        return false;
    }
    let steer_axis = profile.steer_axis;
    let existing = [profile.gas, profile.brake];
    let used_wheel_axis = |axis: usize| {
        existing
            .into_iter()
            .flatten()
            .any(|(src, p)| src == Source::Wheel && p.axis == axis)
    };
    let mut candidates = sample
        .axes
        .iter()
        .enumerate()
        .filter(|&(axis, v)| {
            axis != steer_axis && !used_wheel_axis(axis) && v.unsigned_abs() > 24_000
        })
        .map(|(axis, &v)| PedalAxis {
            axis,
            rest: if v > 0 { 32_767 } else { -32_768 },
            peak: if v > 0 { -32_768 } else { 32_767 },
        });
    let mut changed = false;
    if profile.gas.is_none()
        && let Some(gas) = candidates.next()
    {
        profile.gas = Some((Source::Wheel, gas));
        changed = true;
    }
    if profile.brake.is_none()
        && let Some(brake) = candidates.next()
    {
        profile.brake = Some((Source::Wheel, brake));
        changed = true;
    }
    changed
}

/// Builds the wheel profile and button table for `id`: prefers the first
/// matching saved `wheel.ini` (per-launcher, then shared), keeping its
/// calibrated steer/gas/brake axes and any `btn_*` overrides, falling back
/// to guessing from the live/initial state.
fn resolve_wheel_profile<B: Control>(
    id: &DeviceId,
    initial: &DeviceState,
    state: &DeviceState,
    paddles: Option<(B, B)>,
    saved: &[(WheelProfile<B>, String)],
) -> (WheelProfile<B>, WheelButtons) {
    if let Some((saved_profile, saved_text)) = saved
        .iter()
        .find(|(p, _)| p.wheel.vid == id.vid && p.wheel.pid == id.pid)
    {
        let mut profile = saved_profile.clone();
        profile.wheel = id.clone();
        fill_missing_pedals(&mut profile, best_pedal_sample(initial, state));
        let buttons = WheelButtons::from_cfg(id.vid, id.pid, saved_text);
        return (profile, buttons);
    }
    let sample = best_pedal_sample(initial, state);
    let profile = WheelProfile::guess(id.clone(), sample, paddles);
    let buttons = WheelButtons::for_device(id.vid, id.pid);
    (profile, buttons)
}

/// How often [`Feeding`] refreshes the running session's focus snapshot.
const FOCUS_POLL: Duration = Duration::from_millis(50);

/// A run fed by the input thread (a [`supervise::Feed`]): the game's input
/// goes to the thread, its force feedback lines and focus state too.
pub struct Feeding {
    tx: Sender<Command>,
    wire: Option<Box<dyn Wire>>,
    tuning: Tuning,
    last_focus: Option<Instant>,
}

impl Feeding {
    pub fn new(tx: Sender<Command>, wire: Box<dyn Wire>, tuning: Tuning) -> Feeding {
        Feeding {
            tx,
            wire: Some(wire),
            tuning,
            last_focus: None,
        }
    }
}

impl supervise::Feed for Feeding {
    fn attach(&mut self, sink: Option<Box<dyn Write + Send>>) {
        if let (Some(sink), Some(wire)) = (sink, self.wire.take()) {
            let tuning = self.tuning;
            let _ = self.tx.send(Command::Attach { sink, wire, tuning });
        }
    }

    fn outputs(&mut self) -> Option<Outputs> {
        let tx = self.tx.clone();
        Some(Box::new(move |line| {
            let ffb = Out::parse(line).is_some();
            if ffb {
                let _ = tx.send(Command::Output(line.to_string()));
            }
            ffb
        }))
    }

    fn tick_group(&mut self, _ran: Duration, group: &crate::group::Group) {
        let now = Instant::now();
        if self
            .last_focus
            .is_none_or(|at| now.saturating_duration_since(at) >= FOCUS_POLL)
        {
            self.last_focus = Some(now);
            let _ = self.tx.send(Command::SessionFocus(SessionFocus::of(group)));
        }
    }

    fn detach(&mut self) {
        self.last_focus = None;
        let _ = self.tx.send(Command::Detach);
    }
}

/// A run fed by a [`Script`] (headless tests): its line on every change
/// and every 200 ms, the wire's quit line at the end. The game's force
/// feedback lines are dropped.
pub struct Scripted {
    wire: Option<Box<dyn Wire>>,
    script: Script,
    fed: Option<Fed>,
    at: Duration,
}

impl Scripted {
    pub fn new(wire: Box<dyn Wire>, script: Script) -> Scripted {
        Scripted {
            wire: Some(wire),
            script,
            fed: None,
            at: Duration::ZERO,
        }
    }
}

impl supervise::Feed for Scripted {
    fn attach(&mut self, sink: Option<Box<dyn Write + Send>>) {
        if let (Some(sink), Some(wire)) = (sink, self.wire.take()) {
            self.fed = Some(Fed::new(sink, wire, Tuning::silent()));
        }
    }

    fn outputs(&mut self) -> Option<Outputs> {
        Some(Box::new(|line| Out::parse(line).is_some()))
    }

    fn tick(&mut self, ran: Duration) {
        let (controls, pitch) = self.script.at(ran.as_secs_f64());
        let frame = Frame {
            controls,
            pitch,
            dpad: 0,
            dt: (ran - self.at).as_secs_f32(),
        };
        self.at = ran;
        if self
            .fed
            .as_mut()
            .is_some_and(|f| f.send(&frame, SCRIPT_REFRESH).is_err())
        {
            self.fed = None;
        }
    }

    fn detach(&mut self) {
        if let Some(mut f) = self.fed.take()
            && let Some(quit) = f.wire.quit()
        {
            let _ = writeln!(f.sink, "{quit}").and_then(|_| f.sink.flush());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dead_zone_converts_to_raw_units() {
        assert_eq!(stick_deadzone(0.0), 0);
        assert_eq!(stick_deadzone(0.05), 1638);
        assert_eq!(stick_deadzone(0.9), 9830);
    }

    #[test]
    fn a_stick_axis_has_a_dead_zone_and_full_travel() {
        assert_eq!(stick_axis(1000, 1638), 0.0);
        assert_eq!(stick_axis(32767, 1638), 1.0);
        assert_eq!(stick_axis(-32768, 1638), -1.0);
        assert!(stick_axis(17000, 1638) > 0.4);
    }

    #[test]
    fn best_pedal_sample_prefers_live_state_over_all_zero_initial() {
        let initial = DeviceState {
            axes: vec![0; 8],
            buttons: vec![false; 108],
        };
        let state = DeviceState {
            axes: vec![0, 32767, 0, 0, 32767, 0, 0, 0],
            buttons: vec![false; 108],
        };
        let chosen = best_pedal_sample(&initial, &state);
        let (gas, brake) = guess_pedals(chosen);
        assert_eq!(gas.map(|p| p.axis), Some(1));
        assert_eq!(brake.map(|p| p.axis), Some(4));
    }

    /// rea-teknoparrot-sega-series#6: a direct-drive base gets half the
    /// game's force feedback unless the player set a strength.
    #[test]
    fn a_direct_drive_base_starts_at_half_the_games_force() {
        let auto = Tuning::default();
        assert_eq!(auto.gain_for(0x0eb7, 0x0020), 0.5, "CSL DD");
        assert_eq!(auto.gain_for(0x046d, 0xc24f), 1.0, "G29");
        let chosen = Tuning {
            ffb_gain: 1.5,
            direct_drive_gain: None,
            ..Tuning::default()
        };
        assert_eq!(chosen.gain_for(0x0eb7, 0x0020), 1.5);
        assert_eq!(Tuning::silent().gain_for(0x0eb7, 0x0020), 0.0);
    }

    /// rea-teknoparrot-sega-series#6: the game's forces are slew-limited
    /// over a damper and friction floor once it sends any, the direct-drive
    /// floor on a direct-drive base; nothing is added before.
    #[test]
    fn the_games_forces_are_shaped_once_it_sends_some() {
        struct Plain;
        impl Wire for Plain {
            fn encode(&mut self, _: &Frame) -> String {
                String::new()
            }
        }
        let frame = Frame {
            dt: 0.004,
            ..Frame::default()
        };
        let fed = || Fed::new(Box::new(io::sink()), Box::new(Plain), Tuning::default());
        let (dd, g29) = ((0x0eb7, 0x0020), (0x046d, 0xc24f));

        let mut quiet = fed();
        quiet.output("ffb: hello from the loader's log");
        assert_eq!(quiet.force(&frame, dd.0, dd.1), FfbOutput::default());

        let mut f = fed();
        f.output("out 0 1 10000");
        assert_eq!(
            f.force(&frame, dd.0, dd.1),
            FfbOutput {
                constant: 16.0 * 0.004 * 0.5,
                damper: 0.35 * 0.5,
                friction: 0.04 * 0.5,
                rumble: 0.0,
            }
        );

        // Moving the wheel right (+steer velocity) on a direct-drive base
        // subtracts 250 Hz software velocity damping directly from constant
        // force so the base settles even when SDL_HAPTIC_DAMPER is ignored.
        let moving = Frame {
            controls: Controls {
                steer: 0.08,
                ..Controls::default()
            },
            dt: 0.004,
            ..Frame::default()
        };
        let damped = f.force(&moving, dd.0, dd.1);
        assert!(
            damped.constant < (16.0 * 0.004 * 2.0) * 0.5 - 0.1,
            "velocity damping opposed positive steering motion: {}",
            damped.constant
        );
        let mut f = fed();
        f.output("out 0 1 -10000");
        assert_eq!(
            f.force(&frame, g29.0, g29.1),
            FfbOutput {
                constant: -16.0 * 0.004,
                damper: 0.05,
                friction: 0.04,
                rumble: 0.0,
            }
        );
        let raw = Tuning {
            shaping: Shaping::NONE,
            ..Tuning::default()
        };
        let mut f = Fed::new(Box::new(io::sink()), Box::new(Plain), raw);
        f.output("out 0 1 -10000");
        assert_eq!(f.force(&frame, g29.0, g29.1).constant, -1.0, "as before");
        assert_eq!(
            Tuning::default().shaping_for(dd.0, dd.1),
            Shaping::DIRECT_DRIVE
        );
        assert_eq!(Tuning::default().shaping_for(g29.0, g29.1), Shaping::GEARED);

        let inverted = Tuning {
            ffb_invert: true,
            ..Tuning::default()
        };
        let mut f_inv = Fed::new(Box::new(io::sink()), Box::new(Plain), inverted);
        f_inv.output("out 0 1 -10000");
        f_inv.output("out 0 3 5000");
        let out_inv = f_inv.force(&frame, g29.0, g29.1);
        assert_eq!(out_inv.constant, 16.0 * 0.004, "constant force flipped");
        assert_eq!(out_inv.damper, 0.05, "damper stays unsigned");
        assert_eq!(out_inv.friction, 0.04, "friction stays unsigned");
        assert_eq!(out_inv.rumble, 0.5, "rumble stays unsigned");
    }

    /// What reached the devices, in order.
    #[derive(Debug, Default)]
    struct Recorder(Vec<String>);

    impl Actuators for Recorder {
        fn force_feedback(&mut self, index: usize, out: &FfbOutput) {
            self.0.push(format!(
                "ffb {index} {:.3} {:.2} {:.2} {:.2}",
                out.constant, out.damper, out.friction, out.rumble
            ));
        }
        fn release_force_feedback(&mut self) {
            self.0.push("release".into());
        }
        fn rumble(&mut self, index: usize, strength: f32) {
            self.0.push(format!("rumble {index} {strength:.2}"));
        }
    }

    /// rea-launcher-sdk#7: Initial D THE ARCADE's vibration on an XInput
    /// pad. The game's `out 0 3 …` line reaches the pad driving as rumble
    /// at the player's strength; the wheel's force feedback is let go and
    /// never opened on the pad.
    #[test]
    fn a_pad_driving_rumbles_with_the_games_vibration() {
        struct Plain;
        impl Wire for Plain {
            fn encode(&mut self, _: &Frame) -> String {
                String::new()
            }
        }
        let frame = Frame {
            dt: 0.004,
            ..Frame::default()
        };
        let xbox = (0x045e, 0x028e);
        let tuning = Tuning {
            ffb_gain: 0.5,
            ..Tuning::default()
        };
        let mut f = Fed::new(Box::new(io::sink()), Box::new(Plain), tuning);
        f.output("out 0 3 8000");
        let out = f.force(&frame, xbox.0, xbox.1);
        let mut devices = Recorder::default();
        let mut feedback = Feedback::default();
        feedback.play(&mut devices, 1, Kind::Pad, &out);
        f.output("out 0 3 0");
        let out = f.force(&frame, xbox.0, xbox.1);
        feedback.play(&mut devices, 1, Kind::Pad, &out);
        assert_eq!(
            devices.0,
            ["release", "rumble 1 0.40", "release", "rumble 1 0.00"]
        );
        assert!(
            !devices.0.iter().any(|c| c.starts_with("ffb")),
            "no haptic opened on a pad"
        );
    }

    /// A wheel keeps the v0.14.0 path: the shaped force goes to its force
    /// feedback as it was, and a pad that was rumbling is stopped when the
    /// wheel takes over and when the game ends.
    #[test]
    fn a_wheel_driving_keeps_its_shaped_force_feedback_and_stops_the_pad() {
        let mut devices = Recorder::default();
        let mut feedback = Feedback::default();
        feedback.play(
            &mut devices,
            2,
            Kind::Pad,
            &FfbOutput {
                rumble: 1.0,
                ..FfbOutput::default()
            },
        );
        let shaped = FfbOutput {
            constant: -0.064,
            damper: 0.05,
            friction: 0.04,
            rumble: 0.5,
        };
        feedback.play(&mut devices, 0, Kind::Wheel, &shaped);
        feedback.play(&mut devices, 0, Kind::Wheel, &shaped);
        feedback.play(&mut devices, 3, Kind::Other, &shaped);
        feedback.stop(&mut devices);
        feedback.stop(&mut devices);
        assert_eq!(
            devices.0,
            [
                "release",
                "rumble 2 1.00",
                "rumble 2 0.00",
                "ffb 0 -0.064 0.05 0.04 0.50",
                "ffb 0 -0.064 0.05 0.04 0.50",
                "ffb 3 -0.064 0.05 0.04 0.50",
                "release",
                "release",
            ]
        );

        // a second pad taking over stops the first one's motors
        let mut devices = Recorder::default();
        let mut feedback = Feedback::default();
        let buzz = FfbOutput {
            rumble: 0.25,
            ..FfbOutput::default()
        };
        feedback.play(&mut devices, 1, Kind::Pad, &buzz);
        feedback.play(&mut devices, 4, Kind::Pad, &buzz);
        feedback.stop(&mut devices);
        assert_eq!(
            devices.0,
            [
                "release",
                "rumble 1 0.25",
                "rumble 1 0.00",
                "release",
                "rumble 4 0.25",
                "release",
                "rumble 4 0.00",
            ]
        );
    }

    /// A CSL DD with the pedals in the base, as the hubs hand it to an
    /// emulator that opens it itself (rea-teknoparrot-sega-series#7, #8).
    #[test]
    fn a_wheel_info_becomes_the_emulators_wheel_with_its_calibration() {
        let gas = PedalAxis {
            axis: 1,
            rest: 32_767,
            peak: -21_488,
        };
        let info = WheelInfo {
            name: "FANATEC Wheel".into(),
            guid: "03001464b70e00002000000000000000".into(),
            path: "/dev/input/event7".into(),
            vid: 0x0eb7,
            pid: 0x0020,
            steer_axis: 0,
            gas: Some(gas),
            brake: None,
            buttons: WheelButtons::FANATEC,
        };
        let w = info.emu(None);
        assert_eq!((w.gas, w.start, w.coin), (Some(gas), Some(9), Some(8)));
        assert_eq!(
            (w.gear_up, w.gear_down),
            (Some(0), Some(1)),
            "the known paddles"
        );
        assert_eq!(info.emu(Some((5, 4))).gear_up, Some(5));
        assert_eq!(
            w.xemu_identity(),
            format!("{}#/dev/input/event7", info.guid)
        );
    }

    #[test]
    fn resolve_wheel_profile_prefers_saved_wheel_ini_even_when_axes_are_zero() {
        let ini = "\
wheel_name=FANATEC Wheel
wheel_vid=0eb7
wheel_pid=0020
wheel_guid=03001464b70e00002000000000000000
steer_axis=0
rotation=1080
gas_device=wheel
gas_axis=1
gas_rest=32767
gas_peak=-21488
brake_device=wheel
brake_axis=4
brake_rest=32767
brake_peak=-32768
btn_start=wheel:9
btn_exit=wheel:8
";
        let saved = (
            WheelProfile::<NoButtons>::from_cfg(ini).unwrap(),
            ini.to_string(),
        );
        let id = DeviceId {
            name: "FANATEC Wheel".into(),
            vid: 0x0eb7,
            pid: 0x0020,
            guid: "03001464b70e00002000000000000000".into(),
        };
        let zeros = DeviceState {
            axes: vec![0; 8],
            buttons: vec![false; 108],
        };
        let (profile, buttons) = resolve_wheel_profile(&id, &zeros, &zeros, None, &[saved]);
        assert_eq!(
            profile.gas,
            Some((
                Source::Wheel,
                PedalAxis {
                    axis: 1,
                    rest: 32767,
                    peak: -21488,
                }
            ))
        );
        assert_eq!(
            profile.brake,
            Some((
                Source::Wheel,
                PedalAxis {
                    axis: 4,
                    rest: 32767,
                    peak: -32768,
                }
            ))
        );
        assert_eq!(buttons.start, 9);
        assert_eq!(buttons.back, 8);
    }

    #[test]
    fn fill_missing_pedals_recovers_staggered_axes_and_partial_saved_profiles() {
        let g29 = DeviceId {
            name: "Logitech G29 Driving Force Racing Wheel".into(),
            vid: 0x046d,
            pid: 0xc24f,
            guid: "030000006d0400004fc2000000000000".into(),
        };
        let zeros = DeviceState {
            axes: vec![0, 0, 0, 0],
            buttons: vec![false; 25],
        };
        let mut profile = WheelProfile::<NoButtons>::guess(g29.clone(), &zeros, None);
        assert_eq!((profile.gas, profile.brake), (None, None));

        // DirectInput reports gas resting first, brake on a later poll.
        let gas_only = DeviceState {
            axes: vec![0, 32_767, 0, 0],
            buttons: vec![false; 25],
        };
        assert!(fill_missing_pedals(&mut profile, &gas_only));
        assert_eq!(
            profile.gas,
            Some((
                Source::Wheel,
                PedalAxis {
                    axis: 1,
                    rest: 32_767,
                    peak: -32_768,
                }
            ))
        );
        assert_eq!(profile.brake, None);

        let gas_and_brake = DeviceState {
            axes: vec![0, 32_767, 32_767, 32_767],
            buttons: vec![false; 25],
        };
        assert!(fill_missing_pedals(&mut profile, &gas_and_brake));
        assert_eq!(profile.gas.map(|(_, p)| p.axis), Some(1));
        assert_eq!(
            profile.brake,
            Some((
                Source::Wheel,
                PedalAxis {
                    axis: 2,
                    rest: 32_767,
                    peak: -32_768,
                }
            ))
        );
        assert!(!fill_missing_pedals(&mut profile, &gas_and_brake));

        // A saved wheel.ini with a custom steer axis and only gas saved fills
        // brake from the remaining resting axis without touching steer or gas.
        let ini = "\
wheel_name=Logitech G29
wheel_vid=046d
wheel_pid=c24f
steer_axis=1
gas_device=wheel
gas_axis=3
gas_rest=32767
gas_peak=-32768
";
        let saved = (
            WheelProfile::<NoButtons>::from_cfg(ini).unwrap(),
            ini.to_string(),
        );
        let live = DeviceState {
            axes: vec![32_767, 0, 32_767, 32_767],
            buttons: vec![false; 25],
        };
        let (resolved, _) = resolve_wheel_profile(&g29, &zeros, &live, None, &[saved]);
        assert_eq!(resolved.steer_axis, 1);
        assert_eq!(resolved.gas.map(|(_, p)| p.axis), Some(3));
        assert_eq!(resolved.brake.map(|(_, p)| p.axis), Some(0));
    }
}
