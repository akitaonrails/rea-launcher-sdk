//! The pad layout a hub launcher's Controls page lists, and the player's
//! changes to it, saved in the data folder's `controls.cfg`
//! ([`super::HubPaths::controls_file`]) as `pad_<action> = <inputs>`
//! lines ([`PadMap::to_cfg`]).
//!
//! The rows: steering first (the left stick or the d-pad, fixed), then gas,
//! brake and every button the launcher's default layout binds, in that
//! order. The rows stay the same when the player moves a binding, so a
//! button whose input went to another row shows "-" and can be bound again.

use std::fs;
use std::io;
use std::path::Path;

use crate::fsx;
use crate::wheel::wizard::{self, Step, Wizard};
use crate::wheel::{Action, Control, DeviceId, DeviceState, PadInput, PadMap, WheelProfile};

/// The steering row's words: what steers is fixed.
pub const STEER: (&str, &str) = ("Steer", "Left stick");

/// A launcher's pad layout with the player's changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bindings<B: Control> {
    defaults: PadMap<B>,
    map: PadMap<B>,
    /// The actions of rows 1…, in order.
    actions: Vec<Action<B>>,
}

impl<B: Control> Bindings<B> {
    /// The layout `defaults`, unchanged, plus any `unbound` buttons that have
    /// no default pad input (such as cabinet `Test` and `Service`) so players
    /// can still bind them to a wheel, button box or spare pad input.
    pub fn with_unbound(defaults: PadMap<B>, unbound: &[B]) -> Self {
        let actions = [Action::Accelerate, Action::Brake]
            .into_iter()
            .chain(B::ALL.iter().copied().filter_map(|b| {
                let a = Action::Press(b);
                (defaults.inputs(a).next().is_some() || unbound.contains(&b)).then_some(a)
            }))
            .collect();
        Bindings {
            map: defaults.clone(),
            defaults,
            actions,
        }
    }

    /// The layout `defaults`, unchanged.
    pub fn new(defaults: PadMap<B>) -> Self {
        Self::with_unbound(defaults, &[])
    }

    /// `defaults` (plus `unbound` buttons) with the changes saved in `text`
    /// (`controls.cfg`).
    pub fn from_cfg_with_unbound(text: &str, defaults: PadMap<B>, unbound: &[B]) -> Self {
        let mut b = Self::with_unbound(defaults, unbound);
        b.map = PadMap::from_cfg(text, &b.defaults);
        b
    }

    /// `defaults` with the changes saved in `text` (`controls.cfg`).
    pub fn from_cfg(text: &str, defaults: PadMap<B>) -> Self {
        Self::from_cfg_with_unbound(text, defaults, &[])
    }

    /// `defaults` (plus `unbound` buttons) with the changes saved in `file`;
    /// a missing file is no change.
    pub fn load_with_unbound(file: &Path, defaults: PadMap<B>, unbound: &[B]) -> io::Result<Self> {
        match fs::read_to_string(file) {
            Ok(text) => Ok(Self::from_cfg_with_unbound(&text, defaults, unbound)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                Ok(Self::with_unbound(defaults, unbound))
            }
            Err(e) => Err(e),
        }
    }

    /// `defaults` with the changes saved in `file`; a missing file is no
    /// change.
    pub fn load(file: &Path, defaults: PadMap<B>) -> io::Result<Self> {
        Self::load_with_unbound(file, defaults, &[])
    }

