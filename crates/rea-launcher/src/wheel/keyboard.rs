//! Keyboard driving for launcher-fed arcade games (`rea_launcher_native::feeder`).
//!
//! Digital keys cannot snap an arcade cabinet's 270° steering wheel straight
//! to full lock on every tap without making the car undrivable, so
//! [`KeyboardDriver`] ramps steering smoothly toward full lock (`~220 ms`),
//! counter-steers back across centre twice as fast (`~110 ms`), and centres
//! smoothly when released (`~135 ms`).
//!
//! [`KeyMap::defaults`] builds a conflict-free arcade layout for any hub's
//! [`Control`] enum (`Arrows` and `WASD` steer and drive, `E`/`X` shift up,
//! `Q`/`Z` shift down, `Enter`/`1` start, `5`/`Backspace` insert coin, `V`
//! changes view, `Space` pulls handbrake/item/intrude, `F7`/`Tab` inserts a
//! card, `F1`/`F2` open operator test/service, `I`/`J`/`K`/`L` press cabinet
//! D-pad directions, and `Numpad1`..`Numpad6` engage H-shifter gears). Optional
//! `key_<action>` entries in `controls.cfg` override any binding.

use std::marker::PhantomData;

use super::{Action, Control, Controls, Keys, PadInput, PadMap};
use crate::{cfg, pad};

/// A physical keyboard key recognised by the driving layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Key {
    Left = 0,
    Right,
    Up,
    Down,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Enter,
    Space,
    Tab,
    Backspace,
    LeftShift,
    RightShift,
    LeftCtrl,
    RightCtrl,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}

impl Key {
    pub const ALL: [Key; 66] = [
        Key::Left,
        Key::Right,
        Key::Up,
        Key::Down,
        Key::A,
        Key::B,
        Key::C,
        Key::D,
        Key::E,
        Key::F,
        Key::G,
        Key::H,
        Key::I,
        Key::J,
        Key::K,
        Key::L,
        Key::M,
        Key::N,
        Key::O,
        Key::P,
        Key::Q,
        Key::R,
        Key::S,
        Key::T,
        Key::U,
        Key::V,
        Key::W,
        Key::X,
        Key::Y,
        Key::Z,
        Key::Digit0,
        Key::Digit1,
        Key::Digit2,
        Key::Digit3,
        Key::Digit4,
        Key::Digit5,
        Key::Digit6,
        Key::Digit7,
        Key::Digit8,
        Key::Digit9,
        Key::Numpad1,
        Key::Numpad2,
        Key::Numpad3,
        Key::Numpad4,
        Key::Numpad5,
        Key::Numpad6,
        Key::Enter,
        Key::Space,
        Key::Tab,
        Key::Backspace,
        Key::LeftShift,
        Key::RightShift,
        Key::LeftCtrl,
        Key::RightCtrl,
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
    ];

    #[inline]
    const fn bit(self) -> u128 {
        1u128 << (self as u8)
    }

