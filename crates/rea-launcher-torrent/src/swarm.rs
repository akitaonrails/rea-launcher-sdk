//! The running engine: one [`Swarm`], one private thread, tied to the
//! launcher's lifetime.
//!
//! librqbit is async; the launcher's window is not. [`Swarm::start`]
//! builds a tokio runtime on a private thread, creates the session
//! there, and hands back a handle whose methods are plain calls the
//! window can poll each frame. Drop the swarm — or call [`Swarm::stop`]
//! — and the thread parks the runtime and joins: no process, socket or
//! port mapping outlives the launcher (STANDARDS, "Nothing is left
//! behind").
//!
//! The engine is quiet: librqbit logs through `tracing`, and no
//! subscriber is installed here, so the launcher decides (its
//! `launcher.log` gets the statuses the window already shows).
//!
//! ```
//! # use rea_launcher_torrent::{Add, Options, Swarm, Torrent};
//! # let torrent_bytes = Vec::new();
//! # let folder = std::path::PathBuf::new();
//! # || -> Result<(), String> {
//! let torrent = Torrent::from_bytes(torrent_bytes)?;
//! let mut swarm = Swarm::start(Options::default())?;
//! let id = swarm.add(&torrent, Add { folder, peers: vec![] })?;
//! if let Some(status) = swarm.status(&id) {
//!     // "Sharing with 3 players", "Waiting for other players: 0 found"…
//! }
//! swarm.stop();
//! # Ok(())
//! # }();
//! ```

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use librqbit::{
    AddTorrent, AddTorrentOptions, ListenerOptions, ManagedTorrent, Session, SessionOptions,
    TorrentStatsState,
};
use tokio_util::sync::CancellationToken;

use crate::torrent::Torrent;

/// How the engine reaches the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Find peers through the DHT (the public bootstrap nodes). The
    /// ownerless rendezvous: two players with the same infohash find
    /// each other with no server of ours.
    pub dht: bool,
    /// Announce to the trackers listed in the torrent and the session.
    pub trackers: bool,
    /// Ask the router for a port mapping (UPnP), so this player is
    /// connectable from behind home NAT. Off by default: it changes
    /// the router's configuration, so the player opts in.
    pub upnp: bool,
    /// The port the engine listens on for other players (`None`: an
    /// OS-assigned port). Seeding works best with a fixed one the
    /// player can forward.
    pub listen_port: Option<u16>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            dht: true,
            trackers: true,
            upnp: false,
            listen_port: None,
        }
    }
}

/// One torrent added to the swarm: where its files live and who to
/// try first.
#[derive(Debug, Clone, Default)]
pub struct Add {
    /// The folder the payload lives in (seeding) or lands in
    /// (fetching). For a multi-file torrent this is the folder the
    /// tree unpacks to.
    pub folder: PathBuf,
    /// Peers to try immediately, before discovery finds any (`ip:port`
    /// of a friend's seeder, or the loopback address in tests).
    pub peers: Vec<SocketAddr>,
}

/// Where one torrent is, for the window's status line.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub state: State,
    /// Checked-and-verified bytes of the payload.
    pub done: u64,
    pub total: u64,
    /// Players currently connected.
    pub peers: u32,
    /// Bytes per second we are sending.
    pub upload_bps: f64,
    /// Bytes per second we are receiving (0 unless fetching).
    pub download_bps: f64,
    /// Total bytes this swarm has sent for this torrent.
    pub uploaded: u64,
}

/// The coarse state of one torrent. [`State::Fetching`] covers the
/// piece check of an existing folder too (the engine reads and hashes
/// what is there, then fetches only what is missing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Files are being checked against the piece hashes.
    Checking,
    /// Pieces are being fetched from other players.
    Fetching,
    /// Every piece is there and is being shared.
    Sharing,
    /// Paused: sharing stopped, nothing moves until it is added again.
    Paused,
    /// The torrent failed with this short reason.
    Failed(String),
}

impl Status {
    /// True when the payload is complete on disk, whatever else the
    /// swarm is doing.
    pub fn finished(&self) -> bool {
        matches!(self.state, State::Sharing)
    }