    /// Writes the layout into `file`, keeping its other lines.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let existing = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        fsx::write_atomic(file, self.to_cfg(&existing))
    }

    /// The layout written into a settings file's text, every other line
    /// kept ([`PadMap::to_cfg`]).
    pub fn to_cfg(&self, existing: &str) -> String {
        self.map.to_cfg(existing)
    }

    /// What the input thread reads the pad with.
    pub fn map(&self) -> &PadMap<B> {
        &self.map
    }

    /// The Controls page's rows, `(what, inputs)`: steering, then
    /// [`Self::rebindable`]'s.
    pub fn layout(&self) -> Vec<(String, String)> {
        std::iter::once((STEER.0.to_string(), STEER.1.to_string()))
            .chain(
                self.actions
                    .iter()
                    .map(|&a| (label(a).to_string(), self.map.describe(a))),
            )
            .collect()
    }

    /// The rows of [`Self::layout`] the player can change: all but
    /// steering.
    pub fn rebindable(&self) -> Vec<usize> {
        (1..=self.actions.len()).collect()
    }

    /// The action of layout row `row` (`None` for row 0, steering, or an
    /// out-of-range row).
    pub fn action(&self, row: usize) -> Option<Action<B>> {
        self.actions.get(row.checked_sub(1)?).copied()
    }

    /// The Controls page's rows for a connected `profile`, `(what, inputs)`:
    /// steering (`"AXIS 1"`), then [`Self::actions`] (`"AXIS 2"`,
    /// `"BUTTON 14"`, `"AUX BUTTON 5"`, `"-"`).
    pub fn wheel_layout(&self, profile: &WheelProfile<B>) -> Vec<(String, String)> {
        std::iter::once((
            STEER.0.to_string(),
            format!("AXIS {}", profile.steer_axis + 1),
        ))
        .chain(
            self.actions
                .iter()
                .map(|&a| (label(a).to_string(), profile.describe(a))),
        )
        .collect()
    }

    /// The rows of [`Self::wheel_layout`] the player can remap on a wheel:
    /// steering (row 0) and every action row (`0..=actions.len()`).
    pub fn wheel_rebindable(&self) -> Vec<usize> {
        (0..=self.actions.len()).collect()
    }

    /// Binds layout row `row` to `input` alone (the input leaves any other
    /// row); what the page says. `None` for a row that can't change.
    pub fn rebind(&mut self, row: usize, input: PadInput) -> Option<String> {
        let action = *self.actions.get(row.checked_sub(1)?)?;
        let had: Vec<Action<B>> = self
            .actions
            .iter()
            .copied()
            .filter(|&a| a != action && self.map.inputs(a).any(|i| i == input))
            .collect();
        self.map.assign(action, input);
        let mut said = format!("{}: {}", label(action), input.label());
        // a row that kept another input of its own isn't worth a word
        for a in had
            .into_iter()
            .filter(|&a| self.map.inputs(a).next().is_none())
        {
            said.push_str(&format!(" ({} has none now)", label(a)));
        }
        Some(said)
    }

    /// Back to the launcher's layout.
    pub fn reset(&mut self) {
        self.map = self.defaults.clone();
    }

    /// [`Self::rebind`], then [`Self::save`] into `file`: what the page
    /// says, or why it can't. The layout in memory changes even when the
    /// file can't be written (the input thread can use it until the
    /// launcher closes).
    pub fn rebind_saved(
        &mut self,
        row: usize,
        input: PadInput,
        file: &Path,
    ) -> Result<String, String> {
        let said = self
            .rebind(row, input)
            .ok_or_else(|| "That row can't be changed.".to_string())?;
        self.saved(said, file)
    }

    /// [`Self::reset`], then [`Self::save`] into `file`, as
    /// [`Self::rebind_saved`].
    pub fn reset_saved(&mut self, file: &Path) -> Result<String, String> {
        self.reset();
        self.saved("Back to the launcher's pad layout".into(), file)
    }

    fn saved(&self, said: String, file: &Path) -> Result<String, String> {
        match self.save(file) {
            Ok(()) => Ok(format!("{said}. Saved.")),
            Err(e) => Err(format!(
                "{said}, until the launcher closes: {} can't be written ({e})",
                file.display()
            )),
        }
    }

    /// Whether the layout differs from the launcher's.
    pub fn changed(&self) -> bool {
        self.map != self.defaults
    }
}

/// What one frame of [`WheelRebind::tick`] reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WheelRebindStep {
    /// Waiting for an axis sweep or button press (`prompt` is the full line
    /// shown under the layout).
    Waiting(String),
    /// Captured and written to `wheel.ini` (`Ok(msg)`), or applied in memory
    /// when `wheel.ini` could not be written (`Err(msg)`).
    Saved(Result<String, String>),
    /// Timed out without input.
    TimedOut,
    /// The wheel disconnected while waiting.
    Disconnected,
}