    /// Name in `controls.cfg` (`"left"`, `"w"`, `"enter"`, `"num1"`, `"f7"`).
    pub const fn key(self) -> &'static str {
        match self {
            Key::Left => "left",
            Key::Right => "right",
            Key::Up => "up",
            Key::Down => "down",
            Key::A => "a",
            Key::B => "b",
            Key::C => "c",
            Key::D => "d",
            Key::E => "e",
            Key::F => "f",
            Key::G => "g",
            Key::H => "h",
            Key::I => "i",
            Key::J => "j",
            Key::K => "k",
            Key::L => "l",
            Key::M => "m",
            Key::N => "n",
            Key::O => "o",
            Key::P => "p",
            Key::Q => "q",
            Key::R => "r",
            Key::S => "s",
            Key::T => "t",
            Key::U => "u",
            Key::V => "v",
            Key::W => "w",
            Key::X => "x",
            Key::Y => "y",
            Key::Z => "z",
            Key::Digit0 => "0",
            Key::Digit1 => "1",
            Key::Digit2 => "2",
            Key::Digit3 => "3",
            Key::Digit4 => "4",
            Key::Digit5 => "5",
            Key::Digit6 => "6",
            Key::Digit7 => "7",
            Key::Digit8 => "8",
            Key::Digit9 => "9",
            Key::Numpad1 => "num1",
            Key::Numpad2 => "num2",
            Key::Numpad3 => "num3",
            Key::Numpad4 => "num4",
            Key::Numpad5 => "num5",
            Key::Numpad6 => "num6",
            Key::Enter => "enter",
            Key::Space => "space",
            Key::Tab => "tab",
            Key::Backspace => "backspace",
            Key::LeftShift => "lshift",
            Key::RightShift => "rshift",
            Key::LeftCtrl => "lctrl",
            Key::RightCtrl => "rctrl",
            Key::F1 => "f1",
            Key::F2 => "f2",
            Key::F3 => "f3",
            Key::F4 => "f4",
            Key::F5 => "f5",
            Key::F6 => "f6",
            Key::F7 => "f7",
            Key::F8 => "f8",
            Key::F9 => "f9",
            Key::F10 => "f10",
            Key::F11 => "f11",
            Key::F12 => "f12",
        }
    }

    /// Human-readable label (`"LEFT"`, `"W"`, `"ENTER"`, `"NUM 1"`, `"F7"`).
    pub const fn label(self) -> &'static str {
        match self {
            Key::Left => "LEFT",
            Key::Right => "RIGHT",
            Key::Up => "UP",
            Key::Down => "DOWN",
            Key::A => "A",
            Key::B => "B",
            Key::C => "C",
            Key::D => "D",
            Key::E => "E",
            Key::F => "F",
            Key::G => "G",
            Key::H => "H",
            Key::I => "I",
            Key::J => "J",
            Key::K => "K",
            Key::L => "L",
            Key::M => "M",
            Key::N => "N",
            Key::O => "O",
            Key::P => "P",
            Key::Q => "Q",
            Key::R => "R",
            Key::S => "S",
            Key::T => "T",
            Key::U => "U",
            Key::V => "V",
            Key::W => "W",
            Key::X => "X",
            Key::Y => "Y",
            Key::Z => "Z",
            Key::Digit0 => "0",
            Key::Digit1 => "1",
            Key::Digit2 => "2",
            Key::Digit3 => "3",
            Key::Digit4 => "4",
            Key::Digit5 => "5",
            Key::Digit6 => "6",
            Key::Digit7 => "7",
            Key::Digit8 => "8",
            Key::Digit9 => "9",
            Key::Numpad1 => "NUM 1",
            Key::Numpad2 => "NUM 2",
            Key::Numpad3 => "NUM 3",
            Key::Numpad4 => "NUM 4",
            Key::Numpad5 => "NUM 5",
            Key::Numpad6 => "NUM 6",
            Key::Enter => "ENTER",
            Key::Space => "SPACE",
            Key::Tab => "TAB",
            Key::Backspace => "BACKSPACE",
            Key::LeftShift => "LSHIFT",
            Key::RightShift => "RSHIFT",
            Key::LeftCtrl => "LCTRL",
            Key::RightCtrl => "RCTRL",
            Key::F1 => "F1",
            Key::F2 => "F2",
            Key::F3 => "F3",
            Key::F4 => "F4",
            Key::F5 => "F5",
            Key::F6 => "F6",
            Key::F7 => "F7",
            Key::F8 => "F8",
            Key::F9 => "F9",
            Key::F10 => "F10",
            Key::F11 => "F11",
            Key::F12 => "F12",
        }
    }

    pub fn parse(s: &str) -> Option<Key> {
        let s = s.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|k| k.key() == s)
    }

    /// Win32 virtual-key code (`VK_*`) for `GetAsyncKeyState`.
    pub const fn win32_vk(self) -> i32 {
        match self {
            Key::Left => 0x25,
            Key::Up => 0x26,
            Key::Right => 0x27,
            Key::Down => 0x28,
            Key::A => 0x41,
            Key::B => 0x42,
            Key::C => 0x43,
            Key::D => 0x44,
            Key::E => 0x45,
            Key::F => 0x46,
            Key::G => 0x47,
            Key::H => 0x48,
            Key::I => 0x49,
            Key::J => 0x4A,
            Key::K => 0x4B,
            Key::L => 0x4C,
            Key::M => 0x4D,
            Key::N => 0x4E,
            Key::O => 0x4F,
            Key::P => 0x50,
            Key::Q => 0x51,
            Key::R => 0x52,
            Key::S => 0x53,
            Key::T => 0x54,
            Key::U => 0x55,
            Key::V => 0x56,
            Key::W => 0x57,
            Key::X => 0x58,
            Key::Y => 0x59,
            Key::Z => 0x5A,
            Key::Digit0 => 0x30,
            Key::Digit1 => 0x31,
            Key::Digit2 => 0x32,
            Key::Digit3 => 0x33,
            Key::Digit4 => 0x34,
            Key::Digit5 => 0x35,
            Key::Digit6 => 0x36,
            Key::Digit7 => 0x37,
            Key::Digit8 => 0x38,
            Key::Digit9 => 0x39,
            Key::Numpad1 => 0x61,
            Key::Numpad2 => 0x62,
            Key::Numpad3 => 0x63,
            Key::Numpad4 => 0x64,
            Key::Numpad5 => 0x65,
            Key::Numpad6 => 0x66,
            Key::Enter => 0x0D,
            Key::Space => 0x20,
            Key::Tab => 0x09,
            Key::Backspace => 0x08,
            Key::LeftShift => 0xA0,
            Key::RightShift => 0xA1,
            Key::LeftCtrl => 0xA2,
            Key::RightCtrl => 0xA3,
            Key::F1 => 0x70,
            Key::F2 => 0x71,
            Key::F3 => 0x72,
            Key::F4 => 0x73,
            Key::F5 => 0x74,
            Key::F6 => 0x75,
            Key::F7 => 0x76,
            Key::F8 => 0x77,
            Key::F9 => 0x78,
            Key::F10 => 0x79,
            Key::F11 => 0x7A,
            Key::F12 => 0x7B,
        }
    }

    /// X11 keysyms (`XK_*`) matching this physical key (both shifted/unshifted
    /// and keypad numlock-off/on variants where applicable).
    pub const fn x11_keysyms(self) -> &'static [u32] {
        match self {
            Key::Left => &[0xff51],
            Key::Up => &[0xff52],
            Key::Right => &[0xff53],
            Key::Down => &[0xff54],
            Key::A => &[b'a' as u32, b'A' as u32],
            Key::B => &[b'b' as u32, b'B' as u32],
            Key::C => &[b'c' as u32, b'C' as u32],
            Key::D => &[b'd' as u32, b'D' as u32],
            Key::E => &[b'e' as u32, b'E' as u32],
            Key::F => &[b'f' as u32, b'F' as u32],
            Key::G => &[b'g' as u32, b'G' as u32],
            Key::H => &[b'h' as u32, b'H' as u32],
            Key::I => &[b'i' as u32, b'I' as u32],
            Key::J => &[b'j' as u32, b'J' as u32],
            Key::K => &[b'k' as u32, b'K' as u32],
            Key::L => &[b'l' as u32, b'L' as u32],
            Key::M => &[b'm' as u32, b'M' as u32],
            Key::N => &[b'n' as u32, b'N' as u32],
            Key::O => &[b'o' as u32, b'O' as u32],
            Key::P => &[b'p' as u32, b'P' as u32],
            Key::Q => &[b'q' as u32, b'Q' as u32],
            Key::R => &[b'r' as u32, b'R' as u32],
            Key::S => &[b's' as u32, b'S' as u32],
            Key::T => &[b't' as u32, b'T' as u32],
            Key::U => &[b'u' as u32, b'U' as u32],
            Key::V => &[b'v' as u32, b'V' as u32],
            Key::W => &[b'w' as u32, b'W' as u32],
            Key::X => &[b'x' as u32, b'X' as u32],
            Key::Y => &[b'y' as u32, b'Y' as u32],
            Key::Z => &[b'z' as u32, b'Z' as u32],
            Key::Digit0 => &[b'0' as u32],
            Key::Digit1 => &[b'1' as u32],
            Key::Digit2 => &[b'2' as u32],
            Key::Digit3 => &[b'3' as u32],
            Key::Digit4 => &[b'4' as u32],
            Key::Digit5 => &[b'5' as u32],
            Key::Digit6 => &[b'6' as u32],
            Key::Digit7 => &[b'7' as u32],
            Key::Digit8 => &[b'8' as u32],
            Key::Digit9 => &[b'9' as u32],
            Key::Numpad1 => &[0xffb1, 0xff9c],
            Key::Numpad2 => &[0xffb2, 0xff99],
            Key::Numpad3 => &[0xffb3, 0xff9b],
            Key::Numpad4 => &[0xffb4, 0xff96],
            Key::Numpad5 => &[0xffb5, 0xff9d],
            Key::Numpad6 => &[0xffb6, 0xff98],
            Key::Enter => &[0xff0d, 0xff8d],
            Key::Space => &[0x0020],
            Key::Tab => &[0xff09, 0xfe20],
            Key::Backspace => &[0xff08],
            Key::LeftShift => &[0xffe1],
            Key::RightShift => &[0xffe2],
            Key::LeftCtrl => &[0xffe3],
            Key::RightCtrl => &[0xffe4],
            Key::F1 => &[0xffbe],
            Key::F2 => &[0xffbf],
            Key::F3 => &[0xffc0],
            Key::F4 => &[0xffc1],
            Key::F5 => &[0xffc2],
            Key::F6 => &[0xffc3],
            Key::F7 => &[0xffc4],
            Key::F8 => &[0xffc5],
            Key::F9 => &[0xffc6],
            Key::F10 => &[0xffc7],
            Key::F11 => &[0xffc8],
            Key::F12 => &[0xffc9],
        }
    }
}

