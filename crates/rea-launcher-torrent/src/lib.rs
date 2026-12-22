//! BitTorrent for the rea launchers: pinned swarms, seeding while the
//! launcher runs, and a player-to-player download when the primary
//! source is gone.
//!
//! A launcher never ships the game or its packs, and the sites that
//! host them go away (STANDARDS: "Then a button"; community components
//! whose upstream archive already vanished). The swarm is the fallback
//! that cannot be delisted: the [`torrent::Torrent`] a launcher pins is
//! content-addressed — its infohash fixes every piece hash — so a swarm
//! cannot serve altered bytes, and what arrives still passes the
//! launcher's own SHA-256 pin (`rea_launcher::download`).
//!
//! The engine is [librqbit] (Apache-2.0), driven on a private thread
//! with its own tokio runtime ([`swarm::Swarm`]). Discovery needs no
//! server of ours: DHT through the public bootstrap nodes, the open
//! trackers listed in the pin, peer exchange, and — when the player
//! allows it — a UPnP port mapping so home-NAT peers are connectable.
//! Seeding is tied to the launcher's lifetime ([`swarm::Swarm::stop`]
//! runs on drop): nothing outlives the window or the game run.
//!
//! [librqbit]: https://github.com/ikatson/rqbit
//!
//! ```no_run
//! # use std::path::Path;
//! # fn run(torrent_folder: &Path) -> Result<(), String> {
//! // Packaging time: build the .torrent the launcher will pin.
//! let created = rea_launcher_torrent::create(
//!     torrent_folder,
//!     &["udp://tracker.opentrackr.org:1337/announce".into()],
//!     None,
//! )?;
//! std::fs::write("hd-pack.torrent", &created.bytes).map_err(|e| e.to_string())?;
//! # Ok(())
//! # }
//! ```
//!
//! ```no_run
//! # use std::{path::PathBuf, net::SocketAddr};
//! // Runtime: seed what is installed, fetch what is not.
//! let bytes = std::fs::read("hd-pack.torrent").map_err(|e| e.to_string())?;
//! let torrent = rea_launcher_torrent::Torrent::from_bytes(bytes)?;
//! let mut swarm = rea_launcher_torrent::Swarm::start(Default::default())?;
//! let id = swarm.add(&torrent, rea_launcher_torrent::Add {
//!     folder: PathBuf::from("hd-pack/v0.26"),
//!     peers: vec![],
//! })?;
//! # Ok::<(), String>(())
//! ```

#![forbid(unsafe_code)]

pub mod create;
pub mod swarm;
pub mod torrent;

pub use create::{Created, create};
pub use swarm::{Add, Options, State, Status, Swarm};
pub use torrent::Torrent;

/// Test helpers shared by the modules' tests.
#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;

    /// A folder with a small tree of incompressible files, at
    /// `rea-launcher-torrent-<name>-<pid>` under the temp dir.
    pub fn payload(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rea-launcher-torrent-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("textures/load")).unwrap();
        std::fs::write(dir.join("Readme.txt"), b"the pack\n").unwrap();
        std::fs::write(dir.join("textures/load/a.pak"), noise(150 * 1024)).unwrap();
        std::fs::write(dir.join("textures/load/b.pak"), noise(90 * 1024)).unwrap();
        dir
    }

    /// Bytes that do not compress, so piece boundaries are exercised.
    pub fn noise(len: usize) -> Vec<u8> {
        let mut x: u32 = 0x2006;
        (0..len)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (x >> 24) as u8
            })
            .collect()
    }
}