/// One in-progress single-row wheel remap on a hub's Controls page.
///
/// Device order is pinned when [`Self::start`] runs (`devices[0]` is the
/// wheel, `devices[1..]` up to three auxiliary pedal/shifter/button-box
/// devices), so hot-plugging mid-capture never shifts indices.
#[derive(Debug, Clone)]
pub struct WheelRebind<B: Control> {
    wizard: Wizard<B>,
    devices: Vec<DeviceId>,
    row: usize,
    what: String,
}

const WHEEL_HEADER: &str = "wheel.ini - written by the launcher";

impl<B: Control> WheelRebind<B> {
    /// Starts remapping layout row `row` (`0` = steering, `1..` =
    /// [`Bindings::action`]) against `profile` and `live_devices`
    /// (`live_devices[0]` must be the connected wheel).
    pub fn start(
        bindings: &Bindings<B>,
        row: usize,
        profile: &WheelProfile<B>,
        live_devices: &[(DeviceId, DeviceState)],
    ) -> Option<(Self, String)> {
        let (wheel_id, _) = live_devices.first()?;
        if (wheel_id.vid, wheel_id.pid) != (profile.wheel.vid, profile.wheel.pid) {
            return None;
        }
        let (step, what) = if row == 0 {
            (Step::Steering, STEER.0.to_string())
        } else {
            let action = bindings.action(row)?;
            let step = match action {
                Action::Accelerate => Step::Accelerator,
                Action::Brake => Step::Brake,
                Action::Press(b) => Step::Button(b),
            };
            (step, label(action).to_string())
        };
        let devices: Vec<DeviceId> = live_devices
            .iter()
            .take(4)
            .map(|(id, _)| id.clone())
            .collect();
        let prompt = waiting_prompt(step, &what, step_timeout_secs(step));
        Some((
            Self {
                wizard: Wizard::single(step, profile.steer_axis),
                devices,
                row,
                what,
            },
            prompt,
        ))
    }

    /// Advances the remap at `now_ms`. On capture, updates `profile` in place
    /// and writes `wheel_file` atomically (preserving comments and unrelated
    /// keys).
    pub fn tick(
        &mut self,
        now_ms: u64,
        bindings: &Bindings<B>,
        profile: &mut WheelProfile<B>,
        live_devices: &[(DeviceId, DeviceState)],
        wheel_file: &Path,
    ) -> WheelRebindStep {
        let Some((wheel_id, wheel_state)) = live_devices.first() else {
            return WheelRebindStep::Disconnected;
        };
        if (wheel_id.vid, wheel_id.pid) != (self.devices[0].vid, self.devices[0].pid) {
            return WheelRebindStep::Disconnected;
        }
        let mut states = Vec::with_capacity(self.devices.len());
        states.push(wheel_state.clone());
        for wanted in &self.devices[1..] {
            let found = live_devices[1..]
                .iter()
                .find(|(id, _)| {
                    (id.vid, id.pid) == (wanted.vid, wanted.pid)
                        && id.guid.eq_ignore_ascii_case(&wanted.guid)
                })
                .or_else(|| {
                    live_devices[1..]
                        .iter()
                        .find(|(id, _)| (id.vid, id.pid) == (wanted.vid, wanted.pid))
                })
                .map(|(_, st)| st.clone())
                .unwrap_or_default();
            states.push(found);
        }
        match self.wizard.tick(now_ms, &states) {
            wizard::Status::WarmingUp => {
                let step = self.wizard.current().unwrap_or(Step::Steering);
                WheelRebindStep::Waiting(waiting_prompt(step, &self.what, step_timeout_secs(step)))
            }
            wizard::Status::Waiting {
                step, remaining_ms, ..
            } => WheelRebindStep::Waiting(waiting_prompt(
                step,
                &self.what,
                remaining_ms.div_ceil(1000),
            )),
            wizard::Status::Pressing { step, travel, .. } => {
                let pct = (travel * 100.0).round() as u32;
                let prompt = match step {
                    Step::Steering => {
                        format!("Return the wheel to centre ({pct}%). Esc: keep it as it is.")
                    }
                    _ => format!(
                        "Let go of {} ({pct}%). Esc: keep it as it is.",
                        self.what.to_ascii_lowercase()
                    ),
                };
                WheelRebindStep::Waiting(prompt)
            }
            wizard::Status::Done(captures) => {
                if !captures.skipped.is_empty() {
                    return WheelRebindStep::TimedOut;
                }
                let before = bindings.wheel_layout(profile);
                profile.apply(&captures, &self.devices);
                let after = bindings.wheel_layout(profile);
                let assigned = after.get(self.row).map_or("-", |(_, v)| v.as_str());
                let mut said = format!("{}: {assigned}", self.what);
                for (i, ((name, old), (_, new))) in before.iter().zip(&after).enumerate() {
                    if i != self.row && old != "-" && new == "-" {
                        said.push_str(&format!(" ({name} has none now)"));
                    }
                }
                WheelRebindStep::Saved(save_wheel_profile(profile, said, wheel_file))
            }
        }
    }
}