/// Bitmask of [`Key`]s currently held down (zero allocation, `Copy`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyState(u128);

impl KeyState {
    pub const EMPTY: KeyState = KeyState(0);

    pub const fn from_slice(keys: &[Key]) -> KeyState {
        let mut bits = 0u128;
        let mut i = 0;
        while i < keys.len() {
            bits |= keys[i].bit();
            i += 1;
        }
        KeyState(bits)
    }

    #[inline]
    pub fn insert(&mut self, key: Key) {
        self.0 |= key.bit();
    }

    #[inline]
    pub const fn contains(self, key: Key) -> bool {
        self.0 & key.bit() != 0
    }

    #[inline]
    pub const fn any_of(self, mask: KeyState) -> bool {
        self.0 & mask.0 != 0
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn keys(self) -> impl Iterator<Item = Key> {
        Key::ALL.into_iter().filter(move |&k| self.contains(k))
    }

    pub fn describe(self) -> String {
        let names: Vec<_> = self.keys().map(Key::label).collect();
        if names.is_empty() {
            "-".into()
        } else {
            names.join(" / ")
        }
    }

    fn to_cfg_value(self) -> String {
        let keys: Vec<_> = self.keys().map(Key::key).collect();
        if keys.is_empty() {
            "none".into()
        } else {
            keys.join(",")
        }
    }

    fn parse_cfg_value(value: &str) -> KeyState {
        let mut out = KeyState::EMPTY;
        for part in value.split(',') {
            let trimmed = part.trim();
            if trimmed.eq_ignore_ascii_case("none") {
                continue;
            }
            if let Some(k) = Key::parse(trimmed) {
                out.insert(k);
            }
        }
        out
    }
}

/// Keyboard layout for a hub's cabinet controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyMap<B> {
    pub steer_left: KeyState,
    pub steer_right: KeyState,
    pub dpad_up: KeyState,
    pub dpad_down: KeyState,
    pub dpad_left: KeyState,
    pub dpad_right: KeyState,
    actions: Vec<KeyState>,
    controls: PhantomData<B>,
}

