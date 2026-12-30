# Changelog

All notable changes to rea-launcher-sdk. Versions are git tags; launchers
pin one (`tag = "vX.Y.Z"` in Cargo.toml, `@vX.Y.Z` for the reusable
workflows, `sdk/VERSION` for the vendored files). Every change a launcher
must act on is a bullet in its release's `### Migration` section (first in
the release), saying what to do and how to verify it; `sdk-bump` and the
`sdk-update` pull requests copy that section.

## [Unreleased]

## [0.21.1] - 2026-12-30

### Fixed

- `rea-launcher-native` (`sdl`): refresh joystick and gamepad axes right
  after opening devices in `Devices::scan` so Windows DirectInput8 wheels
  report their resting pedal positions immediately instead of reading all
  zeros on the initial scan (rea-teknoparrot-initial-d-series#57).
- `rea-launcher-native` (`feeder`): populate missing gas or brake pedals
  incrementally from resting axes without overwriting already-bound
  pedals, custom steering axes, or saved `wheel.ini` bindings when axes
  wake up across multiple DirectInput polls or a saved profile lacks pedal
  entries (rea-teknoparrot-initial-d-series#57).

## [0.21.0] - 2026-12-27

### Migration

- **Hub launchers using `rea_launcher_native::feeder::Tuning`**: the struct
  gained `pub ffb_invert: bool` (default `false`). Callers using
  `..Tuning::default()` keep compiling with no change; hubs with a force
  feedback setting can expose an `invert_ffb` toggle and forward it to
  `Tuning::ffb_invert`.

### Added

- `rea_launcher_native::feeder::Tuning::ffb_invert`: flips the sign of the
  shaped constant force channel (for wheel bases or Windows DirectInput
  drivers whose force polarity is reversed, such as the Thrustmaster T300RS
  in rea-teknoparrot-sega-series#17) while leaving unsigned hardware damper,
  friction and pad rumble untouched.
- `rea-launcher-ui` (`hub`, Settings page): automatically compacts row height
  when a hub has more than nine settings rows so up to twelve rows fit inside
  the 720-line canvas without overlapping the footer.

### Fixed

- `rea_launcher::wheel::known`: corrected Thrustmaster T300RS (`044f:b66e`)
  default shift paddle indices to `(1, 0)` (DirectInput button 2 = right
  paddle / shift up, button 1 = left paddle / shift down;
  rea-teknoparrot-sega-series#17).
- `rea-launcher-ui` (`hub`): rendered the running and error overlays in
  `egui::Order::Foreground` areas so background hub buttons underneath never
  steal clicks from `OK` or `Stop`, and skipped a `Support::Blocked` first
  game on startup so Windows hubs open on a playable game instead of a
  Linux-only title whose wheel settings are locked
  (rea-teknoparrot-sega-series#17).

## [0.20.0] - 2026-12-22

### Migration

- **Every launcher: declare where the game comes from (new
  `launcher-check` rule `get-game`).** Who: all launchers. Why: a player
  without the game searches its name and lands on malware; the launcher
  is the one place that knows the legitimate sources. The rule is an
  error on this version, a warning on older ones. Do: record the
  owner-checked sources as a `&[rea_launcher::sources::Source]` table
  (label, url, note), draw them with `rea_launcher_ui::sources::row`
  where a copy-less player looks (the Play tab's "no game found" state),
  and print them from a `--get-game` action flag — or, when there is
  nothing legitimate to link (arcade dumps), waive it with a reason in
  `.rea-check-waivers`. Verify: `sdk/scripts/launcher-check` passes
  clean; a window test finds the link buttons.
- **Launchers that adopt `rea-launcher-torrent`** (the BitTorrent
  fallback and sharing): copy the SDK's `.cargo/audit.toml` next to your
  `deny.toml` (three advisory ignores, reasons inside) or your
  `cargo audit`/`cargo deny` checks fail; pin only `udp://` or `http://`
  announce URLs in the `.torrent` (the engine is built without TLS);
  bundle `rea-seed` (build it with `cargo build -p rea-launcher-torrent
  --bin rea-seed`) beside the launcher when the package carries a
  torrent; and record game data on the swarm as a dated owner decision
  (the DRM-exception pattern: `AGENTS.md`, `RESEARCH.md`, the waiver
  line). Draw the two buttons with `download_row_with` and the sharing
  setting with `seed_row`; nothing else in your window has to change —
  a launcher that keeps `download_row` compiles and behaves as before.
  Verify: host tests plus `sdk/scripts/wine-test` cover the swarm on
  loopback; the packaging smoke tests see the new files in the
  allowlist.

- `rea-launcher::sources`: the curated "Get the game" links a launcher
  records (label, url, note), validated (https, no credentials) and
  printed for `--get-game`; `rea_launcher_ui::sources::row` draws them
  as link buttons.
- `rea-launcher-torrent` (new crate, opt-in): BitTorrent over
  [librqbit](https://github.com/ikatson/rqbit) — pinned `.torrent`
  files (`Torrent`, `create`), a `Swarm` engine tied to the launcher's
  lifetime, and the headless `rea-seed` seeder (also
  `--create-torrent`, the packaging-time pin builder). The window's
  download kit gains `download_row_with` (Download beside "From other
  players", returning `RowAction`), `DownloadState::FromPlayers` and the
  sharing row (`seed_row`) — all additive, so a launcher with one source
  keeps calling `download_row` untouched. librqbit is built without TLS.
  See docs/playbooks/community-components.md, "The swarm".
- `rea-seed` creates torrents from the command line for packaging; the
  swarm suite runs under Wine on the i686 Windows target.
- The scaffold (`scripts/new-launcher`) now ships the sources pattern: a
  `src/sources.rs` placeholder for the owner to fill in, the Play tab's
  row when no game is found, and `--get-game` — so a new launcher passes
  `launcher-check`'s `get-game` rule from its first commit.

## [0.19.0] - 2026-12-22

### Migration

- **Native SDL3 launchers on Windows (`Initial D`, `Sega`, `Wangan`): bump to
  `v0.19.0` to restore DirectInput8 wheel detection and force feedback, and
  optionally expose cabinet `Test` and `Service` buttons on the Controls page**
  (rea-teknoparrot-initial-d-series#53, rea-teknoparrot-initial-d-series#54).
  Who: Initial D, Sega and Wangan hub launchers. Do:
  1. Bump `rea-launcher-sdk` to `v0.19.0` so Windows builds of `sdl3-sys`
     compile `SDL_JOYSTICK_DINPUT` and `SDL_HAPTIC_DINPUT` and link `dinput8`.
  2. Optionally replace `Bindings::load` / `Bindings::new` with
     `Bindings::load_with_unbound` / `Bindings::with_unbound` passing
     `&[Button::Test, Button::Service]` so players can remap cabinet operator
     test and service buttons to wheel buttons, USB button boxes, or spare pad
     inputs on the Controls page, and update the Controls page AccessKit
     snapshots if those two rows are added.
  Verify: `sdk/scripts/launcher-check`, host tests, and
  `sdk/scripts/wine-test --target x86_64-pc-windows-gnu` pass.

### Added

- `rea_launcher::hub::bindings::Bindings::{with_unbound, from_cfg_with_unbound, load_with_unbound}`:
  exposes extra cabinet buttons that have no default 10-button pad binding
  (such as `Test` and `Service`) as `"-" ` rows on the Controls page so players
  can bind them to wheel buttons, auxiliary USB button boxes, or spare pad
  inputs (rea-teknoparrot-initial-d-series#54).
- `rea-launcher-ui` (`hub`, Controls page): scales the two-column binding card's
  row count (`c.layout.len().div_ceil(2).max(6)`) and row spacing when a hub has
  13 or 14 layout rows, keeping every row inside the two columns without
  overflowing onto the live-input card at `1280x720` or `1280x800`
  (rea-teknoparrot-initial-d-series#54).

### Fixed

- `rea-launcher-native` (`sdl` and `feeder` features on Windows): enabled
  `sdl3-sys/sdl-audio` on `cfg(windows)` so SDL 3.4.22's CMake keeps
  `SDL_DIRECTX=ON` (`HAVE_DINPUT_H`), compiling in `SDL_JOYSTICK_DINPUT` and
  `SDL_HAPTIC_DINPUT` and linking `dinput8.dll` (`Sdl::init` still starts only
  joystick, gamepad, haptic, and event subsystems). Fixes the `v0.17.0`
  regression where DirectInput wheels such as the Moza R3 were invisible on
  Windows (`No controller found`) and had no DirectInput force feedback
  (rea-teknoparrot-initial-d-series#53).

## [0.18.1] - 2026-12-21

### Fixed

- `rea_launcher::wheel::known::WheelButtons`: added `WheelButtons::THRUSTMASTER`
  for Thrustmaster wheels (`044f:*`), mapping `A`, `B`, `X`, `Y`, `Back` and
  `Start` to DirectInput buttons `5`, `2`, `4`, `3`, `6` and `7` so face and
  menu actions no longer collide with the shift paddles on buttons `0` and `1`
  (rea-outrun-2006#14).
- `rea_launcher::wheel::rig::joystate2`: normalized centred `0x0000FFFF`
  (`LOWORD(dwPOV) == 0xFFFF`) DirectInput hat readings to `u32::MAX` and fell
  back to `rgdwPOV[1..4]` when `rgdwPOV[0]` is centred (rea-outrun-2006#14).

## [0.18.0] - 2026-12-20

### Migration

- **TeknoParrot hub launchers (`Initial D`, `Sega`, `Wangan`): pass Linux game
  environment variables through `gamescope::CommandLine::argv_with_env`, scrub
  host proxy variables on spawned game sessions with
  `session::scrub_proxy_env`, and match container output ownership to `/src`**
  (rea-teknoparrot-initial-d-series#48, rea-teknoparrot-initial-d-series#49).
  Who: Initial D, Sega and Wangan hub launchers. Do:
  1. On Linux, pass `plan.game.env` (`LD_LIBRARY_PATH`, `XDG_*`, `WINE`, etc.)
     to `CommandLine::argv_with_env` instead of setting it on the outer
     `gamescope` process, where `cap_sys_nice=eip` (`AT_SECURE=1` on CachyOS,
     Arch, SteamOS and Fedora) or a setuid `bwrap` strips `LD_LIBRARY_PATH`.
  2. Call `rea_launcher::session::scrub_proxy_env(&mut cmd)` on spawned game
     session commands so child C runtimes (`ucrtbase` / static UCRT `_environ`,
     read by Unreal Engine 4's `libcurl`) never inherit `HTTP_PROXY`,
     `HTTPS_PROXY` or `ALL_PROXY` from the host user environment.
  3. In Docker/Podman component build scripts (`lindbergh`), copy all runtime
     libraries inside the container before fixing ownership and match `/out`
     to `stat -c '%u:%g' /src` instead of passing `-e OWNER=$(id -u):$(id -g)`
     (`launcher-check` rule `container-chown`).
  Verify: `sdk/scripts/launcher-check`, host and `x86_64` Windows Wine tests,
  and golden `command-lines.txt` snapshots pass.

### Added

- `rea_launcher::gamescope::CommandLine::argv_with_env`: passes per-game
  environment variables inside `bwrap` (`--setenv KEY VALUE`) when bubblewrap
  runs, or in the inner `env` command after `gamescope --` when bubblewrap is
  absent, keeping 32-bit `LD_LIBRARY_PATH` entries out of 64-bit `gamescope`
  and `bwrap` and preventing `AT_SECURE=1` dynamic-linker scrubbing
  (rea-teknoparrot-initial-d-series#49).
- `rea_launcher::session::{PROXY_ENV_VARS, scrub_proxy_env}`: strips inherited
  `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and `FTP_PROXY` variables (both
  cases) and sets `NO_PROXY=*` (`no_proxy=*`) on a child game session
  `std::process::Command` before process creation
  (rea-teknoparrot-initial-d-series#48).
- `scripts/launcher-check` (`container-chown`, from `v0.18.0`): flags build
  scripts that pass host `$(id -u):$(id -g)` into a container for `chown -R`,
  which maps to subuid `100999` under rootless Podman
  (rea-teknoparrot-initial-d-series#49).

## [0.17.1] - 2026-12-19

### Fixed

- `rea-launcher-dinput` (`IDirectInputDevice8A::SetCooperativeLevel`):
  requesting `DISCL_EXCLUSIVE` or `DISCL_FOREGROUND` with a null or invalid
  `HWND` now returns `E_HANDLE` (`0x80070006`) instead of `DI_OK`, and a later
  `DISCL_NONEXCLUSIVE | DISCL_BACKGROUND` call with a null window no longer
  clears an already-registered game window on the shared rig. Games that probe
  DirectInput in static initializers before creating their window (such as
  *SEGA Rally Revo*) now release the early probe and re-open the wheel with
  their real `HWND` in exclusive force-feedback mode instead of staying stuck
  in shared mode with the wheel's desktop centring spring active
  (rea-sega-rally-revo#11).
- `rea-launcher-dinput` (`Effect::for_wheel`, `IDirectInputEffect::SetParameters`):
  effects created with `dwDuration = 0` are now created on the physical wheel
  with `INFINITE` (`0xFFFF_FFFF`) duration (while `GetParameters` still
  answers `0` to the game and `keep_alive` treats them as continuous), and
  `DIEP_DIRECTION` / `DIEP_AXES` updates omit `DIEP_ENVELOPE` unless the
  effect carries or just cleared an envelope. Drivers such as Logitech G HUB
  no longer expire zero-duration `ConstantForce` and `Sine` effects started
  once with `Start(INFINITE, 0)` and updated every frame in place
  (rea-sega-rally-revo#11).

## [0.17.0] - 2026-12-19

### Migration

- **`rea-launcher-native` (`sdl` and `feeder` features) moved from dynamically
  linked SDL2 (`sdl2 0.38`) to statically linked SDL 3.4.22
  (`sdl3-sys 0.7.4+SDL-3.4.22`) with dynamic `libusb-1.0` loading**
  (rea-teknoparrot-initial-d-series#32). `sdl::Device::instance`,
  `sdl::Haptic::instance()` and `policy::Retry` now use `u32`
  (`SDL_JoystickID`), and `packaging/sdl2.pins` (`build-launcher.sh sdl2`) is
  replaced by `packaging/sdl3.pins` (`build-launcher.sh libusb`). Who:
  Initial D, Sega, Wangan, Nintendo and Rad Mobile launchers. Do:
  1. Replace `libsdl2-dev` in Linux CI and AppImage build steps with
     `cmake pkg-config libudev-dev libusb-1.0-0-dev` (plus
     `g++-mingw-w64-x86-64 cmake` on Ubuntu runners cross-compiling
     `x86_64-pc-windows-gnu`), and drop `libSDL2-2.0.so.0`,
     `SDL2-copyright.txt` and `build-launcher.sh sdl2`.
  2. In Windows packaging (`build-launcher.sh windows`), ship
     `dist/sdl3/libusb-1.0.dll` beside the executable and
     `dist/sdl3/libusb-COPYING.txt` under `licenses/`, update the package
     allowlists, and credit SDL 3.4.22 (Zlib) and `libusb 1.0.30`
     (LGPL-2.1-or-later, dynamically loaded via `LoadLibrary`) in
     `THIRD_PARTY.md` and `SOURCES.txt`.
  3. Optionally call `InputService::set_key_map(KeyMap::from_cfg(...))` when
     loading `controls.cfg` so players can override default `key_*` bindings
     (rea-teknoparrot-initial-d-series#34).
  Verify: `sdk/scripts/launcher-check`, Linux and MinGW `x86_64` builds,
  `sdk/scripts/wine-test --target x86_64-pc-windows-gnu`, and package
  allowlist checks all pass.

### Added

- `rea_launcher::wheel::keyboard` (`Key`, `KeyState`, `KeyMap<B>`,
  `KeyboardDriver`) and `rea_launcher_native::{keyboard, feeder}`:
  focus-gated keyboard driving across all `feeder`-driven arcade hubs
  (Initial D, Sega, Wangan and Nintendo), with a smooth digital-to-analog
  steering ramp, fast counter-steering, auto-centring, conflict-free
  `Arrows` + `WASD` arcade defaults, and optional `key_*` overrides in
  `controls.cfg` via `InputService::set_key_map`. Keys are read only while a
  supervised session is running and owns keyboard focus (`GetForegroundWindow`
  PID check on Windows; `dlopen("libxcb.so.1")` on Linux, gated to private
  inner `gamescope` XWayland displays or `_NET_WM_PID` on shared X11
  displays) (rea-teknoparrot-initial-d-series#34).
- `rea_launcher_native::supervise::Feed::tick_group`: passes the running
  `Group` to a feed on each poll (defaulting to `Feed::tick`).
- `scripts/launcher-check` (`sdl3-packaging`, from `v0.17.0`): flags stale
  top-level `SDL2.dll` / `libSDL2-2.0.so*` entries and missing
  `libusb-1.0.dll` in Windows package allowlists of `rea-launcher-native`
  SDL3 hubs.

### Changed

- `rea_launcher_native::sdl` now builds and statically links SDL 3.4.22
  (`sdl3-sys 0.7.4+SDL-3.4.22`, pure C, Zlib licence) with `SDL_HIDAPI_LIBUSB`
  enabled for dynamic `libusb-1.0` loading on Linux (`libusb-1.0.so.0`) and
  Windows (`libusb-1.0.dll`, pinned in `packaging/sdl3.pins` at `v1.0.30`),
  bringing native SDL3 gamepad support including the Nintendo Switch 2 Pro
  Controller (`057e:2069`) over USB (rea-teknoparrot-initial-d-series#32).

### Fixed

- `rea_launcher::ffb::{Shaping, GameShaper}` and `rea_launcher_native::feeder`:
  added 250 Hz software steering-velocity damping (`Shaping::velocity_damping`,
  `0.14` on `Shaping::DIRECT_DRIVE`), a 3 % centre ramp
  (`Shaping::center_deadband`) for quantised 15-step arcade drive-board bytes,
  a `0.35` hardware damper with a 50 % minimum damper floor on direct-drive
  bases, and live `frame.controls.steer` wiring through
  `GameShaper::shape_with_steer`. Direct-drive wheel bases now settle cleanly
  in games that close their own delayed centring loop (such as Daytona
  Championship USA and SEGA Rally 3) even when the OS or wheel driver ignores
  `SDL_HAPTIC_DAMPER` (rea-teknoparrot-sega-series#6).

## [0.16.0] - 2026-12-19

### Migration

- **`launcher-check`'s `known-folders` rule now fails a launcher that joins
  `USERPROFILE` or `PUBLIC` with `"Documents"` or `"Saved Games"`** instead
  of calling `rea_launcher_win32::known_folder::{documents,
  public_documents, saved_games}`. On Windows 11 with OneDrive Known Folder
  Move, `FOLDERID_Documents` (`CSIDL_PERSONAL`) lives under
  `%USERPROFILE%\OneDrive\Documents` while `%USERPROFILE%` does not change,
  so a launcher that built `%USERPROFILE%\Documents` wrote its configuration
  where `shell32` games never read it (rea-sega-rally-revo#14). Who: SRR,
  DiRT, CMR1, CMR3 and OutRun 2006 as of 2026-12-19. Do: replace
  `USERPROFILE`/`PUBLIC` path joins for `Documents` and `Saved Games` with
  `rea_launcher_win32::known_folder::{documents, public_documents,
  saved_games}` (using `legacy_documents()` only to carry over a file an
  older launcher wrote). Verify: `sdk/scripts/launcher-check` has no
  `known-folders` error, and `sdk/scripts/wine-test` passes.
- **Linux hubs running inside an outer gamescope session (SteamOS / Steam
  Deck Gaming Mode)** should pass `!headless && !gamescope::in_gamescope()`
  to `gamescope::CommandLine::argv_for` so they do not start a nested
  `gamescope` under `ENABLE_GAMESCOPE_WSI=1` and trigger the Vulkan WSI
  `CreateSwapchainKHR: Creating swapchain for non-Gamescope swapchain` popup
  (rea-teknoparrot-initial-d-series#46). Who: Initial D, Sega and Wangan
  hubs. Do: replace `line.argv(program, args)` with
  `line.argv_for(headless || !gamescope::in_gamescope(), program, args)` in
  `session.rs`. Verify: unit test with `GAMESCOPE_WAYLAND_DISPLAY=gamescope-0`
  confirms `argv[0]` is `env` (keeping `NO_WSI`, `bwrap` and `taskset`)
  rather than `gamescope`.

### Added

- `rea_launcher_win32::known_folder`: `documents`, `legacy_documents`,
  `public_documents` and `saved_games` (`SHGetKnownFolderPath` ->
  `SHGetFolderPathW` -> `USERPROFILE`/`PUBLIC` fallback), plus pure
  `documents_from_env`, `public_documents_from_env` and
  `saved_games_from_env` helpers and `launcher-check` rule `known-folders`
  (rea-sega-rally-revo#14).
- `rea_launcher::gamescope::in_gamescope` (`in_gamescope_from`) and
  `CommandLine::argv_for(use_gamescope, program, args)` so native Linux hubs
  skip a nested `gamescope` inside SteamOS Gaming Mode while keeping
  `NO_WSI`, bubblewrap read-only library binds and `taskset`
  (rea-teknoparrot-initial-d-series#46).
- `rea_launcher::wine::SDL_MAPPED`: winebus baseline with `DisableHidraw=1`,
  `DisableInput=1`, `Enable SDL=1` and `Map Controllers=1` so `winexinput.sys`
  exposes SDL gamepads to XInput games and wrappers such as
  `OutRun2006Tweaks` and Xidi (rea-outrun-2006#11).
- `rea_launcher::hub::HubConfig::remove_library(&mut self, dir)` matching
  either the stored path or its resolved absolute path
  (rea-teknoparrot-sega-series#13).
- `AGENTS.md` and `docs/STANDARDS.md` now explicitly require checking
  sibling `rea-*` launchers for every bug fix and placing shared fixes in
  `rea-launcher-sdk` first.

### Fixed

- `rea_launcher::wheel::known::direct_drive` now includes Logitech's RS50
  direct-drive wheel base (`046d:c276`, `"RS50 Base for PC"`), and
  `rea_launcher::wheel::rig` (`rig::profile` and `RestWatch::see_for`, used
  by `rea-launcher-dinput`) picks `lY` (1) and `lRz` (5) for accelerator and
  brake on Logitech DirectInput wheels even when rim dual-clutch paddles on
  `lRx` (3) and `lRy` (4) also rest at `+32767` (rea-outrun-2006#7).

## [0.15.3] - 2026-12-14

### Fixed

- `scripts/private-audio.sh`'s `privaudio_stop` left the private PipeWire,
  wireplumber and pipewire-pulse running: each was started through a shell
  function and `setsid`, so the recorded PID was a short-lived wrapper. Each
  server is now started directly, and the test checks that the servers
  themselves are gone.

## [0.15.2] - 2026-12-14

### Added

- `scripts/private-audio.sh` (vendored as `sdk/scripts/private-audio.sh`):
  source it in a headless game-run harness for a private PipeWire with one
  null sink. It clears the inherited `PULSE_SERVER`, names the private socket
  in every `pactl` call, aborts unless `pactl info` reports that socket, and
  switches off wireplumber's device monitors. A probe that set this up by
  hand inside the gaming distrobox reached the owner's desktop server and
  made its null sink the default output (2026-12-14). STANDARDS "Headless by
  default" now requires it.

## [0.15.1] - 2026-12-14

### Added

- `launcher-check` rule `wal-payloads` (an error from v0.15.1): a package
  allowlist that ships windowsarcadeloader's whole payload or systemprofiles
  set by wildcard. Microsoft Defender deleted two hubs' Windows zips for it
  (Trojan:Win32/Suschil!rfn); STANDARDS "Antivirus" now says to ship only
  the payloads and profiles a hub's games load.

### Fixed

- `rea-play.sh` warns on stderr when `REA_GAMESCOPE_HEADLESS` comes from the
  environment, where it is ignored: a smoke test that exported it (without
  setting it, with `REA_TEST=1`, after sourcing) got gamescope's real
  backend, DRM on a bare session, instead of a headless one.

## [0.15.0] - 2026-12-14

### Migration

- **`launcher-check`'s `watch-pins` rule now fails a watch pattern that
  names the pinned version** (`innoextract-1.9-windows.zip`,
  `pcsx2x6-v0.2.22-windows-x64-Qt.7z`): it matches nothing once the next
  version ships, and the watch opens a "no asset matching" issue instead
  of reporting the update (rea-teknoparrot-wangan-series#16, #17). It also
  fails an unknown word after the pattern. Who: CMR3, CMR04, CMR2005
  (innoextract) and Wangan (pcsx2x6) as of 2026-12-14. Do: put a `*` where
  the version is (`innoextract-*-windows.zip`). Verify:
  `sdk/scripts/launcher-check` has no `watch-pins` error.

### Added

- `upstream-watch.yml`: a watch list line may end in `skip=GLOB` words
  (repeatable, `*` wildcards, any case). Releases whose tag or title
  matches are passed over and the newest other release is compared, so a
  release candidate published as an ordinary release (Kron4ek's Wine
  12.0-rc2, rea-teknoparrot-wangan-series#15) or a build its author
  withdrew in the title (GE-Proton11-18 "bugged, do not use",
  rea-teknoparrot-initial-d-series#44) no longer opens an issue. The run
  summary lists the releases passed over. Opt-in: lines without `skip=`
  behave as before. Needs this SDK version: older watches read the extra
  word as part of the pattern.

### Changed

- `upstream-watch.yml`: a release that uploads no files at all (a
  source-only release such as librashader-v0.12.1,
  rea-teknoparrot-sega-series#11) is a warning in the run summary instead
  of a "no asset matching" issue; there is nothing to adopt yet. A release
  with files, none of them matching, still opens the issue.

## [0.14.2] - 2026-12-14

### Migration

- A launcher that compares a digest of an exe patched by
  `rea_launcher::pe::edit::add_import` (directly or through
  `rea-launcher-dinput` / `rea-launcher-close-hook`) sees new bytes: the
  caller-placed `FirstThunk` table is now seeded on disk and a missing IAT
  directory is filled in. A caller-placed table in a section's zero-filled
  tail past `SizeOfRawData` is now refused with `EditError::Outside`.
- Hubs that drive with a pad now send the game's vibration to the pad's
  rumble instead of the haptic device; nothing to change in the launcher.

### Fixed

- `rea_launcher_native::feeder`: a pad driving now rumbles with the
  game's vibration (windowsarcadeloader output 3, at the player's force
  feedback strength). The input thread sent every game's force to
  `Devices::force_feedback`, the wheel's haptic path, since the feeder
  first shipped (v0.10.0); a pad has no constant force, so SDL's haptic
  refused it and `Device::rumble` was never called. A pad now lets go of
  the wheel's force feedback and rumbles; a wheel (or any device that is
  not a pad) keeps the v0.14.0 shaped force feedback, and a pad that was
  rumbling stops when a wheel or another pad takes over, the game ends or
  no device drives (rea-launcher-sdk#7). Reaches the TeknoParrot hubs by
  an SDK bump.
- `rea_launcher::pe::edit::add_import` now populates `DataDirectory[12]`
  (`IMAGE_DIRECTORY_ENTRY_IAT`) with the span of existing read-only
  `FirstThunk` arrays when `DIR_IAT` was `(0, 0)`, fixing an immediate
  `0xC0000005` crash inside Windows 11 `ntdll!LdrpSnapModule` when moving
  `DIR_IMPORT` out of `.rdata` on executables such as `OutRun2006Tweaks`'s
  `OR2006C2C.exe` (rea-outrun-2006#7).
- `rea_launcher::pe::edit::add_import` now writes the unbound hint/name RVAs
  into a caller-placed `FirstThunk` table (`Some(iat_rva)`) on disk so
  Windows 10 and 11 `ntdll!LdrpMapAndSnapDependency` does not skip loading
  `cmrhooks.dll` when `FirstThunk[0]` was zero (rea-colin-mcrae#7,
  rea-colin-mcrae#14).
- `add_import` takes `DataDirectory[12]` as missing whenever its address
  is 0, as the loader does (`RtlImageDirectoryEntryToData` ignores the
  size), so a directory of `(0, size)` no longer hides read-only address
  tables. Tests now also cover an IAT directory the linker declared (kept,
  no section flag changed), read-only tables in two sections (both made
  writable), and a caller-placed table holding exactly the name table's
  entries on PE32 and PE32+. A caller-placed table must now lie in its
  section's file bytes (it is written on disk); one in the zero-filled
  tail past `SizeOfRawData` is refused with `EditError::Outside`.
- `rea_dinput` (`rea-launcher-dinput`) now opens `rea_wheel.log` on entry to
  `DirectInput8Create` before forwarding to the downstream DLL, so early
  pass-through or downstream failures are recorded when `wheel_log = on`
  (rea-outrun-2006#7). A Wine test (`a_passed_through_create_is_logged`) checks
  that a game asking for `IDirectInput8W` gets a log saying it was passed
  through.

## [0.14.1] - 2026-12-07

### Fixed

- `rea_launcher_win32::process::Launch` now retries `CreateProcessW` once
  with `__COMPAT_LAYER=RunAsInvoker` (`rea_launcher::env::compat_layer_as_invoker`,
  keeping non-admin flags such as `HIGHDPIAWARE` and dropping `RUNASADMIN`)
  when Windows refuses to start the child with `ERROR_ELEVATION_REQUIRED`
  (os error 740). If elevation is still demanded (for example because
  `RUNASADMIN` is set on the executable in `AppCompatFlags\Layers`), the
  error names `"Run this program as an administrator"` in `Properties ->
  Compatibility` (rea-colin-mcrae#12).
- `scripts/launcher-check` (`watch-pins`) now verifies that each pattern in
  `packaging/upstream-watch.txt` matches the pinned release filename and
  keeps any platform or architecture token (`windows`, `win64`, `linux`,
  `x86_64`, `amd64`, etc.), catching patterns that would match another
  platform's upload first (rea-teknoparrot-initial-d-series#36).
- `rea-launcher-ui`: replaced the 30 ms wall-clock race in
  `hub::tests::a_rescan_during_a_scan_runs_after_it` with an explicit scan
  latch so heavy parallel test runs do not finish the scan before the
  in-flight assertion.
- `shell/tests/supervision.sh`: used a synthetic PID above Linux `pid_max`
  so the `REA_PROC` check never collides with a live host process.

## [0.14.0] - 2026-12-06

### Migration

- **`rea_launcher_native::feeder::Tuning` has two new fields, `shaping`
  and `direct_drive_shaping`, and a game's own force feedback is now
  shaped by default** (rea-teknoparrot-sega-series#6). Who: every hub
  that feeds a game (`Feeding`): Sega, Initial D, Wangan and Nintendo.
  What changes for players: once the game has sent force feedback, its
  constant force is slew-limited (16 full scales a second) and a damper
  and friction are always under it (the game's own when stronger): 0.05
  and 0.04 on geared and belted wheels, 0.30 and 0.04 on direct-drive
  bases, scaled with the strength. A game that sends none (no motor)
  gets nothing added; Dolphin's synthetic force feedback is not touched
  (the `Wire::force` override replaces the game's). Do: a launcher that
  builds `Tuning` field by field adds `..Tuning::default()` (or sets both
  fields; `ffb::Shaping::NONE` keeps the old pass-through). Verify: the
  launcher builds; on a wheel, a game's centring still pulls to the
  centre, a little heavier.
- **`rea_launcher_native::feeder::Wire::output` now returns `bool`**
  (whether the line was force feedback; the default returns
  `Ffb::apply`'s answer). Who: a launcher that overrides `output` (none of
  the four hubs does). Do: return whether the line changed the force
  feedback state. Verify: the launcher builds.

### Fixed

- A game that centres the wheel itself (SEGA Rally 3, Daytona
  Championship USA through windowsarcadeloader) no longer rocks a
  direct-drive base from lock to lock: the hubs played its forces as a
  bare constant force, a spring tens of milliseconds late with no
  damping, which oscillates at any strength (`ffb::{Shaping,
  GameShaper}`, `feeder::Tuning::shaping_for`; a plant model in `ffb`'s
  tests shows the loop rocking unshaped at 25–200 % and settling shaped,
  with up to 60 ms more latency) (rea-teknoparrot-sega-series#6).

## [0.13.0] - 2026-12-06

### Migration

- **`rea_launcher_native::feeder::WheelInfo` has a new field, `path`**
  (the OS device path SDL reports). Who: a launcher that builds a
  `WheelInfo` itself (a test fixture); one that only reads it changes
  nothing. Do: add `path: String::new()` (or the device's path). Verify:
  the launcher builds.
- **`rea_launcher_native::feeder::Tuning` has a new field,
  `direct_drive_gain`, and direct-drive bases get half the game's force
  feedback by default** (rea-teknoparrot-sega-series#6). Who: every hub
  that feeds a game (`Feeding`). What changes for players: on a
  direct-drive base (`wheel::known::direct_drive`) the game's forces play
  at `direct_drive_gain` (50 %) **instead of `ffb_gain`**. Do: a launcher
  with no strength setting of its own (its `ffb_gain` is always 1.0) can
  keep `..Tuning::default()`. A launcher whose player can set a strength
  must set `direct_drive_gain: None` whenever the player set one, or that
  strength is ignored on direct-drive bases (`..Tuning::default()` alone
  silently fills in `Some(0.5)`); only an unset strength keeps
  `Tuning::default().direct_drive_gain`. Verify: the launcher builds; a
  test that a player's strength reaches `Tuning::gain_for` on a CSL DD
  (`0eb7:0020`); its README tells direct-drive owners about the default.
- **The DirectInput wheel layer (`rea-launcher-dinput`) now reads pedals
  it used to miss** (rea-launcher-sdk#5). Who: CMR3, CMR04, CMR2005,
  OutRun 2006. What changes for players:
  - When `rea_wheel.ini` has no calibration for the wheel's model, the
    shared `wheel.ini` that the hubs and rea-rad-mobile's wizard write is
    used (`HubPaths::shared_wheel_files`), renumbered from SDL's axis
    numbers to the layer's, with its calibrated rest and peak (a CSL DD's
    accelerator stopping at -21488 reads as floored). On Linux, under
    Wine, that is the Linux `~/.local/share/rea/wheel.ini`, reached
    through `Z:` from `REA_HOST_DATA_HOME`, which `shell/rea-play.sh` now
    exports. The launcher's own calibration still wins.
  - Without any calibration, the pedals are guessed from where they
    rest, and a rest counts only once it has held for 2 s
    (`wheel::rig::RestWatch`, `REST_HOLD`). Until then the pedals read
    released: about 2 s after the game first reads the wheel, or after
    the first report of a wheel that reads all zeros until something
    moves (a Fanatec CSL DD standing still). A pedal held down at that
    moment is no longer taken as its rest.
  Do: bump, and take `shell/rea-play.sh` from the new SDK (sdk-sync);
  a launcher that copies the shared `wheel.ini` into the layer's
  `rea_wheel.ini` stops doing so (it is numbered the SDL way and would
  win unrenumbered). Verify: `scripts/wine-test` passes; with `log = on`,
  `rea_wheel.log` says `calibration from the shared wheel.ini` (or `from
  rea_wheel.ini`, or `guessed from where the pedals rest`) and lists the
  wheel's axes.
- Hub launchers on Wayland: the hub now measures the monitor in pixels
  (`monitor_size` times egui's pixels per point, the zoom included). Before,
  every 16:9 screen measured 1280×720 and a Steam Deck 1152×720 (not a Deck),
  so the Recommended look was drawn and shown at 1280×720 and the Steam Deck
  look was never picked by itself. Nothing to change in a launcher; a
  player's saved look is kept, only a first start (no settings file yet)
  gets the right size. Verify: the hub tests pass, and on a Wayland desktop
  a new game's settings say your screen's size.
- Hub launchers: while a game runs the hub draws 10 frames a second instead
  of 60 (it only waits for the session). Nothing to change; a launcher whose
  `HubBackend::pad` returns queued events rather than a snapshot must still
  drain them (all four hubs return a snapshot). Verify: the hub tests pass.

### Added

- `rea_launcher::hub::wheel_map`: the hub's calibrated wheel (`EmuWheel`)
  as the emulators read it themselves: `dolphin_pedal` (Dolphin 2603+
  expression with the exact rest and peak), `lindbergh_axis`
  (`_INVERTED`, `_POSITIVE_HALF`/`_NEGATIVE_HALF`), `flycast_mapping`,
  `FlycastShift` and `flycast_mapping_file` (a Flycast 2.7 NAOMI driving
  mapping with full-axis triggers, F355's and Initial D's gear buttons),
  `chihiro_jvs` (xemu Chihiro fork `[chihiro.jvs]` codes for a raw wheel,
  with only the game's own subsection), `span`, `reach`,
  `EmuWheel::{xemu_identity, bound, spare}` (one wheel button never does
  two things: a game's extra control takes a face button the paddles,
  Start and the coin left free) (rea-teknoparrot-sega-series#7, #8).
- `rea_launcher_native::feeder::WheelInfo::{path, emu}`,
  `Tuning::gain_for`.
- `rea_launcher::wheel::dinput::{real_axis, from_sdl_numbering}`: an
  SDL-numbered calibration (the shared `wheel.ini`) on the layer's
  `REAL_AXES`, given which axes the device has.
- `rea_launcher::wheel::rig::{RestWatch, REST_HOLD}`.
- `rea_launcher::hub::HubPaths::shared_wheel_files`; `shell/rea-play.sh`
  exports `REA_HOST_DATA_HOME`.
- `rea_launcher::wheel::known::direct_drive` (IDs from SDL's wheel list
  and Linux's `hid-ids.h`: Fanatec Podium DD1/DD2, CSL DD / GT DD Pro
  and `0004`, Logitech PRO Racing Wheel, MOZA, PXN VD, Simucube, Simagic,
  VRS, Asetek, Cammus), `rea_launcher::ffb::{DIRECT_DRIVE_STRENGTH,
  game_strength, centring_gain}`: a direct-drive base starts at 50 % of
  the game's force feedback until the player sets a strength, and how
  much a steering lock narrower than the wheel's rotation stiffens a
  game's centring force (4× for a 1080° wheel at 270°;
  rea-teknoparrot-sega-series#6).
- `rea_launcher_dinput::devices::Merge::{with_shared, calibration}`.
- `rea_dinput.dll` exports `rea_dinput_pedals(out: *mut u16) -> i32`
  (`rea_dinput::PEDALS_EXPORT`) for a game that doesn't read DirectInput 8
  itself: its own hook library loads the DLL and gets throttle and brake
  (0..=65535) from the player's wheel and pedals, through the same plan,
  calibration and `rea_wheel.ini` settings as the virtual wheel, held
  shared in the background. First user: Colin McRae Rally (1998), which
  steers through WinMM and had XInput-only pedals
  (rea-colin-mcrae#11). It returns 1 while the layer runs (with
  `mode = on` and no wheel yet: both released, and a wheel plugged in
  later drives) and 0 when the layer is off or `auto` found no wheel at
  the first call. Opt-in: nothing calls it unless a launcher does.
- `rea-launcher-dinput` tests: `fake = wheel big`, a test-only fake wheel
  with 8 axes and 128 buttons (a direct-drive base such as a Logitech
  RS50), and a Wine test that the game still gets the one 4-axis,
  32-button virtual wheel from it. The fake no longer overflows its button
  mask past 32 buttons.

### Changed

- `rea-launcher-dinput`: with `log = on`, `rea_wheel.log` names each step
  before the layer calls the driver for it (listing the controllers,
  reading each one's capabilities, opening the wheel and pedals), so a log
  cut short by a crash in a driver says which call and which device it was
  in (rea-outrun-2006#7). Log only; nothing else changes.

### Fixed

- `rea_launcher_dinput::devices::Merge::profile`: pedals whose first
  DirectInput reading was all zeros are found once they report
  (rea-launcher-sdk#5), and a pedal pressed at that report is not taken
  as its rest.
- `rea_launcher_ui::hub`: the monitor measured at the hub's zoom
  (`hub::tests::the_screen_is_measured_in_pixels_whatever_the_zoom`;
  rea-teknoparrot-initial-d-series#33).
- `rea_launcher_ui::hub`: the full-screen hub no longer redraws 60 times a
  second behind a running game, sharing a laptop's CPU power and integrated
  GPU with it for the whole session
  (`hub::tests::a_running_game_leaves_the_hub_drawing_ten_frames_a_second`;
  every frame still schedules the next, the one that starts a game from the
  pad included: `starting_a_game_from_the_pad_schedules_the_next_frame`;
  rea-teknoparrot-nintendo-series#8, rea-teknoparrot-initial-d-series#33).

## [0.12.10] - 2026-12-04

### Added

- `rea_launcher::wheel::wizard`: `Step::Steering` and `Captures::steer_axis`, so
  single-row or full wheel setup can remap the steering axis as well as pedals
  and buttons (including wheels reporting up to 128 buttons via `DIJOYSTATE2`,
  such as Moza R3; rea-teknoparrot-initial-d-series#31).
- `rea_launcher::hub::bindings`: `Bindings::{action, wheel_layout,
  wheel_rebindable}`, `WheelRebind`, `WheelRebindStep`, and `reset_wheel_file`
  for interactive wheel and auxiliary pedal/button-box remapping into
  `wheel.ini`.
- `rea_launcher_native::feeder::InputService`: `wheel_state`,
  `set_wheel_profile`, and `reset_wheel_profile` for live wheel profile
  inspection and hot-reloading from the Controls page.
- `rea_launcher_ui::hub`: opt-in `WheelCapture` and `HubBackend::{wheel_rebind_active,
  start_wheel_rebind, tick_wheel_rebind, cancel_wheel_rebind}` hooks showing
  `"Wheel layout"` and interactive axis/button capture on the Controls page when
  a wheel is driving.

### Fixed

- `rea_launcher_native::feeder`: pass the connected auxiliary USB device
  (`find_aux`) into `WheelProfile::read` instead of `None`, so separate USB
  pedals, shifters, and button boxes (`Source::Aux` in `wheel.ini`) report live
  input during gameplay and on the Controls page
  (rea-teknoparrot-initial-d-series#31).

## [0.12.9] - 2026-12-02

### Fixed

- `shell/rea-play.sh`: `rea_gpu_env` now respects caller-supplied
  `__GLX_VENDOR_LIBRARY_NAME`, `LIBGL_ALWAYS_SOFTWARE`, and
  `__VK_LAYER_NV_optimus` instead of overwriting them with NVIDIA PRIME render
  offload (`__GLX_VENDOR_LIBRARY_NAME=nvidia`), so Mesa software OpenGL
  fallbacks work for the Wine settings window on NVIDIA hosts
  (rea-outrun-2006#8).
- `ci.yml`, `compat.yml`, `launcher-ci.yml`: `apt_get` mirror fallback also
  rewrites `/etc/apt/apt-mirrors.txt` when present on EC2 Ubuntu runners.

## [0.12.8] - 2026-12-01

### Added

- `rea_launcher_win32::gpu::prefer_high_dpi`: writes `~ HIGHDPIAWARE` under
  `HKCU\Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers`
  unless the player already set a compatibility layer on the executable, so
  legacy DirectX games without a DPI manifest read physical screen dimensions
  from `GetSystemMetrics` on scaled Windows desktops (rea-colin-mcrae#7,
  rea-colin-mcrae#9).

### Fixed

- `rea_launcher_dinput`: `DirectInput8Create` now wraps into a local pointer
  and writes the game's `*out` slot once at the end, closing a race where a
  background thread polling the game's global `IDirectInput8A*` (such as
  `OutRun2006Tweaks`'s hotplug thread) could observe and call an unwrapped
  pointer while it was being released (rea-outrun-2006#7).
- `rea_launcher_dinput`: `Acquire` no longer logs `Acquire: 0x1` (`S_FALSE`)
  every frame for games that re-acquire on each input tick.
- `rea_launcher_ui::hub`: clicking the window close button a second time while
  a session is stopping (or waiting 5 seconds if teardown hangs) now lets the
  window close instead of cancelling `WM_CLOSE` indefinitely
  (rea-teknoparrot-wangan-series#4).
- `ci.yml`, `compat.yml`, `launcher-ci.yml`: `apt_get` leaves stalled Azure
  mirrors after 5 minutes on the first attempt and runs `dpkg --configure -a`
  before retrying so interrupted unpacks recover cleanly.
- `upstream-watch.yml`: when a pinned GitHub release is marked `prerelease`
  upstream (or the repository publishes only pre-releases), compare against
  the newest non-draft release instead of `/releases/latest`, avoiding false
  weekly alerts against older stable tags (rea-teknoparrot-wangan-series#11,
  #12).

## [0.12.7] - 2026-11-22

### Added

- `rea_launcher::hub::HubPaths::shared_wheel_file`: shared `wheel.ini` path
  across all `rea` launchers (`%LOCALAPPDATA%\rea\wheel.ini` on Windows,
  `$XDG_DATA_HOME/rea/wheel.ini` or `~/.local/share/rea/wheel.ini` on Linux,
  overrideable via `REA_WHEEL_PROFILE`) (#3).
- `rea_launcher_native::feeder`: `InputService` and `find_wheel_with_profile`
  now fall back to `HubPaths::shared_wheel_file()` when no per-launcher
  `wheel.ini` matches the connected wheel, so one wheel wizard run serves
  every launcher on the machine (rea-teknoparrot-nintendo-series#5).

## [0.12.6] - 2026-11-21

### Fixed

- `shell/rea-play.sh`: sync `REA_SDK_VERSION` with workspace version.

## [0.12.5] - 2026-11-21

### Added

- `rea_launcher::hub::HubPaths::wheel_file`: standard `wheel.ini` path in a
  hub's data folder.
- `rea_launcher::wheel::known::WheelButtons::from_cfg`: parses optional
  `btn_{a,b,x,y,start,back,exit}=wheel:N` overrides from a `wheel.ini` over
  the vendor defaults.
- `rea_launcher_native::feeder::{InputService::start_with_wheel_file, find_wheel_with_profile}`:
  prefer a user's saved `wheel.ini` (`WheelProfile`) when present and
  matching the connected wheel's `(vid, pid)` (#3).

### Fixed

- `rea_launcher_native::feeder`: use `wheel::pick_wheel` in both the input
  thread and `find_wheel` so multi-HID-collection wheels (such as Fanatec
  CSL DD on Windows) always pick the haptic collection that reports axes
  instead of whichever collection SDL enumerates first.
- `rea_launcher_native::feeder::find_wheel`: inspect the live `DeviceState`
  sampled after pumping SDL instead of only the pre-pump `initial` snapshot,
  fixing missing pedal bindings when DirectInput reports zeros at device
  open (rea-teknoparrot-nintendo-series#5).

## [0.12.4] - 2026-11-21

### Added

- `rea_launcher::wheel::known::WheelButtons`: default wheel button numbers
  (`a`, `b`, `x`, `y`, `start`, `back`) per vendor/model (including Fanatec
  CSL DD `0eb7:0020` / `0eb7:0004`, Logitech, and generic fallback), and
  `rea_launcher_native::feeder::WheelInfo::{vid, pid, buttons}` so hub
  launchers and emulator configs (such as Dolphin `GCPadNew.ini`) can map
  wheel buttons instead of leaving wheel-only rigs without Start/Coin/face
  buttons (#3).

### Fixed

- `rea_launcher_native::feeder`: re-guesses wheel pedals from the live
  `DeviceState` when SDL's initial state arrived as all-zeros before the
  first axis event (fixing intermittent missing pedals in `--play` runs).

## [0.12.3] - 2026-11-20

### Fixed

- `rea_launcher::runtime`: when `fs::hard_link` fails across volumes for
  read-only static assets (`Policy::link`, such as Wine's `Z:` to `C:` on
  Linux / Steam Deck or a second drive on Windows), falls back to a file
  symbolic link (verified readable) before falling back to copying, avoiding
  multi-gigabyte data duplication in the private runtime folder.
  `Policy::present` accepts valid file symlinks for `Policy::link` paths
  while still replacing symlinks on non-linked/writable paths.

## [0.12.2] - 2026-11-20

### Fixed

- `rea_launcher::linkfarm` on Windows (#2): never attempts a directory
  junction for UNC paths, verifies every created or existing folder link
  with `fs::read_dir` (catching mapped-network-drive junctions that
  create successfully but fail traversal with `ERROR_INVALID_REPARSE_DATA`),
  removes broken junctions and falls back to `symlink_dir`, and falls back
  to mirroring the folder with a notice to stderr when neither link works
  (e.g. Windows Developer Mode off).
- `rea_launcher::session::early_end`: surfaces `crash:` / `access violation`
  lines and non-zero `game exited (exit code: ...)` lines from `session.log`,
  and replaces a masked `exit code: 0` summary status with the child's
  actual non-zero exit code.
- `packaging/smoke-package.sh`: rejects Windows `.zip` packages containing
  entry names with Windows-illegal characters (`<>:"|?*`).

## [0.12.1] - 2026-11-20

### Added

- `rea_launcher_ui::hub::HubBackend::blurb`: optional per-game trivia or
  context shown in a high-contrast card over the top-right quarter of the
  hero art on the Games page.

## [0.12.0] - 2026-11-19

### Migration

- `rea_launcher_native::feeder::Frame` gained a `dpad: u16` field. Struct
  literals that set every field by hand (without `..Frame::default()`) need
  `dpad: 0`.

### Added

- `rea_launcher_native::feeder::Frame::dpad` carries the d-pad or wheel hat
  alone (never the left stick) in XInput `pad::DPAD_*` bits, backed by
  `PadState::dpad_bits`, `Device::dpad_bits`, and `rea_launcher::wal::dpad` so
  driving cabinets with menu buttons receive d-pad directions.

## [0.11.2] - 2026-11-19

### Migration

- `gamescope::CommandLine::argv` starts the game with
  `env ENABLE_GAMESCOPE_WSI=0 DISABLE_GAMESCOPE_WSI=1` ([`gamescope::NO_WSI`])
  after gamescope's `--`, every time: the hub launchers' games no longer
  get gamescope's Vulkan WSI layer and present through its Xwayland. A
  launcher that set either variable itself (Sega's `Route::Wal`,
  Nintendo's windowsarcadeloader and Dolphin) can drop its own copy.
  Golden dumps of the command line change by those words. Verify:
  `cargo test --locked`, then a game on Linux (headless: no
  `[Gamescope WSI]` lines in the session log).

### Fixed

- Linux, hub launchers: gamescope 3.17 on NVIDIA under Wayland crashed
  (`SIGSEGV` 3 to 6 s in, `vkImportSemaphoreFdKHR failed`) when a game
  presented through its WSI layer: 32-bit DXVK under windowsarcadeloader
  (Sega Rally 3, SEGA Racing Classic, Daytona USA; Initial D and Wangan
  run the same way) and Dolphin (F-Zero AX). Sega 0.4.0 and Nintendo 0.3.0
  each fixed their own routes; `gamescope::CommandLine` now keeps the
  layer out for every hub launcher.

## [0.11.1] - 2026-11-19

### Fixed

- `group::Group::kill` on Windows ends the leader before its descendants
  (after the snapshot that finds them). Ending the child first let a
  leader that only waits on it exit 0 before its own end landed, so a
  stopped session could report success; CI's Wine run of
  `the_job_holds_the_first_child_and_only_the_session_is_ended` caught it
  once on v0.11.0.

## [0.11.0] - 2026-11-19

### Migration

- `rea_launcher_native::feeder::Snapshot` has a new field, `held` (the
  first pad input held now). A `Snapshot { … }` literal without
  `..Snapshot::default()` needs `held: None` (the Initial D launcher's
  `ui/tests.rs`). Verify: `cargo test --locked` builds.
- `rea_launcher::hub::World` has two new fields, `bindings` and
  `pad_test`; a literal needs them or `..World::default()`. No launcher
  builds one (the window does). `Focus` (`Binding`, `ResetBindings`,
  `TestPad`), `Effect` (`Rebind`, `ResetBindings`, `TestPad`) and
  `feeder::Command` (`PadMap`) have new variants: a `match` with no `_`
  arm needs them.
- Optional, for the hub launchers: the Controls page can test the pad
  and let the player change its buttons. Implement `HubBackend::pad_now`
  (`Some((snapshot.nav, snapshot.held))`), `rebindable`, `rebind` and
  `reset_bindings` over a `hub::bindings::Bindings` loaded from
  `HubPaths::controls_file()`, start the input thread with its map (also
  for `--play`), hand changes over with `InputService::set_pad_map`, and
  build `ControlsView::layout` from `Bindings::layout`. The Initial D,
  Nintendo and Wangan launchers show how. A launcher that doesn't keeps
  today's page. Verify: the golden snapshots of the Controls page change
  only by the layout rows becoming "Change" buttons, the Reset button and
  the pad test line.

### Added

- `upstream-watch.yml`: the watch list's third field may be a pattern with
  `*` wildcards (`innoextract-*-windows.zip`), for releases that upload
  several files under one prefix. A field without `*` is a prefix as
  before. The bare `innoextract-` compared innoextract's Linux tarball
  with CMR4's pinned Windows zip and reported it changed every week
  (rea-colin-mcrae-4#2).
- `paths::portable_dir` and `paths::PORTABLE_MARKER`: an opt-in portable
  mode. A `portable.txt` beside the executable names a folder beside it
  for everything the launcher writes; without it nothing changes (unlike
  `data_dir`, which is portable-first). For launchers that keep their data
  under `%LOCALAPPDATA%` today (rea-outrun-2006 #6).
- `paths::relative_to`: a path written relative to another (`..\OutRun`)
  by text, case-insensitive on Windows, `None` across drives, so a
  portable install's `launcher.cfg` survives a move to another PC.
- Hub Controls page: the pad tests the controls there. Its presses light
  the live check and no longer move the menu (LB/RB switched pages,
  B left the page while a player tried the buttons:
  rea-teknoparrot-wangan-series#1). Back and Start pressed together give
  the pad to the menu; "Test the pad" gives it back. Keyboard and mouse
  work as before.
- Hub Controls page: each pad layout row but steering is a button that
  waits up to 6 s for the next pad button or trigger and binds it there
  alone (Esc keeps the row as it was); Reset goes back to the launcher's
  layout. `hub::bindings::Bindings` keeps the rows and saves the layout in
  the data folder's `controls.cfg` (`pad_<action> = <inputs>`).
  `PadInput::held`, `PadCapture::tick_held`, `InputService::set_pad_map`,
  `Snapshot::held`, `HubPaths::controls_file`.

### Fixed

- `wheel::classify`: PXN wheels are wheels. PXN's own USB vendor ID
  (`0x36e6`, the VD6 direct-drive base `36e6:400f`) joins the wheel
  vendors, so a VD6 with axes is a wheel and drives the car; before, SDL 2
  neither called it a wheel nor mapped it as a pad, and it showed as
  "Other" with "No controller" in the hub's top bar
  (rea-teknoparrot-initial-d-series#2). The vendor ID `0x11ff` was
  labelled Simagic; it is Lite Star, PXN's older wheels (V10, V12), and
  stays a wheel vendor.

## [0.10.0] - 2026-11-17

### Migration

- `rea_launcher::cfg::Kind` has a new variant, `Decimal { min, max,
  places }`, and `Value` a new `Decimal(Decimal)`. A `match` on a row's
  `kind` with no `_` arm needs one more arm (CMR2005's and DiRT Rally's
  `tests/cli.rs`: `Kind::Decimal { .. } => "0.1"`, or a value inside the
  row's range); a `match` on `Value` with no `_` arm the same. Verify:
  `cargo test --locked` builds.
- `rea_launcher_ui::widgets::Fade` has a new variant, `Left`: a `match`
  on `Fade` with no `_` arm needs one (no launcher has one today).
- The UI crate embeds one more font, Barlow Condensed Bold (about
  110 KB, a family of its own, `theme::condensed_bold`): every launcher
  that uses `rea-launcher-ui` grows by that much; nothing to do. A
  launcher that registered its own copy of that face under another name
  can drop it.
- `scripts/sdk-sync` now vendors `packaging/build-launcher.sh` and
  `packaging/sdl2.pins` into every launcher's `sdk/packaging/`: nothing to
  do for a launcher that doesn't build SDL2 (launcher-check doesn't flag
  them); a hub launcher deletes its own `packaging/sdl2.pin` and calls
  `sdk/packaging/build-launcher.sh`.
- `cfg::parse` (and `cfg::spec::parse_file`, which every spec-table
  launcher uses for `launcher.cfg`) reports a line that is not
  `key = value` instead of dropping it silently: a typo like
  `resolution 1920x1080` now gives `launcher.cfg line 5: "resolution
  1920x1080" is not a setting (key = value): ignored, kept in the file`,
  shown wherever the launcher shows the other parse problems (its
  `--check`, the settings window's notice, the log). Blank lines, `#`/`;`
  comments and `[section]` headings stay silent; the line still has no
  effect and stays in the file. A launcher whose tests parse a text with
  such a line (a prose line in a template or fixture not starting with
  `#`) gets one more warning: make the line a comment, or expect the
  warning. Verify: `cargo test --locked`.
- `cfg::read_file` keeps a launcher.cfg in a Windows code page readable,
  and `HubConfig::save` writes it back as UTF-8 (a BOM is kept).

### Added

- The TeknoParrot hub launchers' pure code, from their four copies
  (Initial D, Nintendo, Sega, Wangan) with each copy's fixes for all
  (`crates/rea-launcher/README.md`, "Hub launchers", and its Migration
  section for each launcher):
  - `catalog` and `library`: a game table as `Title` implementations
    (SHA-256 or CHD SHA-1 editions), and `Library::scan` returning the
    games and the folders or files it could not read. Clones of a
    `HashCache` share it, so a rescan reuses a running scan's digests;
    images found by extension are hashed only within a size range.
  - `gamescope`: picture sizes, upscalers, the CRT look, `fit`, the
    gamescope arguments (a headless run scales `linear`) and the command
    line through bubblewrap's read-only library binds and `taskset`. A
    library folder that is missing (an unplugged drive) is skipped
    (`--ro-bind-try`: bubblewrap failed and no game started), and
    `CommandLine::writable`, the session's own folders, are bound back
    writable when a read-only folder holds them (`--library ~`).
  - `cpus`: one cache domain of alike cores, from sysfs or Windows'
    processor records (Sega's F355 boards).
  - `wal`: windowsarcadeloader's `p1` input lines from a launcher's bit
    table, its `out` lines and force feedback state, and
    `free_port_block` (a free block of its ports for every start).
  - `session`: `early_end`, `WindowWatch`, `strip_ansi`,
    `default_interface`.
  - `linkfarm` (feature `linkfarm`): a runtime folder of links to a
    read-only dump, by a `Policy`; copies are writable whole-file swaps,
    and a link left where a real folder now goes is replaced, never
    written through. A linked folder a seed goes into is opened, and
    `apply(rt, ops, occupied)` refuses any op (a link too) outside the
    runtime folder `rt` or whose path inside it passes through a link (it
    would land in the dump); an `Op::Dir` is never a root of its own. On Windows a file link's
    copy is refreshed only while it is the launcher's own, untouched copy
    (recorded in `<runtime>/.linkfarm-copies`); a file the game wrote
    there is kept or refused per `Occupied`.
- `packaging/build-launcher.sh` and `packaging/sdl2.pins`: a native
  launcher's Linux or x86_64 Windows build, SDL2 fetched through
  `pins.sh` (a download cut short no longer wedges the next build); the
  flags go through `CARGO_ENCODED_RUSTFLAGS`, so a workspace path with
  spaces builds.
- `scripts/dev-check` and CI test, lint and Wine-test `rea-launcher` with
  all its features (`zip` was built by no check).
- `rea-launcher-native` feature `group`: `group::Group`, a game session's
  processes started and stopped as one (the TeknoParrot hubs'
  `proc.rs`). Linux: a process group tied to the launcher
  (`PR_SET_PDEATHSIG`), a tag in every environment for processes that
  leave the group (unique per session: the hubs use the runtime folder,
  kept to one session by the instance lock), a sentinel shell that kills
  every tagged process when the launcher is killed (Wine's processes
  would run on), each pid's tag read again right before its kill, a
  sentinel that ends early reported by `Group::warning` (and logged by
  `supervise::run`), the group signalled only while its leader is unreaped
  (`waitid(WNOWAIT)`), tagged processes signalled through pidfds, zombies
  never counted. Windows: the leader starts suspended and joins a
  kill-on-close job before its first instruction (a failed join is a
  warning, the game runs), `terminate` posts `WM_CLOSE` to the leader's
  windows and to the visible windows of the session's other processes
  (windowsarcadeloader's and OpenParrotLoader64's game window is a
  child's: a stop no longer waits the whole grace and kills), each descendant ended only at its own creation time
  (`procs::descendants_at`), `kill_under` re-checked by creation time, a
  group dropped without `finish` killed even without a job, any number of
  job processes listed, a `Window` acted on only while its process (by id
  and creation time) still owns it; `windows`, `Tag::cpus`, `logical_processor_information`.
- `rea-launcher-native` `supervise::run`: one game run from start to
  nothing left (10 ms poll, output to the log and a `Watcher`, polite
  stop, grace, kill, leftovers; `Hold` keeps a loader's input open until
  the stop, and a caller's `Options::sink` no longer closes the leader's
  piped input before it; `Outcome::ended_early`).
- `rea-launcher-native` feature `feeder`: the hubs' SDL input thread
  (`InputService`, a `Wire` per game's line format, `rea_launcher::wal::Ffb`
  for windowsarcadeloader's `out` lines, `Tuning`, `find_wheel`) and the
  `Feeding`/`Scripted` feeds; the force feedback is released when the
  game's input breaks; dropping the service ends its thread even while
  senders live; `Frame::dt` is the time since the last frame;
  `Snapshot::nav` (every device's menu buttons) feeds
  `hub::Input::from_pad`, the hub's pad navigation in one line.
- `rea_launcher::cfg::Kind::Decimal` and `cfg::Decimal`: a number kept to
  its decimal places within a range (a 0–0.30 dead zone), with its
  `--help`, template and message texts; `hub::cli` checks it.
- `rea_launcher::procs` (`descendants`, `descendants_at`, `environ_has`, `is_zombie`,
  `cmdline`, `under_dir`) and `rea_launcher::wheel::Script` (a timed
  input script for headless runs).
- `rea_launcher::hub`: the pure side of a hub launcher (one launcher for a
  series of arcade games, the TeknoParrot launchers): the window's `Model`
  (pages incl. a launcher-defined extra page, focus, `Input` incl. Start
  and Settings, `Input::from_nav`, `Effect`), `TileState` with `Support`
  and `Need` (a game that still needs something, which the extra page
  adds), `HubConfig` (library folders plus the launcher's `PathField`s and
  their old key names; read with `cfg::read_file`, written with
  `fsx::write_atomic`, comments and unknown keys kept, an unreadable file
  never overwritten), `HubPaths::discover` (an empty or relative
  `XDG_DATA_HOME`/`LOCALAPPDATA` ignored, a relative `<PREFIX>_DATA` made
  absolute, the development build's assets), `expand_home` (`~`, `~/`,
  `~\`, `USERPROFILE`), `typed_path`, `display_path` (paths with this
  system's separator), `sentence`, `step`/`pick`, `size_name`, and
  `hub::cli` (flags from the option table and the path fields, `--list`,
  `--check [game]`, `--play`, `--set` with `--game` as its old name and
  options required, options a game doesn't take refused
  (`CliSpec::offers`), a test option's help qualified and the games that
  ignore it refused with a reason (`CliSpec::test_options`, `TestOption`), `--key=value`, the test options, exit codes 0/1/2).
  A library listed twice in `launcher.cfg` is saved once; a BOM is kept.
- `rea_launcher_ui::hub`: the hub look (docs/STANDARDS.md, the third
  sanctioned look): `run(HubSpec, impl HubBackend)`, `HubTheme`
  (`contrast_problems`), `HubLayout`, `HubWords`, the `HubBackend` and
  `HubForm` traits, `Session`/`Reporter`, `ControlsView` (with `lines`,
  a game's own readings such as Wangan's gear), `ExtraPage`,
  `fatal`; pad navigation paused while a game runs, settings rows the
  Linux helper owns shown off on Windows with the reason, the focused
  row's whole note shown when its row cuts it, a double click counted on
  one tile only, close → stop the game first, then close, every error
  also in `launcher.log`.
  `hub::testing` (feature `testing`): a harness, `misfits`, an AccessKit
  `dump` for golden snapshots.
- `rea_launcher_ui::theme::condensed_bold` (Barlow Condensed Bold, now
  embedded with the other Barlow fonts) and `widgets::Fade::Left`.

## [0.9.0] - 2026-11-13

Wheel support for games that read wheels through DirectInput themselves
(the CMR3, CMR04 and CMR2005 launchers): an in-game layer that shows the
game one virtual wheel, the launcher's Wheel tab and its options.

### Migration

- Nothing to do for a launcher that doesn't adopt the wheel layer: no
  existing API or behaviour changed, and `rea-launcher-close-hook` keeps
  its default features.
- To adopt it, follow `crates/rea-launcher-dinput/README.md` ("Ship and
  enable it") and docs/playbooks/wheels-and-ffb.md ("DirectInput games").
  Depend on `rea-launcher-dinput` (and the close hook, when you ship both)
  with `default-features = false`, add a `layer-dlls` feature and a
  `[profile.dll]` with `panic = "unwind"`, and build the DLLs with
  `cargo build --profile dll --lib -p <launcher> -p rea-launcher-dinput
  --features layer-dlls`. Verify: `objdump -p` shows `DllMain` and
  `rea_dinput_load` in `rea_dinput.dll` and no `DllMain` in the launcher
  exe; `sdk/scripts/launcher-check` reports no `dll-unwind` error.

### Added

- `rea-launcher-dinput` (`rea_dinput.dll`): the in-game DirectInput
  wheel layer for games that read wheels themselves (CMR3, CMR04,
  CMR2005). Added to the runtime copy's import table
  (`rea_dinput::import_into`), it wraps the game's
  `DirectInput8Create` (in front of Xidi or the system's) and shows one
  virtual wheel, "rea wheel", made from the player's wheel and separate
  pedals through `wheel::rig`: steering lock, deadzone and curve,
  separate and combined pedals, force feedback on the real wheel (the
  player's strength in each effect, the game's own gain to the wheel;
  conditions mirrored, never negated, on invert), revived after a
  re-acquire. One wheel opened per DirectInput and shared by every
  virtual device (a device released while acquired lets it go); a wheel
  that can't be opened leaves the game untouched, one held by another
  program steers without force feedback and asks for it again, `on`
  without a wheel picks one up when it is plugged in (listed on a thread
  of its own). For games whose ASI loader checks the exe (SilentPatch),
  it ships as `rea_dinput.asi` instead of `import_into`. Configured by `rea_wheel.ini`; `REA_WHEEL_MODE=on|off`
  (`rea_dinput::MODE_ENV`) carries the launcher's decision. Opt-in:
  nothing changes for a launcher that doesn't ship it.
- `rea_launcher::wheel::rig::same_guid`: instance GUIDs compared trimmed
  and without case. `Setup` keeps `device` and `pedals` in lower case
  (file and launcher options), so a hand edit still picks the device;
  the Wheel tab shows a pedals pick that names the wheel as Automatic.
- `rea_launcher::wheel::rig::{kind, product_ids, reading}`: the
  DirectInput conversions (device kind, USB ids from a product GUID,
  `DIJOYSTATE2` as a `DeviceState`) the launcher and the in-game layer
  share; `rea_launcher_win32::dinput` uses them.
- `rea_launcher::wheel::rig`: the devices behind the DirectInput virtual
  wheel, shared by the launcher's Wheel tab and the in-game layer —
  `pick` (wheel and pedals), `profile` (saved or guessed calibration),
  `virtual_controls` (what the game gets: `Profile::read`, then the
  deadzone and curve), `shows_virtual_wheel` (whether the layer shows it),
  `calibrate` (a pedal-wizard run into the profile), `save` (the
  `rea_wheel.ini` text), `guid_text` (instance GUIDs as the file keeps
  them), the `WheelDevices` trait and a `Fixed` stand-in for tests.
- `rea_launcher::wheel::dinput::options`: every `Setup` field as a
  launcher option (`OPTIONS`: `wheel`, `wheel_device`, `wheel_pedals`,
  `wheel_lock`, `wheel_deadzone`, `wheel_curve`, `wheel_invert_throttle`,
  `wheel_invert_brake`, `wheel_ffb`, `wheel_ffb_invert`, `wheel_log`),
  `Setup::apply(key, Value) -> bool`, `Setup::value(key)`,
  `Setup::to_launcher_cfg(text)`; the launcher's own `Setup` is the
  default. `dinput::HEADER`, the comment a new `rea_wheel.ini` starts with.
- `rea_launcher_win32::dinput::list()`: a one-shot listing on the calling
  thread, for the launch decision.
- `rea_launcher_win32::dinput::DirectInput`: `WheelDevices` through
  DirectInput 8 on a worker thread (lists, live readings in the
  `REAL_AXES` order at `REAL_RANGE`, a 2-second hot-plug rescan, the
  force-feedback test pattern); works with no device under Wine.
- `rea_launcher_ui::wheel::WheelTab`: the Wheel tab of a DirectInput
  game's settings window (wheel support, wheel and pedal pickers, live
  check, steering lock, deadzone, curve, pedal inversion and calibration,
  force-feedback strength, direction and test). `new(setup, calibration)`;
  the launcher saves `setup` with its options and `calibration_text` on
  its own; every control is a `dinput::options` row for the parity test.

### Changed

- `rea-launcher-close-hook` and `rea-launcher-dinput` have a default
  `dll` feature that holds the DLL's `DllMain` and exports. A launcher
  that links either for `import_into` sets `default-features = false`
  (required when it links both: two `DllMain`s don't link). Launchers
  that keep the defaults see no change.
- The wheel layer is built with a `[profile.dll]` (`inherits =
  "release"`, `panic = "unwind"`), so its own panic guards work: with a
  launcher's `panic = "abort"` any panic in it ended the game. Recipe
  (crate READMEs, "Ship and enable it"): the DLL crates with
  `default-features = false`, a launcher feature `layer-dlls =
  ["rea-launcher-close-hook/dll", "rea-launcher-dinput/dll"]`, and
  `cargo build --profile dll --lib -p <launcher> -p
  rea-launcher-close-hook -p rea-launcher-dinput --features layer-dlls
  --target i686-pc-windows-gnu`; the DLLs land in `target/<triple>/dll/`.
  `launcher-check` rule `dll-unwind` (an error from v0.9.0) checks the
  profile and the build of `rea_dinput.dll` (the close hook has no panic
  guard, so it isn't asked to unwind). The SDK workspace and the
  launcher template have the profile.

## [0.8.2] - 2026-11-12

### Fixed

- `rea_launcher_native::sdl::Devices::force_feedback` no longer tries,
  and logs a refusal for, a wheel without force feedback every 5 seconds
  (seen in rea-rad-mobile's review: about 720 log lines an hour). A
  device that refuses is still retried, but reported once.
  `policy::Retry::failed` now returns whether the refusal is news.

## [0.8.1] - 2026-11-12

Rust 1.100 (on GitHub's runners since 2026-11-12) moved Cargo's test
binaries, and the SDK's own Windows tests could no longer find their
helper programs.

### Added

- `rea_launcher::testing::example(name)`: a built example
  (`<profile>/examples/<name>`), found from the test binary in either
  Cargo layout. `testing::built(name)`: the newest copy of a file this
  build produced (a crate's own DLL), including Cargo 1.100's
  `build/<package>/<hash>/out/`.

### Fixed

- The close-hook and win32 tests under Wine find `hooked_game.exe`,
  `registry_game.exe`, `close_child.exe`, `inno_child.exe`,
  `dll_probe.exe` and `rea_close_hook.dll` with Rust 1.100 (they looked
  two folders above the test binary, which is now inside
  `build/<package>/<hash>/`).
- `rea-launcher-native` depends on `rea-launcher` only with the `sdl`
  feature (Cargo 1.100's `unused_dependencies` warning).

## [0.8.0] - 2026-11-12

Wheels, force feedback and native launchers, from rea-rad-mobile (a MAME
wrapper in the style of Wanszai's arcade wrappers). Everything is new and
opt-in: no launcher changes behaviour until it uses it.

### Added

- `rea_launcher::wheel`: wheels, pedals and gamepads as racing controls,
  generic over the launcher's buttons (`Control` trait): the known-wheel
  table (`known`, 18 models), `classify`, `is_spare_interface`,
  `find_aux`, `pick_wheel` (the twin HID collection that takes force
  feedback wins), `SteeringLock` and `apply_lock`, `curve`/`shape`/
  `linearity_label`, `PedalAxis` and `guess_pedals`, `Action<B>`,
  `Controls`, `WheelProfile<B>` (`to_cfg`/`from_cfg` with rea-rad-mobile's
  `wheel.ini` keys, through `cfg::set_key`, so hand edits stay), the setup
  `wizard::Wizard<B>` and `pad_map` (`PadMap<B>`, `PadSettings<B>`,
  `read_pad` with an `Exit` rule, `PadCapture`, `PadState::nav_bits`).
  Two fixes over rea-rad-mobile: a game controller from a wheel vendor
  (Logitech F310) is a pad, not a wheel, and an armed wizard pedal that
  never comes back times out.
- `rea_launcher::ffb`: `SyntheticFfb` with `Tuning::ARCADE` (speed-stiffened
  centring, damper, friction, slew, wall scrape, crash jolts) from a
  normalised `CarState`, and the menu's `test_pattern`.
- `pad::PadNav::with_repeat(delay, every)` and `PadNav::update_at`: held
  directions repeat, for list menus. `PadNav::default()` is unchanged.
- `paths::data_dir`: a portable-first data folder (`--data`, beside the
  exe when writable, `%LOCALAPPDATA%` or the XDG data folder, then temp),
  with the environment injected.
- `log::Log::per_run()` (the previous run kept as `<name>.old`) and
  `Log::timestamps(true)` (`[secs.millis]`). The default log is unchanged.
- New crate `rea-launcher-native`, for native launchers only:
  `child::spawn_tied` (default feature `child`: `PR_SET_PDEATHSIG` on Linux,
  a kill-on-close job object on Windows), the `sdl` feature (sdl2 0.38:
  `Sdl`, `Devices`, `Device`, `Haptic`; a rescan throttle that keeps plug
  events, force feedback retried every 5 s after a refusal instead of every
  tick, rumble refreshed every 50 ms) and the pure `policy` module
  (`effect_params`: a positive force comes "from the west").
- Playbooks `docs/playbooks/wheels-and-ffb.md` and
  `docs/playbooks/arcade-mame.md`; STANDARDS: "Wheels and force feedback",
  emulator wrappers under "Native launchers" (`spawn_tied`), `unsafe`
  allowed in `rea-launcher-native`, the arcade list menu as a second
  window look, fake uinput devices in tests.
- CI: `libsdl2-dev` on the Rust job, which tests and lints the `sdl`
  feature and lints `rea-launcher-native` for x86_64 Windows; the Wine job
  also runs its tests on x86_64. `scripts/dev-check` does the same when the
  tools are there. The launcher template shows the native crate as a
  commented dependency.

### Changed

- `sdk-bump` updates `rea-launcher-build` and `rea-launcher-native` in a
  launcher's lockfile too, and the compat canary patches both.

## [0.7.2] - 2026-11-10

### Fixed

- CI: 0.7.1's 10-minute cap turned the stalls into failures, because the
  cause is GitHub's Azure Ubuntu mirror crawling and dropping downloads.
  Each apt step now gives apt-get 15 minutes and, after a failure or
  timeout, retries up to three times on archive.ubuntu.com.

## [0.7.1] - 2026-11-10

### Fixed

- CI: apt steps in `launcher-ci.yml`, `ci.yml` and `compat.yml` no longer
  hang a run for half an hour. On 2026-11-10 three launcher runs sat 20-30
  minutes in "Install build tools" or "Install Wine". apt now has network
  timeouts and retries, each apt command is capped at 10 minutes, and
  man-db's auto-update trigger (a known stall on GitHub's Ubuntu runners)
  is switched off first. Launchers get this with their next SDK bump.

## [0.7.0] - 2026-11-10

### Migration

- **Sega Rally Revo: drop `clear_stale_binding`** at the next SDK bump
  (`crates/srr-launcher/src/registry.rs`): `pe::edit::add_import` (and so
  `rea_close_hook::import_into`) now clears the stale binding itself.
  Call `rea_close_hook::import_into(bytes)` directly; in the
  `a_stale_binding_like_the_games_takes_the_import` test drop the two
  lines that assume the SDK refuses the image (`import_into(&image)
  .is_err()`, `clear_stale_binding(&bound)`). Verify: that test passes
  (both the stale image taking the import and the bound one refused),
  and `--check` reports no import problem for either exe.

### Added

- `reg::delete_tree(hive, path)` (Windows): deletes a key with its values
  and subkeys (`RegDeleteTreeW`, in the 32-bit view for `HKLM\SOFTWARE`),
  `Ok(false)` when absent; refuses a hive root or a top-level key
  (`reg::deletable_path`). For registry tests and cleanup (CMR4's Wine
  test called `RegDeleteTreeW` directly).
- Unpack window: `Unpacking::with_credit("Photo: name, CC BY 2.0")` shows a
  photo credit small on a plate in the photo strip's lower left (a label
  for screen readers), for a CC BY photo (CMR2005's old window had one).
  New `widgets::photo_credit` draws it.
- `installer::begin_again(installer, dest)`: a fresh work folder and
  innoextract's arguments even when `dest` is marked as this installer's
  unpack (see Fixed).

### Fixed

- `pe::edit::add_import` / `rea_close_hook::import_into` accept an image
  whose import descriptors are marked bound (time stamp `0xFFFFFFFF`) with
  no name table, when the binding is stale: no bound import directory and
  the address table still holds names or ordinals (both SEGA Rally Revo
  exes; Windows ignores such a binding). The stamp and forwarder chain are
  cleared; a genuinely bound image (bound import directory, or addresses
  in the table) is still refused with `BoundWithoutNames`.
- `scripts/release`: a failure after the files were staged (`git commit`
  refused) left `CHANGELOG.md`, `Cargo.toml` and `Cargo.lock` staged and
  changed; they are now unstaged and restored on any failure. A missing
  git identity (`user.name`/`user.email`, as in a fresh distrobox) is
  refused before anything changes.
- Installer unpack: a folder with a valid `.rea-unpacked` marker whose game
  check fails (the player deleted files) is the launcher's own, so it is
  unpacked again instead of failing the check (`installer::unpack`,
  `rea_launcher_win32::innoextract::unpack`, which logs the reason).
- `scripts/clean`: a `.work/.task-created` line with a comment after the
  path (`.work/probe-1  # why`) was read as part of the path, so the entry
  was never removed. The rest of a line from a blank followed by `#` is now
  a comment (documented in the script and `packaging/README.md`).

### Docs

- `scripts/sdk-bump` ends with the next steps of the upgrade playbook and
  says that Windows builds (i686 build and clippy, `wine-test`) need MinGW
  with `windres`, lld and Wine, naming any this host lacks, and how to run
  them in the `gaming` distrobox. Also in `docs/playbooks/sdk-change.md`.
- `rea_launcher_ui::testing`: how wrapped text is found. A wrapped label is
  one `Label` node with the whole text (`get_by_label_contains` finds a
  phrase across the wrap); its `TextRun` rows are split, so value queries
  see one row. A test pins it.

## [0.6.0] - 2026-11-10

A game that reads its key from `HKLM` gets it from `HKCU` through the
close hook DLL, so a launcher never depends on the VirtualStore, which the
game may never see (rea-colin-mcrae#6: CMR1 crashed on a player's
Windows 11 while `--check` said ready).

### Migration

- **CMR4, CMR2005, Sega Rally Revo: stop relying on the VirtualStore.**
  `launcher-check` warns (rule `virtual-store`) on
  `reg::Key::machine_or_virtual_store`, now deprecated: the game reads
  the VirtualStore copy only while UAC registry virtualization is on for
  it, which Windows doesn't promise, and never for an exe with a
  `requestedExecutionLevel` manifest. Steps
  (`docs/playbooks/new-launcher.md`, "Registry"):
  1. Write the values with `reg::write_verified(Hive::CurrentUser,
     "Software\…", &values)` instead; game-owned values `When::IfMissing`,
     carried over once from `Key::read_machine(<old HKLM path>)`.
  2. Set `rea_close_hook::registry::ENV` on the game to the rule (one
     path per game, from the audit):
     - CMR4: `HKLM\SOFTWARE\Codemasters\Colin McRae Rally 04 ->
       HKCU\Software\Codemasters\Colin McRae Rally 04` (it reads
       INSTALL_PATH, WIDTH/HEIGHT, LANGUAGE, ADAPTER_VID/PID through
       `RegCreateKeyExA` of the full path). Its runtime exe already imports
       `rea_close_hook.dll`; replace the local `win32.rs` copy of the
       fallback.
     - CMR2005: `HKLM\SOFTWARE\CODEMASTERS\Colin McRae Rally 2005 ->
       HKCU\Software\Codemasters\Colin McRae Rally 2005` (INSTALL_PATH,
       SAVEGAME_PATH, WIDTH/HEIGHT, SELECTION, which the game writes back:
       it now lands in HKCU). The DLL is already imported.
     - SRR: `HKLM\SOFTWARE\Sega\SEGA Rally -> HKCU\Software\Sega\SEGA
       Rally` (`language`, `sku`). SRR has no hook DLL yet: ship
       `rea_close_hook.dll`, import it into the runtime copies of
       `SEGA Rally.exe` and `SEGA Rally_SSE1.exe` with
       `rea_close_hook::import_into`; without `REA_CLOSE_HOOK_ATTACH` it
       only redirects the registry. Its exes' `asInvoker` manifest means
       the VirtualStore never reached it on Windows.
  3. Play and `--check` fail with the `write_verified` mismatches; `--check`
     also fails when the DLL or its import is missing, or the rules don't
     parse (`registry::Config::parse`).
  4. Verify: `sdk/scripts/wine-test` with no key in HKLM; a golden
     snapshot of the env (`REA_REGISTRY`) and the HKCU values; in the real
     game under Wine with the HKLM key removed, the game starts and reads
     its folders; record the Windows check (unelevated) in
     `RUNTIME_NOTES.md`.
- CMR1 needs nothing: its `cmrhooks.dll` already redirects (v0.10.5). It
  may move to `walk HKLM\SOFTWARE\Codemasters\Rally\1.00 ->
  HKCU\Software\Codemasters\Rally\1.00` later.

### Added

- `rea-launcher-close-hook`: a registry redirect configured by
  `REA_REGISTRY` (`registry::{ENV, Root, Key, Rule, Target, Config::parse,
  Config::env_value, Config::map}`). Loaded through the game's import
  table, the DLL wraps the main exe's `RegOpenKey[Ex]A/W`,
  `RegCreateKey[Ex]A/W` and `RegCloseKey` imports when it loads: `FROM ->
  TO` rules send opens of a key and its subkeys elsewhere; `walk` rules
  follow games that open `SOFTWARE` and go down a level at a time, and send
  a step off the rule's path back to `HKLM`. Unmatched opens call the
  original import. Off without the variable. Tested under Wine with a
  stand-in game (reads, writes through a redirected handle, the walk, the
  control).
- `rea_launcher_win32::reg::write_verified(hive, path, &[Value])`: write,
  reopen read-only, compare; `Err(Vec<Mismatch>)` names each wrong value.
  Pure `reg::verify`, `Data`, `When`, `Value`, `Mismatch`, `Problem`.
- `rea_launcher_win32::reg::Key::machine(path)`: `HKLM` with no fallback.
- `launcher-check` rule `virtual-store` (warn).

### Deprecated

- `rea_launcher_win32::reg::Key::machine_or_virtual_store`: see Migration.

### Changed

- STANDARDS, "No admin rights": write HKCU only, never count on the
  VirtualStore; the playbook's new "Registry" pattern.

## [0.5.0] - 2026-11-09

A player who points a launcher at the game's installer gets the game
unpacked, once, without running the installer (CMR2005's code, moved into
the SDK for CMR3, CMR4 and CMR2005).

### Migration

- Nothing required: the installer support is opt-in. To adopt it, follow
  `docs/playbooks/installers.md`: an `InstallerBuild` table,
  `installer::detect` after the installed-game lookup,
  `innoextract::unpack` with the `unpack::show` window, and
  `innoextract_bundle` in `package.sh`. CMR2005 moves its `source.rs`,
  `InnoJob` and unpack window to these at its next bump; its marker file
  becomes `.rea-unpacked` (a folder with the old `.cmr2005-unpacked`
  marker is not the SDK's to replace: rename the marker, or unpack again
  into a new folder).

### Added

- `rea_launcher::installer`: identify an Inno Setup installer by its setup
  program's SHA-256 and its data parts' sizes (an unknown one, or any other
  Inno Setup `.exe`, is left alone and reported with its digest), unpack
  it into a folder of the launcher's own (`begin`/`finish`/`abandon`, the
  `.rea-unpacked` marker: only such a folder is ever replaced or removed),
  resolve innoextract's file collisions with a per-installer list of
  preferred components (CMR4's repack writes `p206.big` twice), and remove
  the files a repack adds that the launcher bundles itself (`drop`:
  CMR3's `dinput8.dll` and `SilentPatchCMR3.asi`, CMR4's dgVoodoo files).
  `check_space`, `unpacked_so_far`, `UnpackJob`.
- `rea_launcher_win32::innoextract`: innoextract.exe started hidden, with
  progress, Cancel (stops only that process and removes its work folder),
  a plain wait when no window can open, and `unpack`, the whole flow.
- `rea_launcher_ui::unpack`: the progress window (the game's title, which
  installer, sizes and time left, "Stop unpacking"; keyboard and pad).
- `packaging/innoextract.sh`: the verified innoextract 1.9 pin lines and
  `innoextract_bundle` for the Windows zip and the AppImage.
- `launcher-check` rule `innoextract`: a launcher that runs
  innoextract.exe pins it and lists it in `THIRD_PARTY.md`.
- `docs/playbooks/installers.md`.

## [0.4.5] - 2026-11-09

From the launchers' 2026-11-09 issues (CMR1 #5, OutRun #1-#3, SRR #3,
Screamer #1).

### Migration

- Nothing required. A launcher whose game reads a folder path into a
  fixed-size buffer (registry `…Path` values) can hand it a path that fits
  with `rea_launcher::paths::fit_path` and
  `rea_launcher_win32::short_path::{short_path, short_path_ahead}`
  (CMR1 0.10.4 has its own copy; move to these at its next bump).
- After `sdk-bump`, the unknown-edition issue form is refreshed only if
  you copy it from `templates/launcher/dot-github/ISSUE_TEMPLATE/` again:
  it now asks for the file size and says what a SHA-256 looks like.

### Added

- `rea_launcher::paths::fit_path` and `rea_launcher_win32::short_path`:
  Windows' short (8.3) name for a folder, for old games with small path
  buffers. CMR1 crashed at `0x49893a` when its runtime folder's path passed
  99 characters (rea-colin-mcrae#5).
- `play.log` and `settings.log` start with a line naming the helper's SDK
  version, the launcher and, when Wine runs directly (the AppImage), its
  version. An OutRun report claimed v0.3.4 while running an older
  AppImage's Wine 11.20 (rea-outrun-2006#2).
- `scripts/tests/version.sh`: the SDK's version strings must agree.

### Fixed

- `rea-play.sh` reported SDK 0.4.3 in v0.4.4 (`REA_SDK_VERSION` wasn't
  bumped with Cargo.toml); the new test catches that.
- The launcher template's unknown-edition form no longer promises that a
  SHA-256 is enough to add a build (Screamer #1: builds that need a byte
  fix need the file read), says a SHA-256 is 64 characters of 0-9 and a-f
  (OutRun #3 posted 20 digits) and asks for the file's size.

### Docs

- AGENTS.md: how to run the toolchain in the `gaming` box when its view of
  `/home` is read-only.

## [0.4.4] - 2026-11-07

The AppImage's portable Wine moves to 11.21: Wine 11.20 crashed at startup
on machines that cannot reserve ~64 GiB of address space (16 GB handhelds
such as the Legion Go S). Wine 11.21 fixes the address-space probe.

### Migration

- Launchers with a portable-Wine AppImage (CMR1, CMR3, CMR4, CMR2005, DiRT,
  OutRun 2006, Sega Rally Revo): bump the SDK tag and re-run
  `scripts/sdk-sync`; `packaging/appimage/tools.pins` now pins Wine 11.21
  and `packaging/appimage/wine/SOURCE.txt` describes it. Verify the built
  AppImage's `wine --version` says 11.21 and the launcher starts on a 16 GB
  machine (or with an 8 GiB address-space cap); the SDK's
  `packaging/tests/appimage-wine.sh` covers the pin/SOURCE match.

### Fixed

- The AppImage's portable Wine is 11.21. Wine 11.20's host address-space
  probe called `mmap()` without `MAP_FIXED_NOREPLACE`, so the hint was not
  honoured and `get_host_addr_space_limit()` sized its page-protection
  table from 1<<63: ~64 GiB of address space per Wine process. Where that
  reservation cannot be made, `calloc()` returns NULL, the wrong assert
  passes, and the first `create_view()` dereferences it — SIGSEGV in
  `ntdll.so+0x787c9`, before any Windows code runs. 11.21 reserves ~8 GiB
  (Wine-Bug 60528, commit 3c49b97b).

## [0.4.3] - 2026-11-05

Fewer antivirus false positives: a player's antivirus flagged CMRLauncher
0.9.0 on Windows (Quiver feedback, 2026-11-04). It injected its hook DLL
into the running game, and like every launcher it had no version
information or icon.

### Migration

- Add a `build.rs` calling `rea_launcher_build::Resources` (product,
  description, company, file name, the AppImage PNG as icon) and
  `rea-launcher-build` in `[build-dependencies]`. The exe then carries
  version information, an icon and a manifest. Verify:
  `i686-w64-mingw32-windres -i <exe> -O rc` lists them. `launcher-check`
  rule `exe-resources` (error from v0.4.3).
- Launchers with the close hook (CMR4, CMR2005): replace
  `Running::message_hook` with `rea_close_hook::import_into` on the
  runtime copy's executable, the DLL next to it, and
  `REA_CLOSE_HOOK_ATTACH=1` in the game's environment (crate README).
  Verify Alt+F4 and window close in the real game. Rule `remote-injection`
  (error from v0.4.3).
- A launcher that injects a hook DLL or writes into the running game
  (CMR1): move the fixes into the runtime copy's file with
  `pe::edit::add_section` and the DLL into its imports with
  `pe::edit::add_import` (rule `remote-injection`).

### Added

- `rea_launcher::pe::edit`: `add_section`, `add_import` (the address table
  optionally inside a fix section), `imports`, `fix_base`,
  `next_section_rva`. Checked by the Wine loader (`rea-launcher-win32`
  tests `pe_import`) and by CMR1 in the real game (race, HD art, Alt+F4).
  When bytes sit right after the section table (Rally.exe's build stamp),
  the table moves to free header space and every other byte stays put.
- `rea_close_hook::import_into`, `DLL`, `ATTACH_EXPORT`, `ATTACH_ENV`:
  the hook DLL loaded with the game and attaching itself, nothing crossing
  processes (tests `attach`).
- `rea-launcher-build`: version information, icon (from a PNG) and manifest
  for a launcher's exe, version information for hook DLLs. The close hook
  DLL carries its own.
- The template has the `build.rs`; STANDARDS has an "Antivirus" section;
  the binary-patching playbook says never to write into the running game.
- `launcher-check` rules `exe-resources` and `remote-injection`.

## [0.4.2] - 2026-11-03

From issue #1 (a native Windows 10 test of the eight Windows launchers)
and CMR3's Xidi 5 and vkBasalt updates. Migration first.

### Migration

- Windows command line (issue #1, a native Windows 10 test of the eight
  Windows launchers): report a command line that fails to parse with
  `report::audience(report::Run::bad_command_line(&args)).mode()` and exit
  `report::BAD_COMMAND_LINE` (2); pass
  `instance::is_action(&args, &[own actions])` as the second start's
  `action`, `--check` included; build the Windows program with
  `windows_subsystem = "windows"`. `launcher-check` rules
  `bad-command-line` and `action-flags` (errors from v0.4.2) and
  `windows-subsystem` check these. Verify: `Launcher.exe --bogus-flag`
  from PowerShell prints the usage and exits 2 with no dialog; `--setup`
  or `--check` with the window open exits 5.
- `launcher-check` has five more new rules; run it after bumping. Errors:
  `release-notes` (no `notes: generate` in build.yml), `watch-pins` (a
  watched component pinned to anything but its release's uploaded file),
  `process-listing` (scripts that print other processes' command lines or
  environments), `real-game-gated` (a test that runs the real game without
  an opt-in variable, or with a visible gamescope). Warning:
  `unwatched-pins` (a pinned GitHub release with no weekly watch; add it
  to `packaging/upstream-watch.txt` and copy the template's
  `.github/workflows/watch-upstream.yml`). Of the released launchers, CMR4,
  CMR2005, DiRT and Sega Rally Revo get that warning; none gets an error.

### Added

- `report::Run::bad_command_line` and `report::BAD_COMMAND_LINE`: a parse
  error is reported like a command (the terminal; a dialog only when
  nobody sees it) and exits 2 in every launcher.
- `instance::ACTION_FLAGS` and `instance::is_action`: the family's action
  flags (`--check`, `--setup`, `--download-*`) in one place.
- The README playbook and template: a SmartScreen sentence for the
  unsigned Windows build, and every registry entry in "Where things live".
- `Ledger::known_with_earlier(rel, current, earlier_digests)`: after a
  component update, a file an earlier release installed before the ledger
  still counts as the launcher's own, so it is replaced instead of refused
  (from CMR3's Xidi 4.3.1 → 5.0.0 update).
- The launcher template has a weekly `watch-upstream` workflow and an
  empty `packaging/upstream-watch.txt`.
- STANDARDS: real-game tests are opt-in; other processes' command lines
  are secrets like environments. The components playbook says which file
  to pin and lists the steps for moving a pin to a new version.

### Fixed

- `upstream-watch.yml` no longer reports a component as updated every
  week when its pin is a commit or tag archive rather than the file the
  release uploads (CMR3's vkBasalt); it skips such a pin with a warning in
  the run summary.

## [0.4.1] - 2026-11-02

Fixes found by v0.4.0's CI. Launchers bumping from v0.3.x go straight to
v0.4.1 (v0.4.0's Migration section applies).

### Added

- `scripts/wine-test` prints what each failing test printed (its panic
  message and output, at most 40 lines), not only its name, so a CI log
  says why; `--details-from LOG` reads a saved log.

### Fixed

- The close hook's `close_on = alt_f4_state` also requires the game's
  window to be visible before it acts: a hidden window is never what the
  player looks at, whatever the system reports as the foreground window.
- The close hook's Alt+F4 test no longer fails on Ubuntu's Wine (CI
  runners), which ends the hidden stand-in game by itself with exit 0;
  the test checks that the hook didn't act (its exit code), and the
  in-front case says SKIPPED with the reason where that Wine can't run it.
- The SDK's scaffold job runs `launcher-check` on the scaffold as
  generated, before its SDK dependencies point at the checkout.

## [0.4.0] - 2026-11-02

Mistakes the family made, turned into SDK functions a launcher can't get
wrong and a conformance check (`scripts/launcher-check`) that fails CI when
a launcher repeats one. Native-Linux launchers get an error window, a
single-instance lock and pad navigation.

### Migration

- **Who sees a message: `report::audience`** (CMR1, CMR3, CMR4, DiRT,
  CMR2005, every new launcher). Replace any hand-made `interactive`
  (`!no_window`, `!linux`, a local `audience.rs`) with
  `rea_launcher_win32::report::audience(Run { command, no_window,
  settings_only, linux }).mode()` filled from the parsed flags (or
  `Run::from_args(&args, &["--controllers"])`), and delete the local copy.
  What players notice: under Wine (`<id>-play`, the AppImage, Proton) a
  wrong game folder, an unknown build or "already running" in the game run
  now shows a dialog instead of looking like a game that never started.
  `--settings --linux` and `--check --linux` show none (the window or the
  helper reports). Verify: the launcher's tests call
  `report::Audience::of` for its helper's command lines.
- **DLL overrides: only ours are removed** (SRR, DiRT, every launcher
  calling `wine::app_dll_overrides`). No code change. Values written from
  v0.4.0 on are recorded under
  `HKCU\Software\rea-launcher\DllOverrides\<exe>`;
  `remove_app_dll_overrides` deletes only recorded values. Values written by
  v0.3.3 have no record: they are now reported in the new
  `Applied::matching` field and kept when the component is turned off (with
  the component's DLL gone from the runtime a leftover `native,builtin`
  falls back to Wine's builtin). Code building an `Applied` literal adds
  `matching`; log it next to `ours`.
- **Second start: `instance::AlreadyRunning::second_start`** (SRR, DiRT,
  CMR4, CMR2005, Screamer). Replace local `instance.rs` `Second`/
  `SecondStart` and local window lookups with
  `running.second_start(action, Window::Own(TITLE))`, exit with
  `exit_code()` (0, or `instance::ALREADY_RUNNING` = 5) and report
  `message(game)` with the run's audience. Before Play, refuse with
  `SecondStart::Busy` when `process::find_running(&runtime_exe)` is not
  empty. CMR4 (1) and CMR2005 (0) change their refused-second-start exit
  code to 5. A `match` on `instance::Window` needs arms for `Own` and
  `ClassTitle`.
- **Fresh prefix, settings window: `gpu::prefer_glx_or_restart`**
  (CMR2005, the template, every eframe launcher under Wine). Replace
  `gpu::prefer_glx()` before the window with
  `match gpu::prefer_glx_or_restart(guard) { Glx::Restarted { exit_code } =>
  exit(exit_code as i32), Glx::Ready { instance, warning } => … }`.
- **Close hook `Requests` literal**: has a new field `alt_f4_state`; code
  building `Requests { … }` adds it. `Config::parse` users: nothing.
- CMR2005: delete `palette::light_widgets` and its calls; keep the palette
  test. Dark palettes: no visible change (egui's dark fills kept).
- Every launcher with a disabled chip row/switch outside spec rows: one
  more note line under it. OR: its `chip_row`/`bool_row` write
  `disabled.unwrap_or(row.description)` — now the reason shows twice;
  pass `row.description` or move to `spec_row_with`. Screamer: its
  `pad_off_reason` note under a disabled row duplicates too. SRR/CMR3
  (hover-only reasons) gain the visible note; nothing to change.
- Disabled switches show the saved value; tests reading `checked` on a
  disabled switch see it.
- Disabled look/game cards show the reason instead of the note/subtitle.
- Stepped rows (`RowOptions::steps`): a saved value between steps gets
  its own chip; a spec with `unset_label` gets the unset chip first.
- DiRT Rally: replace `jspad` with `pad::joystick::Joysticks`; route
  `linux::run`'s errors through `report::fatal` (`Mode::Play
  { interactive: !no_window }`, the unknown-edition issue form as `link`);
  `--help`/`--check` with `Mode::Command`.
- Optional: SRR `option_row`, OR `chip_row`, CMR3 `option_chips` for
  resolution → `RowOptions::sizes`; CMR3 FOVS + `with_saved` →
  `steps` + `unset_label`; CMR3 `xidi::note` → `RowOptions::notes`;
  OR's hand-drawn caption plate → `photo_caption_plated`.
- Play helper: `--play` / a plain start while the game runs exits 5, not
  0 (CMR1's and CMR3's `linux/tests/supervision.sh` only compare the
  output text, so they still pass; a test under `set -e` would not).
  CMR1: drop the local `rea_wineserver_wait`/`rea_hook_before_settings`
  override (83dacbb) once its launcher exits 5 (or keep exiting 3: also
  handled).
- Launchers with a `*_look_size` hook (CMR1, CMR2005, CMR4, OR) replace it
  with `REA_LOOK_SIZES` (and drop `look resolution` from REA_HELPER_KEYS
  if only listed for that).
- Snapshot tests: replace the local `check()` with `rea_launcher::snapshot!`
  (or `snapshots!().update_var("<ID>_UPDATE_SNAPSHOTS")`), drop the
  manual `.replace(env!("CARGO_PKG_VERSION"), "<version>")`. A stored
  snapshot with the literal version now fails: regenerate it.
- DiRT Rally: `copy.rs`'s measuring thread → `sync_with_progress` +
  `ProgressCounter`; native start → `instance::single` and exit
  `running.exit_code()`.
- launcher-ci now runs a `secrets` job by default (`secret-scan: false` to
  opt out); a repo with a false positive adds `.gitleaksignore` or
  `.gitleaks.toml`.
- CMR1: mark `cmr-hooks` with `[package.metadata.rea] wine-test = false`
  and drop `--exclude cmr-hooks` from `wine-test-args` (both work).
- Hosted pins in a release other than `thirdparty` add `tag=<release>`.
- Run `sdk/scripts/launcher-check` and fix every error; CI runs it now
  (`conformance: true`). Rules marked "from v0.4.0" turn from warnings into
  errors with the bump.
- Owner-approved DRM exceptions need a waiver line: CMR3 (DRM-free 1.1 via
  SilentPatch's patcher), Sega Rally Revo (NoDVD build), OutRun 2006
  (OutRun2006Tweaks' DRM-free exe), DiRT Rally (pre-activated copies):
  `drm-exception: owner decision <date>, <why> (<where recorded>)`.
- A native-Linux launcher with two `launcher-ci` jobs passes
  `conformance: false` to the Windows-tests job (one run is enough).

### Added

- `report::Run`, `report::Audience` (`Audience::of(run, wine)`,
  `.mode()`), `report::audience(run)` (Windows), `report::COMMAND_FLAGS`,
  `Run::from_args(args, extra_commands)`: who may be watching a run, from
  the family flags; tested for all 32 combinations of the four flags and
  Wine.
- `instance::Window::Own(title)` (a visible window with the title in a
  process running this launcher's exe: eframe windows all share winit's
  class, and a title alone matched Explorer folders and the game's
  window) and `Window::ClassTitle(class, title)`.
- `instance::SecondStart::{Focused, Busy, WindowOpen}` with `decide`,
  `exit_code`, `message(game)`, `log_line`; `instance::ALREADY_RUNNING`
  (5); `AlreadyRunning::second_start(action, window)`; pure
  `instance::is_own_window`, `instance::same_image`.
- `process::find_running(image) -> Vec<u32>` (Toolhelp32 +
  `QueryFullProcessImageNameW`) and `process::image_path(pid)`: a launcher
  killed while its game ran no longer lets a second game start from the
  same runtime copy.
- `gpu::prefer_glx_or_restart(Option<Guard>) -> Glx`,
  `gpu::GLX_RESTARTED_ENV`, `gpu::needs_restart`: on a fresh Wine prefix
  the launcher runs itself again once so the settings window draws through
  GLX on the first start.
- Close hook: `close_on = alt_f4_state` — for games with an exclusive
  DirectInput keyboard (CMR2005), the hook reads Alt+F4 from the keyboard
  state on any message while the game's own window is in front, once per
  press. Off by default. `rea_close_hook::Chord`.
- `wine::owned_key`, `wine::step` → `wine::Step`, `wine::removable`,
  `Applied::matching`.
- `theme::visuals(&Palette)` (the egui style the theme installs) and
  `Palette::is_light()`.
- `report` (native Linux messages): `report::native_audience(Mode, Native) ->
  NativeAudience { Terminal, Window, LogOnly }`, `Native { stdin_terminal,
  stderr_terminal, display }` + `Native::here()` / `Native::desktop()`,
  `Message { title, text, link: Option<Link { label, url }>, details }`,
  `report::fatal(&Palette, &Metrics, &Message, Mode) -> NativeAudience`,
  `report::show` / `show_with(…, buttons)`, `report::message_ui` +
  `MessageState` + `Action`, `report::pad_closes`, `report::WINDOW_SIZE`.
  A double-clicked native launcher that fails before its window now shows
  the error (with the issue link, Copy details and OK) instead of exiting
  silently.
- `pad::joystick` (Linux): `Joysticks::new()`, `Joysticks::buttons() -> u16`
  (XInput bits for `PadNav`), `Joysticks::with_scan(every, scan)`,
  `Joysticks::count()`, `State`, `devices(dir)`, `RESCAN`.
- Spec rows: `RowOptions::notes` (per-value notes by cfg text),
  `RowOptions::sizes: Option<SizeChips { screen }>` (resolution chips),
  `spec::size_choices`, `spec::SizeChoice`, `spec::COMMON_SIZES`,
  `spec::step_choices`.
- `widgets::photo_caption_plated` (wrapped caption on a solid `panel`
  plate), `widgets::disabled_reasons`, `widgets::join_sentences`.
- `testing::click_in_view(&mut harness, role, label)`.
- `rea_launcher::testing`: golden snapshots that survive a release bump.
  `rea_launcher::snapshot!("help.txt", text)` compares with the calling
  crate's `tests/snapshots/`, stores its `CARGO_PKG_VERSION` as
  `<version>`, refuses a stored snapshot that still holds the version,
  treats CRLF as LF, and names the first differing line.
  `REA_UPDATE_SNAPSHOTS=1 cargo test` writes them;
  `rea_launcher::snapshots!().update_var("CMR3_UPDATE_SNAPSHOTS")` keeps a
  launcher's own variable. (A help snapshot with the version broke the
  CMR3, CMR4 and OR tag builds.)
- `runtime::sync_with_progress(game, runtime, policy, manifest, &mut |p| …)`
  with `runtime::Progress { files_done, files_total, bytes_done,
  bytes_total }` (`fraction()`, `finished()`) and `runtime::ProgressCounter`
  (`new`, `set`, `get`; clones share) for a window showing "12 of 40 GB".
- `rea_launcher::instance::single(name) -> Result<Guard, AlreadyRunning>`:
  a `flock` lock for native Linux launchers (`$XDG_RUNTIME_DIR/
  rea-launcher-<name>.lock`), released by the kernel however the process
  ends; `single_at(path)`, `lock_path(name)`, `Guard::is_held/path`,
  `AlreadyRunning::exit_code()`, `instance::ALREADY_RUNNING = 5` (same as
  the win32 lane's).
- Play helper: `REA_LOOK_SIZES="original=640x480 steam_deck=1280x800
  enhanced=screen"` (+ `REA_LOOK_KEY`, default `look`) sizes gamescope
  from `--look` / `look =` as the launchers resolve it (this run's
  `--resolution`, its `--look`, the file's `resolution`, its look;
  `resolution = auto` = the look, else the screen). Look/resolution flags
  are read without listing them in `REA_HELPER_KEYS`.
- Play helper test seam `REA_GAMESCOPE_HEADLESS=1` (only with
  `REA_TEST=1`): gamescope `--backend headless`.
- Secret scanning: launcher-ci.yml `secrets` job (input `secret-scan`,
  default true) and the SDK's ci.yml `secrets` job, gitleaks 8.30.1
  (SHA-256 pinned), whole history + tree, every push and PR; findings show
  file, line, commit and rule, never the match. `scripts/prepush-scan
  [--all | --range A..B] [--no-tree] [repo]` scans what a push would
  publish (`@{upstream}..HEAD`) and the tree at HEAD the same way (exit 0
  clean, 1 findings, 2 tool error; `REA_GITLEAKS`, `REA_NO_FETCH`).
  Without a `.gitleaks.toml` the SDK allowlist skips play-script `*_KEY=`
  settings (the only false positive found; every launcher scans clean).
  dev-check runs it when gitleaks is installed; sdk-sync vendors it.
- `scripts/release [--date D] [--no-test] VERSION [repo]` (vendored as
  `sdk/scripts/release`): bumps the crate launcher-release's `package:`
  names (never the first crate; Cargo.toml or `[workspace.package]`),
  dates the Unreleased CHANGELOG section in the repo's own heading style
  (Keep a Changelog links moved on) or dates an undated `## X`, runs
  `cargo test --locked --workspace` after the bump, checks
  release-notes.sh, commits `chore: release vX`, annotated tag `vX`. Never
  pushes; any failure restores the files; refuses a dirty tree, an older
  or existing version, no/several/unknown package.
- `packaging/release-notes.sh --since vX VERSION`: every section after vX
  up to VERSION, with headings (fix-forward releases); launcher-release.yml
  input `notes-since` (a tag or `latest-release`).
- pins.sh: `REA_NO_FETCH=1` offline mode (destination, cache, `file://`
  only; says which pin is missing); a pin's `tag=RELEASE` word names its
  own mirror release (`pin_tag NAME`; `pin_mirror_url` uses it before
  `PIN_MIRROR_TAG`); mirror.yml uploads one release per tag.
- sdk-sync vendors `scripts/launcher-check` (guard lane's conformance
  check; launcher-ci runs `sdk/scripts/launcher-check --github`), checked
  by `--check` like every vendored file.
- wine-test: crates marked `[package.metadata.rea] wine-test = false` are
  excluded from `--workspace` runs; launcher-ci input `wine-test-exclude`.
- `scripts/launcher-check [--github] [--explain RULE|all] [--list] [repo]`:
  checks a launcher repository against the family rules a file can show,
  one line per problem (`error[rule] file:line: …` + `fix: …`), exit 1 on
  errors. 33 rules, from the mistakes v0.3 launchers shipped: golden
  snapshots (missing, holding the crate version, not using
  `rea_launcher::snapshot!`), hand-made audiences (`!no_window`, `!linux`,
  `console::output`), the Windows instance guard and the native-Linux
  lock, window lookup by title/class, native-Linux error window and pads,
  `prefer_glx` without restart, hand-made widget fills, bundled Microsoft
  DLLs without a Wine override, own fixes without a draft in
  CONTRIBUTIONS.md, README outline/order/Contributing link/issue links/
  versioned links, AGENTS.md pointer and copied STANDARDS, SDK workflow
  calls and one SDK tag across Cargo, `sdk/VERSION` and workflows, lld per
  Windows target, `wine-tests`, `--look`, a test naming every option, quit
  paths in RUNTIME_NOTES, the unknown-edition and bug-report forms (with
  "What worked"), `sdk-update.yml`, DRM exceptions. Rules that need a
  v0.4.0 API are warnings for launchers still on v0.3.x and errors from
  v0.4.0. Owner exceptions: `.rea-check-waivers` lines `rule: reason`
  (shown with the reason, never failing; unknown rules, empty reasons and
  stale waivers are reported).
- `launcher-ci.yml` input `conformance` (default true): runs the vendored
  `sdk/scripts/launcher-check --github` after the `sdk/` drift check;
  errors fail the job, warnings are annotations.
- Scaffold (`scripts/new-launcher`, `templates/launcher`): golden snapshots
  (`tests/snapshots.rs` + `tests/snapshots/`: `--help`, the `launcher.cfg`
  template, the first run, every look on four screens) through
  `rea_launcher::snapshot!`; who sees a message through
  `report::audience` (`Invocation::run()`, `audience(wine)`, test of the
  helper's command lines); one instance through `instance::single` +
  `second_start(action, Window::Own(WINDOW_TITLE))` and
  `process::find_running` before Play; `gpu::prefer_glx_or_restart`;
  `WINDOW_TITLE` = "<Game> Launcher" (never the game's title); the weekly
  `sdk-update.yml` caller; a "What worked?" checklist in the bug report;
  CONTRIBUTIONS.md with an id column, RESEARCH.md "Our own (draft C1)"
  and "Owner decisions", RUNTIME_NOTES.md "Quitting and leftovers" table.
  A fresh scaffold passes `launcher-check` with no errors (tested in
  `scripts/tests/new-launcher.sh`).
- Docs: STANDARDS "What a machine can check, it checks", "Every fix of our
  own gets a draft", "DRM exceptions", audience/instance APIs named,
  window title rule, snapshot helper; new-launcher playbook "Patterns"
  (native Linux recipe, old native Linux ports, installer source, portrait
  monitor, saves via registry, test notes); ci-and-releases: native-Linux
  two-job shape, `conformance`, pre-push scan, release via
  `scripts/release`, gentle polling + `gh release view`; readme playbook:
  headless screenshots, DRM wording; contribute-back and sdk-change: the
  draft rule, "When a launcher repeats a mistake". Skills `rea-new-launcher`
  and `rea-sdk-change`: run launcher-check before every commit and before
  a release; its errors block.
- `launcher-check` rule `look-sizes`: a Linux helper whose launcher has
  looks must declare `REA_LOOK_SIZES`; the scaffold declares its three
  looks' sizes.

### Changed

- **Play helper exit codes**: a start while our game runs (`--play`, and
  the plain/settings start) exits **5** (`REA_EXIT_RUNNING`) instead of 0.
  The settings window's 5 (the launchers' `ALREADY_RUNNING`) prints
  "another launcher (or its game) is already running; nothing started"
  and the helper exits 5. After a 5 or a 3, no `wineserver -w` (CMR1
  83dacbb's workaround is now built in). The inner script exits 5 without
  waiting for, or `wineserver -k`-ing, another launcher's game when the
  launcher refuses a play run with 5.
- `REA_FLAG_SWITCHES` default adds `--help --version`.
- `rea_game_alive` ignores a process whose environment names another
  `WINEPREFIX`/`WINECONFIGDIR` (only that value is read, nothing printed;
  unreadable or prefix-less environments still count, so the wait never
  ends early). The inner script gets `REA_GAME_PREFIX`.
- wine-test exports `LANG=C.UTF-8 LC_ALL=C.UTF-8`.
- appimage-wine.sh reads the Wine version from the archive's top folder
  first (a `file://` pin named by its checksum builds offline).
- `scripts/new-launcher` stamps `sdk/VERSION` with the tag it pins
  (`sdk-sync --tag`), also from an untagged SDK checkout.
- Template: the `game` option's description no longer names the game (so
  the `launcher.cfg` snapshot doesn't depend on the title's length); the
  program tests run with `--linux` (under Wine a player's run shows
  dialogs, which would hang a headless test); a bad command line is
  reported as a command (terminal, or a dialog when nobody sees one).

### Fixed

- `wine::remove_app_dll_overrides` deleted a value the player had set when
  it equalled the launcher's (DiRT review). Ownership is now recorded when
  the launcher writes, and only recorded, unchanged values are removed; a
  value of ours the player changed becomes theirs.
- Light palettes (CMR2005) got dark-grey egui widgets under dark text
  (~1.5:1) that `contrast_problems` could not see. Light bases now start
  from `Visuals::light()` with widgets filled from `panel` (hover +6 % ink,
  pressed +12 %), ink strokes and links; `Palette::pairs` checks ink on
  every egui widget fill and state, tooltips, and the link colour.
- Disabled controls write their reason on the window (pad players never
  hover): under a chip row, under a switch's label, in place of a card's
  note/subtitle, in place of a spec row's description.
- A disabled switch shows its saved value (it looked off).
- A look card's description no longer doubles the full stop when the note
  ends with "." and a reason is appended (SCR); spec-row descriptions are
  `description. reason` (were `description reason`).
- sdk-bump no longer clones into `~/.cache`: `$REA_SDK_CACHE`, else the
  launcher's ignored `.work/sdk-checkout`, else a temp folder it removes;
  it no longer rewrites Cargo.toml files under `.work/`, `target/` or other
  ignored folders (SCR).
- sdk-sync `--check` with an SDK checkout at the recorded commit but with
  uncommitted changes compared with the dirty tree (false drift); it now
  goes through a clone of the recorded commit.

### Documentation

- Wine replaces a DLL whose version resource names Microsoft as the vendor
  with its builtin even from the program folder; bundled redistributables
  (`d3dx9_*`, `d3dcompiler_*`, `xinput1_3`, `msvcp140`, …) need
  `app_dll_overrides`. Other vendors' DLLs (DXVK, dgVoodoo, Xidi) win by
  default (Sega Rally Revo's finding). In the win32 README and the `wine`
  module docs.

## [0.3.3] - 2026-11-02

Wine DLL overrides that actually reach the game, found in a real-game run.

### Migration

- **Bundled DLLs under plain Proton/Steam** (every Wine launcher that
  ships a DLL Wine also has: d3d9/dxgi for DXVK, d3dx9_*, dinput8 for Xidi
  or OutRun2006Tweaks, dsound…): `WINEDLLOVERRIDES` set in the game's
  environment block by `Launch::env` is ignored by Wine's loader. Before
  starting the game, under Wine, call
  `rea_launcher_win32::wine::app_dll_overrides(game_exe_name, &[(dll,
  DllMode::NativeThenBuiltin), …])` (it writes
  `HKCU\Software\Wine\AppDefaults\<exe>\DllOverrides` only where no value
  exists), and `remove_app_dll_overrides` when the component is turned
  off. Keep the environment value too (harmless). Verify: start the
  launcher's exe directly with `wine` (no `<id>-play`, no
  `WINEDLLOVERRIDES` exported) and check the game loads the bundled DLL
  (`WINEDEBUG=+loaddll` shows `native` for it).

### Fixed

- `process::Launch`: documented that Wine ignores `WINEDLLOVERRIDES` in
  the child's environment block (proved by a Wine test with a native
  stand-in DLL: the default loads the program folder's copy, the block
  changes nothing, the AppDefaults registry key is honoured).

### Added

- `wine::app_dll_overrides` / `remove_app_dll_overrides` (per-program
  `DllOverrides`, the player's values kept, ours removed only while
  unchanged), `wine::DllMode`, `app_defaults_key`, `plan`;
  `reg::Key::delete_value`.

## [0.3.2] - 2026-11-02

Fixes from the regression reviews of the five launchers on v0.3.x.

### Migration

- **Errors reach the player under Wine** (CMR3, CMR4, every launcher that
  reports errors): replace `console::output` + `dialog::message` for
  player-facing errors with `report::fatal(title, text, Mode::Play {
  interactive: !no_window })`; keep `Mode::Command` for `--help`/`--check`
  output. Verify under `<id>-play` with a wrong game folder: a dialog
  appears and `launcher.log` has the line.
- **Helper value comparisons** (CMR3, and any game hook that compares a
  `launcher.cfg` value): replace `$(rea_get_key postfx)` comparisons with
  `$(rea_get_value postfx)` and `[ "$(rea_get_key dxvk)" = off ]` with
  `rea_is_off dxvk`. Verify with `cmr3-play --play --postfx Color`
  (play.log shows the vkBasalt layer) and `--play --dxvk False --postfx
  color` (the "needs DXVK" note).
- **Action flags while another instance is open** (`--download-*`): report
  and exit non-zero instead of exiting 0 silently
  (`AlreadyRunning::is_window_found`). Verify by running the flag with the
  settings window open.

### Fixed

- `cfg::parse_args`, `cfg::parse_args_with` and `cfg::spec::parse_args`
  accept `--key=value` as well as `--key value`, and read an underscore
  spelling of a hyphenated flag (`--display_mode`) as a fallback — both
  as SDK v0.1 did, and launchers' scripts relied on them. A value-less
  switch given `=value` is refused.
- `fsx::install`, `fsx::write_atomic` and `fsx::install_copy` leave a file
  that already holds exactly those bytes alone: no temp file, no rename
  (which can fail over a DLL the game has loaded), no flush. `install_copy`
  still replaces a hard link to its source, or a read-only copy, with a
  writable copy. SRR rewrote about 70 MB of DLLs every launch.
- Play-time errors under Wine never reached the player since v0.3.0's
  console pattern: `<id>-play`, the AppImage and Proton redirect stdout to
  a log, so `console::output` chose the terminal. New
  `rea_launcher_win32::report::{fatal, note}(title, text, Mode)`:
  `Mode::Command` (`--help`, `--check`) prints and shows a dialog only when
  nobody sees the terminal (under Wine a redirected stdout counts as
  unseen); `Mode::Play` always shows a dialog when interactive and prints
  too. `report::route` is the tested decision table.

### Changed

- `rea-play.sh` compares values the way the launchers parse them: the
  resolution, `REA_ORIGINAL_WORDS`, the scaler and `REA_WINDOWED_KEY`
  against `REA_WINDOWED_VALUES` match in any case, so
  `--display-mode Windowed` (or `display_mode = Borderless`) now skips
  gamescope. A `--flag=value` argument reaches the launcher as
  `--flag value`, which every launcher's parser reads.

### Added

- `ledger::Ledger::batch(|ledger| …)`: installs and take-outs inside save
  the ledger once at the end (also when the work fails part way), instead
  of once per file.
- `instance::AlreadyRunning::is_window_found(window)`, and the documented
  pattern for action flags (`--download-*`, `--check`) while another
  instance is open.
- `rea-play.sh`: `rea_get_value KEY [FILE]` (the value lowercased, for
  comparisons), `rea_is_on`/`rea_is_off KEY [FILE]` (`on|true|yes|1` /
  `off|false|no|0`, any case; unset is neither).

## [0.3.1] - 2026-11-02

### Added

- `launcher-ci.yml` input `extra-build`: commands after the workspace
  release build (e.g. a dependency's DLL such as `rea-launcher-close-hook`).
- `sdk-sync --check --against-head`: compare with this SDK work tree.

### Changed

- `CHANGELOG.md`: each release lists every change a launcher must act on
  as its own bullet in a `### Migration` section (v0.2.0 and v0.3.0 moved
  there, wording unchanged); CONTRIBUTING's "Before tagging" requires it.
- `launcher-ci.yml` `imports-check` also checks every `.exe`/`.dll` in
  `package-dir` (folders and zips, third-party DLLs included).

### Fixed

- `sdk-bump` (and so the `sdk-update` pull requests) missed Migration
  notes written inside Added bullets (the lld rule, `Pin::name`,
  `REA_HELPER_KEYS`): it reads each release's `### Migration` section, and
  for older releases every bullet that mentions **Migration**.
- `sdk-sync --check` compared with this SDK checkout's HEAD instead of the
  version recorded in the launcher's `sdk/VERSION`, so a launcher pinned to
  an older tag showed false drift; it now runs that version's own
  `sdk-sync` from a temporary `git clone --shared`.

## [0.3.0] - 2026-11-02

### Migration

- Every launcher sets
  `rustflags = ["-C", "link-arg=-fuse-ld=lld"]` under each
  `[target.*-pc-windows-gnu]` it builds (x86_64 too); verify with
  `sdk/packaging/check-lld.sh <target>` and, after a release build,
  `sdk/packaging/check-imports.sh target/<target>/release/*.exe` ("ok").
- `widgets::folder_field(ui, value, label, hint, pick)` takes
  the field's label: it is the text field's accessible name (it was the
  placeholder hint, which is now the description). Pass the heading shown
  above the field (e.g. `"Game folder"`); verify with a kittest
  `get_by_role_and_label(Role::TextInput, "Game folder")`.
- `LookCard` and `GameCard` have a `disabled` field: struct
  literals without `..Default::default()` add `disabled: None`.
- `Pin::name()` (and so
  `Pin::dir`) now drops any short extension, not only `.zip`
  (`setup.exe` → `setup`; `tool-v1.2` stays), so a non-zip download's
  folder is no longer the file itself.
- (CMR3): delete the local
  `rea_hook_command`/`one_run_cfg` and set
  `REA_HELPER_KEYS="scaler postfx resolution display_mode dxvk"`; verify
  with `cmr3-play --play --scaler fsr` (play.log shows `-F fsr`) and a
  plain `--play` afterwards (back to launcher.cfg's scaler).

### Added

- `cfg::spec::OptionSpec`: `with_needs`/`with_placeholder` replace the
  generated value texts (e.g. "10–240 or unlimited", `<program>` for a
  path); `with_value_aliases(&[("true", "on"), ("off", "0")])` reads other
  spellings silently, and an alias naming a number outside a `Range` is a
  special value (the off word: `fps_limit = off` → 0, listed by `needs` and
  the placeholder); `OptionSpec::removed(key, why)` declares a key the
  launcher dropped: accepted and ignored in the file and as a flag, left
  out of `usage`/`template`/parity, and commented out by
  `spec::retire_removed` on save (`spec::active` lists the other rows);
  `spec::usage_with(specs, style, &[(switch, description)])` lists the
  value-less launcher switches in the same aligned column.
- `ledger::Ledger::take_out_keep_game`: removes our file without bringing
  the game folder's own copy back (OR: a repack's SpecialK `d3d9.dll`).
- `log::Log::info`: log-only lines.
- `download::install_with(pin, root, free, fetch, job, extract)`: the
  launcher's own extractor (a `.cab`, an installer) runs into a temporary
  folder that is marked complete and renamed into place like a zip;
  `Job::set_phase` lets it report progress; `download::unzip` is the zip
  extractor `install` uses.
- `rea-play.sh` one-run flags: `REA_HELPER_KEYS` lists the `launcher.cfg`
  keys the helper reads itself (e.g. `scaler resolution display_mode
  postfx dxvk`). `x-play --play --scaler fsr --resolution 1280x720` still
  passes the flags to the launcher, and for that run `rea_get_key` returns
  them over `launcher.cfg` (gamescope size/filter/windowed skip, hooks such
  as postfx); the file is never written. `REA_FLAG_SWITCHES` names the
  value-less flags.
- `scripts/sdk-bump vX.Y.Z [repo]` (vendored as `sdk/scripts/sdk-bump`):
  moves a launcher to an SDK tag in one step (Cargo tags and `cargo
  update`, `sdk/` re-vendored, reusable workflow refs) and prints the
  Migration items in between; idempotent, refuses a dirty tree or a
  downgrade without `--force`.
- Reusable `sdk-update.yml`: a launcher's scheduled workflow opens or
  updates a PR `sdk-update/vX.Y.Z` with the bump and its Migration items;
  never merges.
- `compat.yml`: the SDK canary builds and tests all five launchers against
  the SDK under test (Cargo `[patch]`, re-vendored `sdk/`, fmt, tests,
  clippy, linux/tests, Wine), with an allow-failure list.
- CONTRIBUTING.md: "Before tagging" checklist (canary, Migration items that
  say what to do and how to verify).
- `packaging/check-imports.sh FILE…`: every import of a built PE32/PE32+
  program must belong to an import descriptor (GNU ld 2.47 leaves some out,
  for i686 and x86_64); names the orphans. `packaging/check-lld.sh TARGET…`:
  `.cargo/config.toml` links each Windows target with lld. `launcher-ci`
  runs both (`imports-check`, default on) and always installs lld for a
  Windows target.
- SDK CI `scaffold` job: generates a launcher with `scripts/new-launcher`
  and runs its checks (fmt, tests, clippy host and i686, linux and package
  tests, lld and import checks, Wine tests) against this checkout.
- `scripts/clean` (vendored as `sdk/scripts/clean`): dry-run list of
  `target/`, `dist/` and the `.work/` entries in `.work/.task-created` with
  sizes; `--yes` removes exactly those (inside the repo, ignored, untracked,
  no symlinks out; `--keep`, `--work-all`).
- `sdk-sync` vendors `docs/STANDARDS.md` and `docs/playbooks/*.md` to
  `sdk/docs/`; the launcher template's `CLAUDE.md` imports
  `@sdk/docs/STANDARDS.md`, and its `AGENTS.md` points there instead of
  copying the rules.
- `pins.sh`: the `hosted` pin word (no licence; the owner decided to host
  it) and `pin_hosted NAME`; `mirror.yml` uploads `hosted` pins only with
  `include-hosted: true`, and its `pins` input takes folders of one-pin
  `<name>.txt` files and globs as well as pin files.
- `scripts/wine-test`: the private prefix uses Wine's null graphics driver
  (`HKCU\Software\Wine\Drivers` `Graphics=null`), so tests that create
  windows run headless without setting it; an existing prefix gets it once.
- `rea_launcher_win32::instance::single(name)`: one launcher per user
  session (named mutex in `Local\`); `AlreadyRunning::bring_to_front`
  focuses the running launcher's window.
- `process::Running::close_gracefully(timeout)` (`WM_CLOSE` to the child's
  top-level windows, then `TerminateProcess` as a last resort; reports
  `Closed::{AlreadyExited, Closed, Terminated}`), `Running::is_alive`,
  `Running::exit_code`, `process::top_level_windows(pid)`.
- New crate `rea-launcher-close-hook`: CMR4's close hook made generic, a
  `WH_GETMESSAGE` hook DLL configured per game without recompiling
  (`REA_CLOSE_HOOK` or `rea_close_hook.ini`: window class, which requests,
  and the strategy: terminate, exit, quit, post_quit, keys, post_keys).
- `OptionSpec::unset_label("As the game")` and in `rea-launcher-ui`'s
  `spec_row` a first chip for it on `Toggle`/`Choice` rows (a toggle then
  becomes tri-state chips); choosing it writes the empty text, which the
  launcher clears from `launcher.cfg`. `spec::choices(spec)` lists a row's
  chips.
  A removed row (`OptionSpec::removed`) draws nothing and is not recorded
  for parity; draw rows from `spec::active(specs)`. The refused-value line
  uses the row's `needs` (its `with_needs` text when set).
- `spec::spec_row_with(.., RowOptions { disabled, steps })`: a disabled
  reason on any row (hover text and accessible description), and `Range`
  rows drawn as chips with given steps instead of a slider.
- `widgets::photo_caption(ui, strip, alt, lines)`: the photo strip's
  caption (title, text and credit lines), exposed to AccessKit as an image
  named by `alt` plus one label with every line.
- `widgets::name_control(response, label, description)`: names any control
  for screen readers (a chip row's group label and description).
- `LookCard::disabled` / `GameCard::disabled`: a reason; the card is
  dimmed, ignores clicks, and is disabled with the reason for screen
  readers.
- `tabs_bar`: Ctrl+Tab / Ctrl+Shift+Tab and Ctrl+PageDown / Ctrl+PageUp
  switch tabs (wrapping); the tabs are a tab list for screen readers.
- `footer`: while Play is not ready, the hint is the plate's accessible
  description (why it is disabled).
- `testing::harness_sized(.., size, ..)` for launchers whose window is not
  880×640 (OR 880×760, Screamer 980×700); the docs show
  `scroll_to_me()` for widgets below a scrolling tab's fold.

## [0.2.0] - 2026-11-02

The gaps found while moving the five launchers onto v0.1.0, and the
owner's standards made into code. Minor version bump: some APIs changed
(see Migration).

### Migration

- `Palette` has a new `selection` field.
- `WindowFit` resizes to fit on native Windows/Linux only
  with `.with_native_fit(true)`.
- `cfg::ArgError::Help` carries the flag typed (`-h`,
  `--help`, `/?`).
- `theme::contrast_problems` checks control borders:
  `line` needs 3:1 against `base` and `panel` (WCAG non-text contrast).
  All five launchers' `line` fails; the least lighter colour that passes
  is in the `rea-launcher-ui` README. `line` is now a border colour only:
  hovered chips and buttons and the not-ready Play plate fill with
  `panel` instead.
- `scripts/wine-test` keeps its Wine prefix in
  `<workspace>/target/wine/prefix` (was `~/.cache/rea-wine-test`) and
  resolves every path to an absolute one, so it behaves the same inside a
  distrobox whose home differs. `REA_WINE_TEST_PREFIX` still overrides it.

### Added

- `rea_launcher::cfg::spec`: one option table (key, flag, kind, label,
  description, launcher-only) that generates `--help`, the `launcher.cfg`
  template and file/flag parsing, plus `assert_parity` for GUI/CLI parity.
  `OptionSpec::with_aliases` keeps a renamed key's old name (file key and
  flag) readable without warnings; `spec::set_key` writes the new name
  and comments out the old lines. `OptionSpec::helper_owned` marks options the Linux
  play helper reads (`usage` says "(Linux helper)"; parity still needs a
  window control).
- `rea_launcher::ini::{Owned, set_owned, release}`: a record of the INI
  values the launcher wrote; unsetting an option restores the earlier
  value or removes the key only if the file still holds ours, so a choice
  the player made in the game's menu is kept (CMR3 wiped it).
- `rea_launcher::pe`: PE32/PE32+ sections, VA ↔ file offset.
- `rea_launcher::patch`: declarative `PatchSet` tables applied from pristine
  bytes with per-edition result hashes, `unpatch`, `describe` →
  Markdown/PCGamingWiki tables, `patch::testing` golden-byte and
  `real_game` helpers.
- `rea_launcher::download` (from OutRun's HD pack code): `Fetch`, `Pin`,
  resumable verified downloads, safe unzip behind the `zip` feature,
  cancellable `Job` with progress.
- Core: `paths::canonical_existing`, `cfg::KeyStyle` (hyphenated keys),
  `display::landscape_from`, `fsx::remove_files`,
  `fsx::remove_stale_temps_here`, `ledger::take_out_with`,
  `log::Log::without_limit`.
- `rea-launcher-ui`: `Metrics` (per-launcher widget sizes and button text
  role), `game_card`, `spec_row` (window rows from the option table, with
  rendered-key tracking), `download_row`, a `testing` feature with
  `egui_kittest` harness helpers, accessible names/roles/states on every
  widget, `theme::contrast_problems` over every pair the widgets draw,
  re-exports of `eframe`/`egui`.
- `rea-launcher-ui`: `theme::size` (every text size the widgets draw;
  body ≥ 13 pt, nothing under 11 pt), `Metrics::text_sizes` and
  `theme::text_size_problems`; `DownloadState::from_phase` for the core
  download job.
- `rea-launcher-win32`: `console::attach_parent` (a GUI-subsystem launcher
  prints `--help`/`--check` to the terminal it was started from) with
  `console::output` to choose terminal, dialog or nothing.
- `rea-launcher-win32`: `http::WinHttp` (`download::Fetch`),
  `display::displays()`/`adapters()` (refresh rate, device and adapter
  names), `Key::open_read`/`read_machine`, `Place::describe` labels.
- Shell: the `REA_FUNCTIONS_ONLY` / `REA_PLAY_HERE` test convention,
  `REA_ORIGINAL_WORDS`.
- Docs: `docs/STANDARDS.md` and playbooks for new launchers, binary
  patching, community components, SDK changes and contributing back;
  `AGENTS.md`/`CLAUDE.md`, Claude Code skills and `scripts/install-skills`;
  AI-first README.

- `scripts/wine-test --target x86_64-pc-windows-gnu` (or
  `REA_WINE_TARGET`), for launchers that ship a 64-bit build (Screamer).
- `scripts/wine-test` names every failing test, also when a test binary
  exits normally with failures (cargo's `failures:` lists), not only after
  an abort; `--failures-from LOG` reads a saved log. It runs with
  `--no-fail-fast`, so every test binary reports.
- `scripts/wine-test` is vendored by `sdk-sync` as `sdk/scripts/wine-test`.
- `launcher-ci.yml` inputs `wine-tests` and `wine-test-args`: install Wine
  and the matching MinGW and run the launcher's Windows-target tests,
  headless.
- SDK CI job running `scripts/wine-test --locked --workspace` (i686) on
  Ubuntu with Wine.
- Reusable `mirror.yml`: copies the pins marked `mirror` into the calling
  repository's `thirdparty` release, verified by sha256 and named by the pin
  (fixes CMR3's mirror: no delete-then-recreate, no asset/fallback name
  mismatch). `pins.sh`: the `mirror` pin word, `pin_file`,
  `pin_mirrorable`, `pin_mirror_url`.
- `scripts/dev-check`: every SDK check in one command; checks whose tool is
  missing (dash, actionlint, shellcheck, Wine, MinGW, cargo-deny) are
  skipped with a warning.
- `CONTRIBUTING.md` and this changelog.
- `docs/STANDARDS.md`: launcher standards (community fixes first,
  contributing back, settings window and CLI rules, headless testing).

### Changed

- Outline/folder buttons default to the action colour (as the launchers
  drew them); a hovered outline button shows ink text for contrast.

### Fixed

- `widgets::tabs_bar` never drew the current tab in ink.
- `download::remove` of a single-file pin tried to delete a folder.
- `paths::find_ignoring_case` returned the requested spelling on
  case-insensitive disks (Windows); it now returns the on-disk name, and the
  runtime/game overlap check compares paths case-insensitively on Windows.

## [0.1.0] - 2026-11-02

The first release: the shared code of CMR3, CMR4, Screamer, Sega Rally Revo
and OutRun 2006, each piece the reviewed best version across them
(`docs/AUDIT.md`).

### Added

- `rea-launcher`: runtime folder sync with whole-file swaps (never through
  a hard link), atomic installs, save mirroring (newer wins), component
  ownership ledger, `launcher.cfg` and INI editing that keep comments,
  edition hashing, byte patching, Wine DLL override merging, display and
  pad logic, logging.
- `rea-launcher-win32`: registry (read-only access never creates keys),
  process launch with Wine overrides, XInput, monitors and DPI, dialogs,
  GPU preference.
- `rea-launcher-ui`: the settings-window theme, fonts, widgets, Wine-safe
  window sizing and gamepad navigation.
- `shell/rea-play.sh`: the Linux helper library (session lock and stop,
  GPU environment, gamescope, Wine prefix), vendored as `sdk/rea-play.sh`.
- `packaging/`: pin files with mirror fallback (`pins.sh`), the AppImage
  builder with portable Wine or native (`appimage-wine.sh`), the package
  allowlist check, release notes from the CHANGELOG.
- Reusable workflows `launcher-ci.yml`, `launcher-release.yml` and
  `upstream-watch.yml`; `scripts/sdk-sync` to vendor and drift-check the
  shell and packaging files; `templates/deny.toml`.

[Unreleased]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.21.1...HEAD
[0.21.1]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.21.0...v0.21.1
[0.21.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.20.0...v0.21.0
[0.20.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.19.0...v0.20.0
[0.19.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.18.1...v0.19.0
[0.18.1]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.18.0...v0.18.1
[0.18.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.17.1...v0.18.0
[0.17.1]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.17.0...v0.17.1
[0.17.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.15.3...v0.16.0
[0.15.3]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.15.2...v0.15.3
[0.15.2]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.15.1...v0.15.2
[0.15.1]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.15.0...v0.15.1
[0.15.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.14.2...v0.15.0
[0.14.2]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.14.1...v0.14.2
[0.14.1]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.14.0...v0.14.1
[0.14.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.12.10...v0.13.0
[0.11.2]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.11.1...v0.11.2
[0.11.1]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.11.0...v0.11.1
[0.11.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.8.2...v0.9.0
[0.8.2]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.8.1...v0.8.2
[0.8.1]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.7.2...v0.8.0
[0.7.2]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.7.1...v0.7.2
[0.7.1]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.4.5...v0.5.0
[0.4.5]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.4.4...v0.4.5
[0.4.4]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.4.3...v0.4.4
[0.4.3]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.3.3...v0.4.0
[0.3.3]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/akitaonrails/rea-launcher-sdk/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/akitaonrails/rea-launcher-sdk/releases/tag/v0.1.0