/// Removes the per-launcher `wheel.ini` at `wheel_file` so the wheel returns
/// to its default layout.
pub fn reset_wheel_file(wheel_file: &Path) -> Result<String, String> {
    match fs::remove_file(wheel_file) {
        Ok(()) => Ok("Back to the default wheel layout. Saved.".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Ok("Back to the default wheel layout. Saved.".into())
        }
        Err(e) => Err(format!(
            "Back to the default wheel layout, until the launcher closes: {} can't be removed ({e})",
            wheel_file.display()
        )),
    }
}

fn step_timeout_secs<B>(step: Step<B>) -> u64 {
    match step {
        Step::Steering | Step::Accelerator | Step::Brake => wizard::AXIS_TIMEOUT_MS / 1000,
        Step::Button(_) => wizard::BUTTON_TIMEOUT_MS / 1000,
    }
}

fn waiting_prompt<B>(step: Step<B>, what: &str, secs: u64) -> String {
    match step {
        Step::Steering => format!(
            "Turn the wheel left or right, then return to centre ({secs} s). Esc: keep it as it is."
        ),
        Step::Accelerator | Step::Brake => format!(
            "Press {} all the way down, then let go ({secs} s). Esc: keep it as it is.",
            what.to_ascii_lowercase()
        ),
        Step::Button(_) => {
            format!("Press the wheel button for {what} ({secs} s). Esc: keep it as it is.")
        }
    }
}

fn save_wheel_profile<B: Control>(
    profile: &WheelProfile<B>,
    said: String,
    file: &Path,
) -> Result<String, String> {
    let write = (|| -> io::Result<()> {
        let existing = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        fsx::write_atomic(file, profile.to_cfg(&existing, WHEEL_HEADER))
    })();
    match write {
        Ok(()) => Ok(format!("{said}. Saved.")),
        Err(e) => Err(format!(
            "{said}, until the launcher closes: {} can't be written ({e})",
            file.display()
        )),
    }
}