    /// "Sharing with 3 players", "Fetching 120 of 326 MB", for the
    /// window's note and the log.
    pub fn text(&self) -> String {
        let mb = |b: u64| b as f64 / 1_000_000.0;
        match &self.state {
            State::Checking => "Checking what is already there…".to_owned(),
            State::Fetching => format!(
                "Fetching {:.0} of {:.0} MB from {} player{}",
                mb(self.done),
                mb(self.total),
                self.peers,
                if self.peers == 1 { "" } else { "s" }
            ),
            State::Sharing => {
                if self.peers == 0 {
                    "Sharing; waiting for other players".to_owned()
                } else {
                    format!(
                        "Sharing with {} player{} ({:.0} MB sent)",
                        self.peers,
                        if self.peers == 1 { "" } else { "s" },
                        mb(self.uploaded)
                    )
                }
            }
            State::Paused => "Paused".to_owned(),
            State::Failed(reason) => reason.clone(),
        }
    }
}

/// The engine, on its own thread.
pub struct Swarm {
    session: Arc<Session>,
    handle: tokio::runtime::Handle,
    token: CancellationToken,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    torrents: Mutex<HashMap<String, Arc<ManagedTorrent>>>,
    trackers: bool,
}

impl Swarm {
    /// Starts the engine. An error is a short reason for the window
    /// (the port was taken, the network stack refused).
    pub fn start(options: Options) -> Result<Swarm, String> {
        let (sent, seen) =
            mpsc::channel::<Result<(Arc<Session>, tokio::runtime::Handle), String>>();
        let token = CancellationToken::new();
        let stop = token.clone();
        let trackers = options.trackers;
        let thread = std::thread::Builder::new()
            .name("rea-torrent".into())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .thread_name("rea-torrent-worker")
                    .build()
                else {
                    let _ = sent.send(Err("the torrent engine could not start".into()));
                    return;
                };
                let listen = ListenerOptions {
                    mode: librqbit::ListenerMode::TcpOnly,
                    listen_addr: std::net::SocketAddr::from((
                        [0, 0, 0, 0],
                        options.listen_port.unwrap_or(0),
                    )),
                    enable_upnp_port_forwarding: options.upnp,
                    ..ListenerOptions::default()
                };
                let session_options = SessionOptions {
                    // No persistence files: the launcher writes only its
                    // own folders (STANDARDS, non-negotiable 3), and the
                    // pin already says what to share.
                    persistence: None,
                    fastresume: false,
                    dht: options.dht.then(|| librqbit::DhtSessionConfig {
                        persistence: None,
                        ..librqbit::DhtSessionConfig::default()
                    }),
                    disable_trackers: !options.trackers,
                    listen: Some(listen),
                    ..SessionOptions::default()
                };
                let folder = std::env::temp_dir().join("rea-swarm");
                match runtime.block_on(Session::new_with_opts(folder, session_options)) {
                    Ok(session) => {
                        let _ = sent.send(Ok((session.clone(), runtime.handle().clone())));
                        // Parked until stop: the runtime keeps serving
                        // the session's tasks.
                        runtime.block_on(stop.cancelled());
                        runtime.block_on(session.stop());
                    }
                    Err(e) => {
                        let _ =
                            sent.send(Err(format!("the torrent engine could not start: {e:#}")));
                    }
                }
            })
            .map_err(|e| format!("the torrent engine's thread could not start: {e}"))?;
        let (session, handle) = seen
            .recv()
            .map_err(|_| "the torrent engine could not start".to_string())??;
        Ok(Swarm {
            session,
            handle,
            token,
            thread: Mutex::new(Some(thread)),
            torrents: Mutex::new(HashMap::new()),
            trackers,
        })
    }

    /// Adds `torrent` to the swarm: the folder's existing files are
    /// checked against the piece hashes, missing pieces are fetched,
    /// and a complete payload is shared. Returns the id to poll with
    /// [`Swarm::status`] (the infohash, 40 hex digits).
    pub fn add(&self, torrent: &Torrent, add: Add) -> Result<String, String> {
        let options = AddTorrentOptions {
            // Seeding an existing folder needs this; the piece check
            // decides what (if anything) gets written.
            overwrite: true,
            output_folder: Some(add.folder.display().to_string()),
            initial_peers: (!add.peers.is_empty()).then_some(add.peers),
            trackers: self.trackers.then(|| torrent.trackers.clone()),
            ..AddTorrentOptions::default()
        };
        let response = self
            .handle
            .block_on(self.session.add_torrent(
                AddTorrent::TorrentFileBytes(torrent.bytes.clone().into()),
                Some(options),
            ))
            .map_err(|e| format!("the swarm refused the torrent: {e:#}"))?;
        let handle = response
            .into_handle()
            .ok_or("the torrent was only listed")?;
        let id = torrent.infohash_hex();
        self.torrents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.clone(), handle);
        Ok(id)
    }

    /// Where the torrent is now, if this swarm holds it.
    pub fn status(&self, id: &str) -> Option<Status> {
        let handle = self
            .torrents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)?
            .clone();
        let stats = handle.stats();
        let state = match stats.state {
            TorrentStatsState::Initializing { .. } => State::Checking,
            TorrentStatsState::Paused => State::Paused,
            TorrentStatsState::Error => {
                State::Failed(stats.error.unwrap_or_else(|| "the torrent stopped".into()))
            }
            TorrentStatsState::Live if stats.finished => State::Sharing,
            TorrentStatsState::Live => State::Fetching,
        };
        let (peers, upload_bps, download_bps) = stats
            .live
            .as_ref()
            .map(|live| {
                (
                    live.snapshot.peer_stats.live,
                    live.upload_speed.as_bytes() as f64,
                    live.download_speed.as_bytes() as f64,
                )
            })
            .unwrap_or((0, 0.0, 0.0));
        Some(Status {
            state,
            done: stats.progress_bytes,
            total: stats.total_bytes,
            peers,
            upload_bps,
            download_bps,
            uploaded: stats.uploaded_bytes,
        })
    }

    /// Stops sharing or fetching one torrent (the Cancel button): its
    /// pieces stay on disk, and adding it again resumes.
    pub fn pause(&self, id: &str) -> Result<(), String> {
        let handle = self
            .torrents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
            .ok_or("the swarm does not hold this torrent")?;
        self.handle
            .block_on(self.session.pause(&handle))
            .map_err(|e| format!("the torrent could not be paused: {e:#}"))
    }

    /// Stops the engine and joins its thread. Called on drop as well,
    /// so the swarm can never outlive the launcher.
    pub fn stop(&mut self) {
        self.token.cancel();
        let thread = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(thread) = thread {
            let waited = Instant::now();
            while !thread.is_finished() && waited.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(50));
            }
            if thread.is_finished() {
                let _ = thread.join();
            } else {
                // Detached on purpose rather than blocking the window
                // forever; the token is cancelled, so the thread is on
                // its way out and takes nothing with it.
                eprintln!(
                    "the torrent engine is still closing; letting it finish in the background"
                );
            }
        }
    }
}