impl<B: Control> Default for KeyMap<B> {
    fn default() -> Self {
        KeyMap {
            steer_left: KeyState::EMPTY,
            steer_right: KeyState::EMPTY,
            dpad_up: KeyState::EMPTY,
            dpad_down: KeyState::EMPTY,
            dpad_left: KeyState::EMPTY,
            dpad_right: KeyState::EMPTY,
            actions: vec![KeyState::EMPTY; Action::<B>::count()],
            controls: PhantomData,
        }
    }
}

impl<B: Control> KeyMap<B> {
    /// Builds the default arcade keyboard layout for a hub's [`Control`] set,
    /// using `pad_map` as a fallback for any custom control names.
    pub fn defaults(pad_map: &PadMap<B>) -> Self {
        let has_start = B::ALL.iter().any(|b| b.key() == "start");
        let mut map = KeyMap {
            steer_left: KeyState::from_slice(&[Key::Left, Key::A]),
            steer_right: KeyState::from_slice(&[Key::Right, Key::D]),
            dpad_up: KeyState::from_slice(&[Key::I]),
            dpad_down: KeyState::from_slice(&[Key::K]),
            dpad_left: KeyState::from_slice(&[Key::J]),
            dpad_right: KeyState::from_slice(&[Key::L]),
            ..KeyMap::default()
        };
        map.set(Action::Accelerate, &[Key::Up, Key::W]);
        map.set(Action::Brake, &[Key::Down, Key::S]);
        for &b in B::ALL {
            let defaults: &[Key] = match b.key() {
                "start" => &[Key::Enter, Key::Digit1],
                "enter" if !has_start => &[Key::Enter, Key::Digit1],
                "enter" => &[Key::RightShift, Key::C],
                "coin" => &[Key::Digit5, Key::Backspace],
                "gear_up" | "paddle_right" => &[Key::E, Key::X],
                "gear_down" | "paddle_left" => &[Key::Q, Key::Z],
                "view" | "special" => &[Key::V],
                "handbrake" | "item" | "intrude" => &[Key::Space],
                "card" => &[Key::F7, Key::Tab],
                "test" => &[Key::F1, Key::T],
                "service" => &[Key::F2, Key::Y],
                "menu_up" => &[Key::I],
                "menu_down" => &[Key::K],
                "gear_1" => &[Key::Numpad1],
                "gear_2" => &[Key::Numpad2],
                "gear_3" => &[Key::Numpad3],
                "gear_4" => &[Key::Numpad4],
                "gear_5" => &[Key::Numpad5],
                "gear_6" => &[Key::Numpad6],
                _ => &[],
            };
            if !defaults.is_empty() {
                map.set(Action::Press(b), defaults);
            } else {
                let mut fallback = KeyState::EMPTY;
                for inp in pad_map.inputs(Action::Press(b)) {
                    let mapped = match inp {
                        PadInput::Start => Some(Key::Enter),
                        PadInput::Back => Some(Key::Digit5),
                        PadInput::RightShoulder => Some(Key::E),
                        PadInput::LeftShoulder => Some(Key::Q),
                        PadInput::Y => Some(Key::V),
                        PadInput::B => Some(Key::Space),
                        PadInput::X => Some(Key::Tab),
                        PadInput::A => Some(Key::RightShift),
                        _ => None,
                    };
                    if let Some(k) = mapped {
                        fallback.insert(k);
                    }
                }
                map.actions[Action::Press(b).index()] = fallback;
            }
        }
        map
    }

