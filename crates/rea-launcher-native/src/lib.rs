//! FFI that only native launchers need (an emulator wrapper, a native
//! port): a child process that dies with the launcher, SDL3 wheels,
//! pads, haptics and rumble, and focus-gated keyboard polling for the
//! TeknoParrot hubs. From rea-rad-mobile's `child.rs` and
//! `input/{sdl,haptic}.rs`.
//!
//! Features: `child` (default) for [`child::spawn_tied`]; `sdl` for
//! [`sdl`] (statically links SDL3); `group` for `group` and `supervise` (a game
//! session's processes, one run of it); `feeder` for `feeder` (the
//! TeknoParrot hubs' input thread; `sdl` + `group`). Each `unsafe` block sits inside a safe type; the
//! decisions around it (rescan throttling, haptic retries, rumble rate,
//! effect directions) are pure and tested in [`policy`]. The Wine-run
//! launchers (i686) need none of this: they keep `rea-launcher-win32`.

#![doc = include_str!("../README.md")]

#[cfg(feature = "child")]
pub mod child;
#[cfg(all(feature = "feeder", any(target_os = "linux", windows)))]
pub mod feeder;
#[cfg(all(feature = "group", any(target_os = "linux", windows)))]
pub mod group;
#[cfg(all(feature = "feeder", any(target_os = "linux", windows)))]
pub mod keyboard;
pub mod policy;
#[cfg(feature = "sdl")]
pub mod sdl;
#[cfg(all(feature = "group", any(target_os = "linux", windows)))]
pub mod supervise;