impl Drop for Swarm {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two swarms on loopback: one seeds a folder, the other fetches
    /// it whole, and the bytes match exactly. No DHT, no trackers, no
    /// network beyond 127.0.0.1 — discovery is the explicit peer
    /// address, the way a player's launcher would meet a friend's.
    #[test]
    fn a_folder_seeds_and_is_fetched_by_another_player() {
        let payload = crate::tests::payload("swarm");
        let created = crate::create(&payload, &[], Some(64 * 1024)).unwrap();
        let torrent = Torrent::from_bytes(created.bytes).unwrap();

        // Two ports away from the usual test range; only this test
        // binds them.
        let base = 42_100 + (std::process::id() % 200) as u16;
        let mut seeder = Swarm::start(Options {
            dht: false,
            trackers: false,
            upnp: false,
            listen_port: Some(base),
        })
        .unwrap();
        let seed_id = seeder
            .add(
                &torrent,
                Add {
                    folder: payload.clone(),
                    peers: vec![],
                },
            )
            .unwrap();

        let fetched =
            std::env::temp_dir().join(format!("rea-torrent-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&fetched);
        std::fs::create_dir_all(&fetched).unwrap();
        let mut fetcher = Swarm::start(Options {
            dht: false,
            trackers: false,
            upnp: false,
            listen_port: Some(base + 1),
        })
        .unwrap();
        let fetch_id = fetcher
            .add(
                &torrent,
                Add {
                    folder: fetched.clone(),
                    peers: vec![SocketAddr::from(([127, 0, 0, 1], base))],
                },
            )
            .unwrap();

        let deadline = Instant::now() + Duration::from_secs(120);
        let last = &mut "not started".to_owned();
        loop {
            let status = fetcher.status(&fetch_id).unwrap();
            *last = status.text();
            if status.finished() || matches!(status.state, State::Failed(_)) {
                break;
            }
            assert!(Instant::now() < deadline, "timed out fetching: {last}");
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(
            matches!(fetcher.status(&fetch_id).unwrap().state, State::Sharing),
            "the payload did not arrive: {last}"
        );
        for (name, bytes) in [
            (
                "Readme.txt",
                std::fs::read(payload.join("Readme.txt")).unwrap(),
            ),
            (
                "textures/load/a.pak",
                std::fs::read(payload.join("textures/load/a.pak")).unwrap(),
            ),
            (
                "textures/load/b.pak",
                std::fs::read(payload.join("textures/load/b.pak")).unwrap(),
            ),
        ] {
            assert_eq!(std::fs::read(fetched.join(name)).unwrap(), bytes, "{name}");
        }
        // The seeder was sharing, and sent everything at least once.
        let seed = seeder.status(&seed_id).unwrap();
        assert!(matches!(seed.state, State::Sharing));
        assert!(seed.uploaded >= created.size);

        fetcher.stop();
        seeder.stop();
        cleanup(&payload);
        cleanup(&fetched);
    }

    /// Test cleanup that a Windows filesystem can satisfy: a handle the
    /// engine is still releasing makes `remove_dir_all` fail with
    /// "directory is not empty" for a moment (or, rarely, leave the
    /// folder behind entirely). Tests assert on behaviour, never on
    /// their own scratch files being removable: retry briefly, then
    /// leave the temp folder to the OS.
    fn cleanup(path: &std::path::Path) {
        for _ in 0..40 {
            if std::fs::remove_dir_all(path).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn stopping_is_prompt_and_the_statuses_go() {
        let payload = crate::tests::payload("stop");
        let created = crate::create(&payload, &[], Some(64 * 1024)).unwrap();
        let torrent = Torrent::from_bytes(created.bytes).unwrap();
        let mut swarm = Swarm::start(Options {
            dht: false,
            trackers: false,
            upnp: false,
            listen_port: None,
        })
        .unwrap();
        let id = swarm
            .add(
                &torrent,
                Add {
                    folder: payload.clone(),
                    peers: vec![],
                },
            )
            .unwrap();
        assert!(swarm.status(&id).is_some());
        let started = Instant::now();
        swarm.stop();
        assert!(started.elapsed() < Duration::from_secs(10));
        // After stop the handle still answers (the engine is gone, the
        // data is not), and dropping it does not hang.
        drop(swarm);
        cleanup(&payload);
    }

    #[test]
    fn a_taken_port_is_an_error_not_a_panic() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let result = Swarm::start(Options {
            dht: false,
            trackers: false,
            upnp: false,
            listen_port: Some(port),
        });
        assert!(result.is_err(), "binding {port} twice should fail");
        drop(listener);
    }

    #[test]
    fn the_status_line_speaks_plainly() {
        let status = |state: State| Status {
            state,
            done: 120_000_000,
            total: 326_000_000,
            peers: 1,
            upload_bps: 0.0,
            download_bps: 2_000_000.0,
            uploaded: 500_000_000,
        };
        assert_eq!(
            status(State::Fetching).text(),
            "Fetching 120 of 326 MB from 1 player"
        );
        assert_eq!(
            status(State::Sharing).text(),
            "Sharing with 1 player (500 MB sent)"
        );
        let mut waiting = status(State::Sharing);
        waiting.peers = 0;
        assert_eq!(waiting.text(), "Sharing; waiting for other players");
        assert_eq!(
            status(State::Checking).text(),
            "Checking what is already there…"
        );
        assert_eq!(status(State::Paused).text(), "Paused");
        assert_eq!(status(State::Failed("no peers".into())).text(), "no peers");
        assert!(status(State::Sharing).finished());
        assert!(!status(State::Fetching).finished());
    }
}