    pub fn set(&mut self, action: Action<B>, keys: &[Key]) {
        self.actions[action.index()] = KeyState::from_slice(keys);
    }

    pub fn keys_for(&self, action: Action<B>) -> KeyState {
        self.actions[action.index()]
    }

    pub fn describe(&self, action: Action<B>) -> String {
        self.keys_for(action).describe()
    }

    /// Reads optional `key_*` overrides from `controls.cfg`, keeping
    /// `defaults` for any key not explicitly set.
    pub fn from_cfg(text: &str, defaults: &Self) -> Self {
        let keys = Keys::of(text);
        let mut map = defaults.clone();
        for (name, slot) in [
            ("key_steer_left", &mut map.steer_left),
            ("key_steer_right", &mut map.steer_right),
            ("key_dpad_up", &mut map.dpad_up),
            ("key_dpad_down", &mut map.dpad_down),
            ("key_dpad_left", &mut map.dpad_left),
            ("key_dpad_right", &mut map.dpad_right),
        ] {
            if let Some(val) = keys.get(name) {
                *slot = KeyState::parse_cfg_value(val);
            }
        }
        for action in Action::<B>::all() {
            if let Some(val) = keys.get(&format!("key_{}", action.key())) {
                map.actions[action.index()] = KeyState::parse_cfg_value(val);
            }
        }
        map
    }

    /// Writes `key_*` entries into `existing`, preserving comments and `pad_*`
    /// lines.
    pub fn to_cfg(&self, existing: &str) -> String {
        let mut text = existing.to_owned();
        for (name, mask) in [
            ("key_steer_left", self.steer_left),
            ("key_steer_right", self.steer_right),
            ("key_dpad_up", self.dpad_up),
            ("key_dpad_down", self.dpad_down),
            ("key_dpad_left", self.dpad_left),
            ("key_dpad_right", self.dpad_right),
        ] {
            text = cfg::set_key(&text, name, &mask.to_cfg_value());
        }
        for action in Action::<B>::all() {
            let val = self.keys_for(action).to_cfg_value();
            text = cfg::set_key(&text, &format!("key_{}", action.key()), &val);
        }
        text
    }