fn label<B: Control>(a: Action<B>) -> &'static str {
    match a {
        Action::Accelerate => "Gas",
        Action::Brake => "Brake",
        Action::Press(b) => b.label(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wheel::test_controls::Button;

    fn defaults() -> PadMap<Button> {
        PadMap::with(&[
            (Action::Accelerate, &[PadInput::RightTrigger]),
            (Action::Brake, &[PadInput::LeftTrigger]),
            (Action::Press(Button::ALL[0]), &[PadInput::A]),
        ])
    }

    #[test]
    fn the_rows_are_steering_then_the_bound_actions() {
        let b = Bindings::new(defaults());
        let rows = b.layout();
        assert_eq!(rows[0], ("Steer".into(), "Left stick".into()));
        assert_eq!(rows[1], ("Gas".into(), "RT".into()));
        assert_eq!(rows[2], ("Brake".into(), "LT".into()));
        assert_eq!(rows[3], (Button::ALL[0].label().into(), "A".into()));
        assert_eq!(rows.len(), 4, "unbound buttons are not listed");
        assert_eq!(b.rebindable(), [1, 2, 3]);
    }

    #[test]
    fn a_rebind_moves_the_input_and_keeps_the_rows() {
        let mut b = Bindings::new(defaults());
        assert_eq!(b.rebind(0, PadInput::B), None, "steering is fixed");
        assert_eq!(b.rebind(9, PadInput::B), None);
        assert_eq!(b.rebind(1, PadInput::B).as_deref(), Some("Gas: B"));
        assert!(b.changed());
        // A goes from the button to the gas: the button's row stays, unbound
        let said = b.rebind(1, PadInput::A).unwrap();
        assert_eq!(
            said,
            format!("Gas: A ({} has none now)", Button::ALL[0].label())
        );
        assert!(said.contains("has none now"), "{said}");
        let rows = b.layout();
        assert_eq!(rows[1].1, "A");
        assert_eq!(rows[3].1, "-");
        assert_eq!(rows.len(), 4);
        b.reset();
        assert!(!b.changed());
        assert_eq!(b.layout()[1].1, "RT");
    }

    #[test]
    fn a_row_that_keeps_another_input_is_not_called_empty() {
        let mut b = Bindings::new(PadMap::with(&[
            (Action::Accelerate, &[PadInput::RightTrigger]),
            (
                Action::Press(Button::ALL[0]),
                &[PadInput::Start, PadInput::A],
            ),
        ]));
        assert_eq!(b.rebind(1, PadInput::A).as_deref(), Some("Gas: A"));
        assert_eq!(b.layout()[3].1, "START");
    }

    #[test]
    fn the_layout_is_saved_and_read_back_with_the_files_other_lines() {
        let dir = std::env::temp_dir().join(format!("rea-bindings-{}", std::process::id()));
        let file = dir.join("controls.cfg");
        let _ = fs::remove_dir_all(&dir);
        let fresh = Bindings::load(&file, defaults()).unwrap();
        assert!(!fresh.changed(), "no file: the launcher's layout");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&file, "# mine\nother = 1\n").unwrap();
        let mut b = fresh;
        b.rebind(2, PadInput::X).unwrap();
        b.save(&file).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            text.contains("# mine") && text.contains("other = 1"),
            "{text}"
        );
        let mut back = Bindings::load(&file, defaults()).unwrap();
        assert_eq!(back, b);
        assert_eq!(back.layout()[2].1, "X");
        assert_eq!(
            back.reset_saved(&file).as_deref(),
            Ok("Back to the launcher's pad layout. Saved.")
        );
        assert!(!Bindings::load(&file, defaults()).unwrap().changed());
        // a folder where the file should be: the change holds, unsaved
        let blocked = dir.join("blocked");
        fs::create_dir_all(&blocked).unwrap();
        let err = back.rebind_saved(1, PadInput::Y, &blocked).unwrap_err();
        assert!(
            err.starts_with("Gas: Y, until the launcher closes"),
            "{err}"
        );
        assert_eq!(back.layout()[1].1, "Y");
        assert_eq!(
            back.rebind_saved(0, PadInput::Y, &file),
            Err("That row can't be changed.".into())
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn wheel_layout_lists_steering_axis_pedals_and_high_wheel_buttons() {
        use crate::wheel::{Binding, DeviceId, PedalAxis, Source};
        let b = Bindings::new(defaults());
        let mut p = WheelProfile {
            wheel: DeviceId {
                name: "MOZA R3".into(),
                vid: 0x346e,
                pid: 0x0005,
                guid: "guid".into(),
            },
            aux: None,
            steer_axis: 2,
            rotation: 900,
            gas: Some((
                Source::Aux,
                PedalAxis {
                    axis: 0,
                    rest: 32_767,
                    peak: -32_768,
                },
            )),
            brake: None,
            buttons: Vec::new(),
        };
        p.assign(
            Button::ALL[0],
            Binding {
                source: Source::Wheel,
                button: 126,
            },
        );
        let rows = b.wheel_layout(&p);
        assert_eq!(rows[0], ("Steer".into(), "AXIS 3".into()));
        assert_eq!(rows[1], ("Gas".into(), "AUX AXIS 1".into()));
        assert_eq!(rows[2], ("Brake".into(), "-".into()));
        assert_eq!(
            rows[3],
            (Button::ALL[0].label().into(), "BUTTON 127".into())
        );
        assert_eq!(b.wheel_rebindable(), [0, 1, 2, 3]);
        assert_eq!(b.action(0), None);
        assert_eq!(b.action(1), Some(Action::Accelerate));
        assert_eq!(b.action(3), Some(Action::Press(Button::ALL[0])));
    }

    #[test]
    fn wheel_rebind_saves_steering_aux_pedals_and_high_buttons_to_wheel_ini() {
        let dir = std::env::temp_dir().join(format!("rea-wheel-rebind-{}", std::process::id()));
        let file = dir.join("wheel.ini");
        let _ = fs::remove_dir_all(&dir);
        let b = Bindings::new(defaults());
        let moza_id = DeviceId {
            name: "MOZA R3".into(),
            vid: 0x346e,
            pid: 0x0005,
            guid: "moza-guid".into(),
        };
        let pedals_id = DeviceId {
            name: "MOZA SR-P Pedals".into(),
            vid: 0x346e,
            pid: 0x0020,
            guid: "pedals-guid".into(),
        };
        let mut live = vec![
            (
                moza_id.clone(),
                DeviceState {
                    axes: vec![0, 0, 0],
                    buttons: vec![false; 127],
                },
            ),
            (
                pedals_id.clone(),
                DeviceState {
                    axes: vec![32_767, 32_767],
                    buttons: vec![],
                },
            ),
        ];
        let mut profile = WheelProfile::guess(moza_id, &live[0].1, None);

        // 1. Remap Steer (row 0) to axis 2 (displayed as AXIS 3).
        let (mut reb, prompt) = WheelRebind::start(&b, 0, &profile, &live).unwrap();
        assert!(prompt.contains("Turn the wheel"), "{prompt}");
        let mut now = 0;
        for _ in 0..wizard::WARM_UP_TICKS {
            now += 4;
            assert!(matches!(
                reb.tick(now, &b, &mut profile, &live, &file),
                WheelRebindStep::Waiting(_)
            ));
        }
        live[0].1.axes[2] = 28_000;
        now += 4;
        assert!(matches!(
            reb.tick(now, &b, &mut profile, &live, &file),
            WheelRebindStep::Waiting(_)
        ));
        live[0].1.axes[2] = 0;
        now += 4;
        assert_eq!(
            reb.tick(now, &b, &mut profile, &live, &file),
            WheelRebindStep::Saved(Ok("Steer: AXIS 3. Saved.".into()))
        );
        assert_eq!(profile.steer_axis, 2);

        // 2. Remap Gas (row 1) to separate USB pedals axis 0 (AUX AXIS 1).
        let (mut reb, _) = WheelRebind::start(&b, 1, &profile, &live).unwrap();
        for _ in 0..wizard::WARM_UP_TICKS {
            now += 4;
            reb.tick(now, &b, &mut profile, &live, &file);
        }
        live[1].1.axes[0] = -32_768;
        now += 4;
        reb.tick(now, &b, &mut profile, &live, &file);
        live[1].1.axes[0] = 32_767;
        now += 4;
        assert_eq!(
            reb.tick(now, &b, &mut profile, &live, &file),
            WheelRebindStep::Saved(Ok("Gas: AUX AXIS 1. Saved.".into()))
        );

        // 3. Remap button row 3 to wheel button index 105 (BUTTON 106).
        let (mut reb, _) = WheelRebind::start(&b, 3, &profile, &live).unwrap();
        for _ in 0..wizard::WARM_UP_TICKS {
            now += 4;
            reb.tick(now, &b, &mut profile, &live, &file);
        }
        live[0].1.buttons[105] = true;
        now += 4;
        let expected = format!("{}: BUTTON 106. Saved.", Button::ALL[0].label());
        assert_eq!(
            reb.tick(now, &b, &mut profile, &live, &file),
            WheelRebindStep::Saved(Ok(expected))
        );

        // Verify round-trip from saved wheel.ini.
        let saved_text = fs::read_to_string(&file).unwrap();
        let reloaded = WheelProfile::<Button>::from_cfg(&saved_text).unwrap();
        assert_eq!(reloaded, profile);
        assert_eq!(
            reset_wheel_file(&file),
            Ok("Back to the default wheel layout. Saved.".into())
        );
        assert!(!file.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn with_unbound_exposes_cabinet_actions_for_wheel_and_pad_remapping() {
        let dir = std::env::temp_dir().join(format!("rea-unbound-{}", std::process::id()));
        let controls_file = dir.join("controls.cfg");
        let wheel_file = dir.join("wheel.ini");
        let _ = fs::remove_dir_all(&dir);

        let unbound = &[Button::ALL[1], Button::ALL[2]];
        let mut b = Bindings::load_with_unbound(&controls_file, defaults(), unbound).unwrap();
        let rows = b.layout();
        assert_eq!(rows.len(), 6, "Steer + Gas + Brake + 1 bound + 2 unbound");
        assert_eq!(rows[4], (Button::ALL[1].label().into(), "-".into()));
        assert_eq!(rows[5], (Button::ALL[2].label().into(), "-".into()));
        assert_eq!(b.rebindable(), [1, 2, 3, 4, 5]);
        assert_eq!(b.wheel_rebindable(), [0, 1, 2, 3, 4, 5]);

        // Bind unbound cabinet row 4 on a pad and verify persistence through load_with_unbound.
        b.rebind_saved(4, PadInput::RightStick, &controls_file)
            .unwrap();
        let reloaded = Bindings::load_with_unbound(&controls_file, defaults(), unbound).unwrap();
        assert_eq!(reloaded.layout()[4].1, "R3");
        assert_eq!(reloaded.layout()[5].1, "-");

        // Bind unbound cabinet row 5 on an auxiliary USB button box (AUX BUTTON 4).
        let wheel_id = DeviceId {
            name: "MOZA R3".into(),
            vid: 0x346e,
            pid: 0x0005,
            guid: "moza-guid".into(),
        };
        let box_id = DeviceId {
            name: "USB Button Box".into(),
            vid: 0x1209,
            pid: 0x5678,
            guid: "box-guid".into(),
        };
        let mut live = vec![
            (
                wheel_id.clone(),
                DeviceState {
                    axes: vec![0],
                    buttons: vec![false; 16],
                },
            ),
            (
                box_id,
                DeviceState {
                    axes: vec![],
                    buttons: vec![false; 12],
                },
            ),
        ];
        let mut profile = WheelProfile::guess(wheel_id, &live[0].1, None);
        assert_eq!(b.wheel_layout(&profile)[5].1, "-");
        let (mut reb, _) = WheelRebind::start(&b, 5, &profile, &live).unwrap();
        let mut now = 0;
        for _ in 0..wizard::WARM_UP_TICKS {
            now += 4;
            reb.tick(now, &b, &mut profile, &live, &wheel_file);
        }
        live[1].1.buttons[3] = true;
        now += 4;
        let expected = format!("{}: AUX BUTTON 4. Saved.", Button::ALL[2].label());
        assert_eq!(
            reb.tick(now, &b, &mut profile, &live, &wheel_file),
            WheelRebindStep::Saved(Ok(expected))
        );
        assert_eq!(b.wheel_layout(&profile)[5].1, "AUX BUTTON 4");
        let saved_wheel = fs::read_to_string(&wheel_file).unwrap();
        let reloaded_wheel = WheelProfile::<Button>::from_cfg(&saved_wheel).unwrap();
        assert_eq!(b.wheel_layout(&reloaded_wheel)[5].1, "AUX BUTTON 4");

        fs::remove_dir_all(&dir).unwrap();
    }
}
