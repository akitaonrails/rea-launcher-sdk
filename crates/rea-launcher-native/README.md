# rea-launcher-native

FFI that only **native** launchers need: emulator wrappers (a bundled MAME
or DOSBox), native ports and the TeknoParrot hubs (loaders and emulators
in gamescope). The Wine-run launchers (i686) don't use it; they keep
`rea-launcher-win32`. From rea-rad-mobile's `child.rs` and
`input/{sdl,haptic}.rs`, and the hubs' `proc.rs`, `win32.rs`, `session.rs`
and `input.rs`.

`unsafe` is allowed here (docs/STANDARDS.md, "Code"), and every `unsafe`
block sits inside a safe type. The decisions around the FFI are pure and
tested on any host in `policy`.

| Module | Feature | What it does |
|---|---|---|
| `child` | `child` (default) | `spawn_tied`: the child dies with the launcher (`PR_SET_PDEATHSIG` on Linux, a kill-on-close job object on Windows) |
| `sdl` | `sdl` | SDL 3.4.22 (statically linked): `Sdl` (hints, no video), `Devices` (rescan throttle that keeps plug events, spare interfaces skipped, force feedback of the wheel in use), `Device` (axes, buttons, hat, the gamepad view of a pad, `nav_bits`, rate-limited `rumble`), `Haptic` (constant + damper + friction, keepalive, revive) |
| `group` | `group` | A game session's processes as one: `Group::spawn(cmd, &Tag)`, `terminate` (Linux `SIGTERM` to the group, Windows `WM_CLOSE` to the leader's windows), `kill`, `any_left`, `exited`/`wait_exit` (no reaping), `finish` (reap, kill and count the leftovers); Linux `terminate_one`, `members`; Windows `windows` (`Window::hide`/`focus`/`close`), `kill_under`, `Tag::cpus`, `logical_processor_information` |
| `supervise` | `group` | `run(group, feed, watcher, Options)`: one game run, 10 ms poll, output to the log and a `Watcher`, stop -> polite stop -> grace -> kill, leftovers; `Feed` (`tick_group`) and `Hold` (input kept open), `Outcome::ended_early` |
| `keyboard` | `feeder` | Focus-gated keyboard polling for a supervised session: Windows `GetForegroundWindow` + `GetAsyncKeyState`; Linux `dlopen("libxcb.so.1")` `xcb_query_keymap` (private inner XWayland server such as `gamescope`, or `_NET_WM_PID` focus check on a shared `DISPLAY`) |
| `feeder` | `feeder` (`sdl` + `group`) | The hubs' input thread: `InputService::start(pad_map, paddles)`, `set_key_map`, `Command::{Attach, Output, Detach, KeyMap, SessionFocus}`, `Wire` (a game's line format; force feedback in `rea_launcher::wal::Ffb`), `Tuning` (strength, and the shaping of the game's forces: `rea_launcher::ffb::Shaping` with 250 Hz steering velocity damping), the game's force played on the device driving (a wheel's force feedback, or a pad's rumble), `Snapshot` (`nav`: the menu buttons down, for `hub::Input::from_pad`), `find_wheel`; feeds `Feeding` and `Scripted` |
| `policy` | always | `Rescan`, `Retry`, `RumbleLimit`, `HapticPolicy`, `effect_params` ("from the west") |

The pure halves live in `rea-launcher`: `wheel` (known wheels,
`classify`, `pick_wheel`, profiles, the setup wizard, pad maps, `Script`),
`ffb` (synthetic force feedback) and `procs` (finding a session's
processes). See docs/playbooks/wheels-and-ffb.md.

## Use it

```toml
[dependencies]
rea-launcher-native = { git = "https://github.com/akitaonrails/rea-launcher-sdk", tag = "v0.8.0" }
# or, for a TeknoParrot-style hub: features = ["group"] (processes) or ["feeder"] (also SDL input)
# or, with SDL3 (built from source with CMake; dynamically loads libusb-1.0 when present):
# rea-launcher-native = { git = "…", tag = "v0.17.0", features = ["sdl"] }
```

## Examples

### child

```rust,no_run
use std::process::Command;
# fn main() -> std::io::Result<()> {
// Spawn from a thread that outlives the child (PDEATHSIG follows the
// spawning thread on Linux): here, the main thread, which waits.
let mut mame = Command::new("mame/radmobile");
let status = rea_launcher_native::child::spawn_tied(&mut mame)?.wait()?;
# let _ = status; Ok(()) }
```

### group and supervise

A session the way the TeknoParrot hubs run one: gamescope as the leader,
the session's tag on every process, the loader's input held open until
the stop, F355-style game knowledge in a `Watcher` of the launcher's own.

```rust,no_run
# #[cfg(feature = "group")] fn main() -> std::io::Result<()> {
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use rea_launcher_native::group::{Group, Tag};
use rea_launcher_native::supervise::{self, Hold, Options};

let mut cmd = Command::new("gamescope");
cmd.args(["--", "arcade-launcher", "run"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
// spawned on the thread that runs the session (Linux ties it to this thread)
let group = Group::spawn(&mut cmd, &Tag::new("SEGA_SESSION", "/data/runtimes/f355"))?;
let stop = AtomicBool::new(false); // the window's Stop sets it
let log = Arc::new(Mutex::new(std::fs::File::create("session.log")?));
let opts = Options { stop: &stop, log, grace: Duration::from_secs(10), sink: None };
let out = supervise::run(group, &mut Hold::default(), &mut (), opts)?;
if out.ended_early(Duration::from_secs(20)) {
    eprintln!("the game closed by itself: see session.log");
}
# Ok(()) }
# #[cfg(not(feature = "group"))] fn main() {}
```

### feeder

```rust,no_run
# #[cfg(feature = "feeder")] fn main() {
use rea_launcher::wal::{self, Stick};
use rea_launcher::wheel::{Control, PadMap};
use rea_launcher_native::feeder::{Feeding, Frame, InputService, Tuning, Wire};

# #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)] enum Button { Start }
# impl Control for Button {
#     const ALL: &'static [Button] = &[Button::Start];
#     fn key(self) -> &'static str { "start" }
#     fn label(self) -> &'static str { "Start" }
#     fn bit(self) -> u32 { 1 }
# }
/// windowsarcadeloader's stick line, through the launcher's button table.
struct Wal;
impl Wire for Wal {
    fn encode(&mut self, f: &Frame) -> String {
        let bits = wal::buttons(f.controls.buttons, |b: Button| match b {
            Button::Start => wal::button::START,
        });
        Stick::driving(bits, &f.controls).line() + "\n"
    }
    fn quit(&self) -> Option<&'static str> { Some("quit") }
}
let input = InputService::start(PadMap::<Button>::default(), None);
// one run's feed, handed to supervise::run
let feed = Feeding::new(input.sender(), Box::new(Wal), Tuning::default());
# let _ = feed;
// the hub's pad navigation, in HubBackend::pad (pad_nav: a pad::PadNav):
let mut pad_nav = rea_launcher::pad::PadNav::default();
let steps = rea_launcher::hub::Input::from_pad(&mut pad_nav, input.snapshot().nav);
# let _ = steps; }
# #[cfg(not(feature = "feeder"))] fn main() {}
```

### policy

```rust
use rea_launcher_native::policy::{EffectKind, effect_params};
// SDL gives the direction a force comes from: a push to the right comes
// from the west. rea-rad-mobile 0.4.0 shipped the mirror image.
let push_right = effect_params(EffectKind::Constant, 0.5);
assert!(push_right.direction[0] < 0 && push_right.level > 0);
```

## Testing

- `cargo test -p rea-launcher-native` (the `child` test kills a parent and
  checks its child is gone; an untied child is the control).
- `cargo test -p rea-launcher-native --features sdl` starts SDL headless.
- `cargo test -p rea-launcher-native --features group` (Linux): a stand-in
  gamescope (a shell script) starts its game in a session of its own; the
  stop finds and kills it, a killed launcher takes the session with it
  (the game that left the group too),
  and decoy processes the test owns (untagged, or tagged for another
  session) are never signalled. `supervise` runs shell scripts as games:
  the log, the feed, the input held open (with the caller's sink too),
  the grace, the watcher.
- `cargo test -p rea-launcher-native --features feeder`: the input thread
  with and without SDL (its device loop only on a machine without
  controllers: it would play force feedback on a real wheel), a broken
  input let go, a drop that doesn't wait for live senders, the two feeds.
- `scripts/wine-test --target x86_64-pc-windows-gnu -p rea-launcher-native
  --features group` runs the job-object tests under Wine: the leader's
  first child is held by the job, `finish` ends what the leader left,
  `kill_under` spares a process started before the session, and the polite
  stop closes a window that saves first (`terminate`, `supervise::run`);
  unit tests: a process is ended only at its exact creation time, a
  dropped group without a job ends its game, a big job's ids are all
  listed, a stale window handle is left alone.

## Migration

v0.19.0: Windows builds of `sdl3-sys` now enable `sdl-audio` at compile time
so SDL 3.4.22's CMake keeps `SDL_DIRECTX=ON` (`HAVE_DINPUT_H`), compiling in
`SDL_JOYSTICK_DINPUT` and `SDL_HAPTIC_DINPUT` and linking `dinput8.dll`
(`Sdl::init` still starts only joystick, gamepad, haptic and event subsystems).
Fixes the v0.17.0 regression where DirectInput wheels such as the Moza R3 were
not detected on Windows (`CHANGELOG.md`,
rea-teknoparrot-initial-d-series#53).

v0.17.0: `sdl` moved from dynamically linked SDL2 (`sdl2 0.38`) to
statically linked SDL 3.4.22 (`sdl3-sys 0.7.4+SDL-3.4.22`), with dynamic
`libusb-1.0` loading so USB bulk-endpoint controllers (Nintendo Switch 2
Pro Controller, `057e:2069`) initialise over USB
(rea-teknoparrot-initial-d-series#32). `Device::instance`,
`Haptic::instance()` and `policy::Retry` now use `u32` (`SDL_JoystickID`).
Native launchers drop `libsdl2-dev`, `libSDL2-2.0.so.0`, `SDL2.dll` and
`build-launcher.sh sdl2`, install `cmake pkg-config libudev-dev
libusb-1.0-0-dev` on Linux runners (plus `g++-mingw-w64-x86-64 cmake` on
Ubuntu runners cross-compiling `x86_64-pc-windows-gnu`), and ship
`dist/sdl3/libusb-1.0.dll` + `dist/sdl3/libusb-COPYING.txt` (built by
`build-launcher.sh windows`) in
Windows packages (`THIRD_PARTY.md` credits SDL 3.4.22 under Zlib and
`libusb 1.0.30` under LGPL-2.1-or-later). `feeder` also gains focus-gated
keyboard driving (`InputService::set_key_map`, `rea_launcher::wheel::KeyMap`)
and feeds `frame.controls.steer` into `GameShaper::shape_with_steer` for
250 Hz direct-drive velocity damping (`CHANGELOG.md`,
rea-teknoparrot-initial-d-series#34, rea-teknoparrot-sega-series#6).

Unreleased: when a pad drives, the feeder plays the game's vibration
(`wal` output 3, scaled by `Tuning::ffb_gain`) as the pad's rumble and
lets go of the wheel's force feedback; until now it went to the wheel's
haptic path, which a pad can't open, so pads never rumbled. Wheels are
unchanged. Nothing to do in a hub; verify by feeling a game's vibration on
a pad (`CHANGELOG.md`, rea-launcher-sdk#7).

Unreleased: `feeder::WheelInfo` has a `path` field (SDL's device path);
a launcher that builds one itself adds it (`CHANGELOG.md`).

Unreleased: `feeder::Tuning` has `shaping` and `direct_drive_shaping`;
a game's own forces are slew-limited over a damper and friction floor
(0.30 damper on direct-drive bases) once it sends any. A hub that builds
`Tuning` field by field adds `..Tuning::default()`; `Shaping::NONE`
keeps the old pass-through (`CHANGELOG.md`, rea-teknoparrot-sega-series#6).

v0.10.0: `group`, `supervise` and `feeder` are new, behind features of
their own; nothing changes for a launcher that doesn't turn them on. A
TeknoParrot hub replaces its `proc.rs`, `win32.rs`, the run loop of
`session.rs` and `input.rs` with them; what its players see change: a
killed launcher takes its whole Linux session along (Wine's processes
too: a small sentinel shell started with the session kills every tagged
process once the launcher is gone, each one's tag read again right before
its kill; one that ends early is a `# …` warning in the session log; the
tag's value must be unique per session, the runtime folder under the
instance lock), a stop on Windows asks
Flycast and Dolphin to close their windows (they save), and the game
window of a loader's child (windowsarcadeloader, OpenParrotLoader64), instead of waiting
8 s and ending them, `--no-input` keeps windowsarcadeloader's input open
(it quit at once), the force feedback is released when the game's input
breaks, a failed job attach is a `# …` warning in the session log instead
of a failed start, the leftover count leaves out zombies, a script's
line is written every 200 ms too, not only on a change, and a run without
a feed logs windowsarcadeloader's `out` lines.

New in v0.8.0; nothing to migrate. rea-rad-mobile moves onto it by
replacing `child.rs` and `input/{sdl,haptic}.rs`. Behaviour that changes
for its players: a Logitech or Thrustmaster *pad* is a pad now (it was a
900° wheel), pad rumble is refreshed every 50 ms instead of every tick, a
device that refuses force feedback is retried every 5 s instead of every
tick, `Device::rumble` takes `&mut self` and no duration, and the hint
`SDL_JOYSTICK_HIDAPI_WHEELS` (not an SDL2 hint) is no longer set.