    /// Union of every [`Key`] bound anywhere in this map, so an OS poller
    /// checks only the keys that can actually drive an action.
    pub fn bound_keys(&self) -> KeyState {
        let mut all = self.steer_left.0
            | self.steer_right.0
            | self.dpad_up.0
            | self.dpad_down.0
            | self.dpad_left.0
            | self.dpad_right.0;
        for a in &self.actions {
            all |= a.0;
        }
        KeyState(all)
    }
}

/// Stateful digital-to-analog steering ramp for keyboard driving.
#[derive(Debug, Clone, Copy)]
pub struct KeyboardDriver {
    steer: f32,
    /// Full-lock units per second while turning away from centre (`4.5` ≈ 222 ms).
    pub steer_rate: f32,
    /// Full-lock units per second while counter-steering back toward centre (`9.0` ≈ 111 ms).
    pub counter_rate: f32,
    /// Full-lock units per second returning to centre when released (`7.5` ≈ 133 ms).
    pub center_rate: f32,
}

impl Default for KeyboardDriver {
    fn default() -> Self {
        Self {
            steer: 0.0,
            steer_rate: 4.5,
            counter_rate: 9.0,
            center_rate: 7.5,
        }
    }
}

impl KeyboardDriver {
    pub fn steer(&self) -> f32 {
        self.steer
    }

    pub fn reset(&mut self) {
        self.steer = 0.0;
    }

    /// Advances the keyboard steering ramp by `dt` seconds for `keys` and
    /// returns `(controls, pitch, dpad_bits)`.
    pub fn step<B: Control>(
        &mut self,
        dt: f32,
        keys: KeyState,
        map: &KeyMap<B>,
    ) -> (Controls, f32, u16) {
        let dt = dt.clamp(0.0, 0.25);
        let left = keys.any_of(map.steer_left);
        let right = keys.any_of(map.steer_right);
        let target: f32 = match (left, right) {
            (true, false) => -1.0,
            (false, true) => 1.0,
            _ => 0.0,
        };
        if target == 0.0 {
            let step = self.center_rate * dt;
            if self.steer.abs() <= step {
                self.steer = 0.0;
            } else {
                self.steer -= self.steer.signum() * step;
            }
        } else {
            let rate = if self.steer != 0.0 && self.steer.signum() != target.signum() {
                self.counter_rate
            } else {
                self.steer_rate
            };
            let step = rate * dt;
            self.steer = (self.steer + (target - self.steer).clamp(-step, step)).clamp(-1.0, 1.0);
        }

        let accel = if keys.any_of(map.keys_for(Action::Accelerate)) {
            1.0
        } else {
            0.0
        };
        let brake = if keys.any_of(map.keys_for(Action::Brake)) {
            1.0
        } else {
            0.0
        };
        let mut controls = Controls {
            steer: self.steer,
            accel,
            brake,
            buttons: 0,
        };
        for &b in B::ALL {
            if keys.any_of(map.keys_for(Action::Press(b))) {
                controls.press(b);
            }
        }
        let up = keys.any_of(map.dpad_up);
        let down = keys.any_of(map.dpad_down);
        let d_left = keys.any_of(map.dpad_left);
        let d_right = keys.any_of(map.dpad_right);
        let mut dpad = 0u16;
        if up {
            dpad |= pad::DPAD_UP;
        }
        if down {
            dpad |= pad::DPAD_DOWN;
        }
        if d_left {
            dpad |= pad::DPAD_LEFT;
        }
        if d_right {
            dpad |= pad::DPAD_RIGHT;
        }
        let pitch = match (up, down) {
            (true, false) => -1.0,
            (false, true) => 1.0,
            _ => 0.0,
        };
        (controls, pitch, dpad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum ArcadeBtn {
        GearUp,
        GearDown,
        View,
        Handbrake,
        Start,
        Enter,
        Card,
        Coin,
        Test,
        Service,
        Gear1,
    }

    impl Control for ArcadeBtn {
        const ALL: &'static [Self] = &[
            Self::GearUp,
            Self::GearDown,
            Self::View,
            Self::Handbrake,
            Self::Start,
            Self::Enter,
            Self::Card,
            Self::Coin,
            Self::Test,
            Self::Service,
            Self::Gear1,
        ];

        fn key(self) -> &'static str {
            match self {
                Self::GearUp => "gear_up",
                Self::GearDown => "gear_down",
                Self::View => "view",
                Self::Handbrake => "handbrake",
                Self::Start => "start",
                Self::Enter => "enter",
                Self::Card => "card",
                Self::Coin => "coin",
                Self::Test => "test",
                Self::Service => "service",
                Self::Gear1 => "gear_1",
            }
        }

        fn label(self) -> &'static str {
            self.key()
        }

        fn bit(self) -> u32 {
            1 << (self as u32)
        }
    }

    #[test]
    fn every_key_round_trips_and_has_distinct_codes() {
        let mut seen_names = std::collections::HashSet::new();
        let mut seen_vks = std::collections::HashSet::new();
        for k in Key::ALL {
            assert!(seen_names.insert(k.key()), "duplicate key {}", k.key());
            assert!(seen_vks.insert(k.win32_vk()), "duplicate vk for {:?}", k);
            assert!(!k.x11_keysyms().is_empty());
            assert_eq!(Key::parse(k.key()), Some(k));
        }
    }

    #[test]
    fn default_arcade_layout_supports_arrows_and_wasd_without_conflicts() {
        let pad_map = PadMap::<ArcadeBtn>::default();
        let map = KeyMap::defaults(&pad_map);
        let mut drv = KeyboardDriver::default();

        // Both Arrow keys and WASD drive gas/brake and steer smoothly.
        let (c_w, _, _) = drv.step(0.05, KeyState::from_slice(&[Key::W, Key::D]), &map);
        assert!(
            c_w.steer > 0.1 && c_w.steer < 0.5,
            "ramps smoothly: {}",
            c_w.steer
        );
        assert_eq!(c_w.accel, 1.0);
        assert_eq!(c_w.brake, 0.0);

        // Start (Enter) and Enter (RightShift when Start also exists) do not collide.
        let (c_enter, _, _) = drv.step(0.05, KeyState::from_slice(&[Key::Enter]), &map);
        assert!(c_enter.is_pressed(ArcadeBtn::Start));
        assert!(!c_enter.is_pressed(ArcadeBtn::Enter));

        // Top-row 1 is Start, Numpad1 is Gear1, 5 is Coin.
        let (c_num, _, _) = drv.step(
            0.05,
            KeyState::from_slice(&[Key::Digit5, Key::Numpad1, Key::F7]),
            &map,
        );
        assert!(c_num.is_pressed(ArcadeBtn::Coin));
        assert!(c_num.is_pressed(ArcadeBtn::Gear1));
        assert!(c_num.is_pressed(ArcadeBtn::Card));
        assert!(!c_num.is_pressed(ArcadeBtn::Start));
    }

    #[test]
    fn steering_ramps_to_lock_counter_steers_fast_and_centres_on_release() {
        let map = KeyMap::defaults(&PadMap::<ArcadeBtn>::default());
        let mut drv = KeyboardDriver::default();

        // Hold Right for 250 ms -> reaches +1.0 smoothly.
        for _ in 0..10 {
            drv.step(0.025, KeyState::from_slice(&[Key::Right]), &map);
        }
        assert!((drv.steer() - 1.0).abs() < 1e-5);

        // Counter-steer Left for 100 ms -> crosses nearly all the way back to 0.
        for _ in 0..4 {
            drv.step(0.025, KeyState::from_slice(&[Key::Left]), &map);
        }
        assert!(drv.steer() < 0.15, "fast counter-steer: {}", drv.steer());

        // Release all keys -> smoothly settles to exact 0.0.
        for _ in 0..10 {
            drv.step(0.025, KeyState::EMPTY, &map);
        }
        assert_eq!(drv.steer(), 0.0);
    }

    #[test]
    fn custom_key_overrides_round_trip_through_controls_cfg() {
        let defaults = KeyMap::defaults(&PadMap::<ArcadeBtn>::default());
        let cfg_in = "pad_start = start,a\nkey_steer_left = q\nkey_coin = c,6\nkey_card = none\n";
        let loaded = KeyMap::from_cfg(cfg_in, &defaults);
        assert_eq!(loaded.steer_left, KeyState::from_slice(&[Key::Q]));
        assert_eq!(
            loaded.keys_for(Action::Press(ArcadeBtn::Coin)),
            KeyState::from_slice(&[Key::C, Key::Digit6])
        );
        assert!(loaded.keys_for(Action::Press(ArcadeBtn::Card)).is_empty());

        let saved = loaded.to_cfg(cfg_in);
        assert!(saved.contains("pad_start = start,a\n"));
        assert_eq!(KeyMap::from_cfg(&saved, &defaults), loaded);
    }
}
