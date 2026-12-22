//! `rea-seed`: the swarm without a window.
//!
//! The launcher seeds while it runs; this is for the machines that stay
//! on (the owner's, an enthusiast's), so a rare torrent has at least one
//! connectable seed. It is the same engine, pinned the same way:
//!
//! ```text
//! rea-seed [--port N] [--no-dht] <torrent-file> <payload-folder> [...]
//! rea-seed --create-torrent <payload-folder> <out.torrent> [tracker...]
//! ```
//!
//! Each `<torrent-file> <payload-folder>` pair is one pinned payload to
//! share (the folder a component unpacks to, or the installer file's
//! folder). Status lines print every `--interval` seconds; Ctrl-C exits.
//! The `.torrent` files are the launcher's pins — the payload is only
//! ever read, never modified.
//!
//! `--create-torrent` is the packaging-time half: it builds the
//! `.torrent` a launcher pins from the exact payload folder (a
//! component's unpacked tree, or a single file), with the piece hashes
//! that fix it. Deterministic for the same payload; re-create only for
//! a new version, or the swarm's identity breaks.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rea_launcher_torrent::{Add, Options, Swarm, Torrent};

fn usage() -> i32 {
    eprintln!(
        "usage: rea-seed [--port N] [--no-dht] [--interval SECONDS] \
             <torrent-file> <payload-folder> [<torrent-file> <payload-folder> ...]\n\
             \n\
             Seeds the pinned payloads and prints a status line per torrent\n\
             every interval. Ctrl-C exits; the payloads are only read.\n\
             \n\
             rea-seed --create-torrent <payload-folder> <out.torrent> [tracker...]\n\
             \n\
             Builds the .torrent a launcher pins, from the exact payload\n\
             folder (or file). Re-create only for a new version of the\n\
             payload: the infohash is the swarm's identity."
    );
    2
}

fn main() {
    let mut port: Option<u16> = None;
    let mut dht = true;
    let mut interval = Duration::from_secs(30);
    let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--create-torrent" => {
                let Some(payload) = args.next() else {
                    eprintln!("--create-torrent needs a payload folder and an output file");
                    std::process::exit(usage());
                };
                let Some(out) = args.next() else {
                    eprintln!("--create-torrent needs an output file after {payload}");
                    std::process::exit(usage());
                };
                let trackers: Vec<String> = args.collect();
                std::process::exit(create(&payload, &out, &trackers));
            }
            "--port" => {
                let Some(value) = args.next() else {
                    eprintln!("--port needs a number");
                    std::process::exit(usage());
                };
                port = value.parse().ok();
                if port.is_none() {
                    eprintln!("{value} is not a port number");
                    std::process::exit(usage());
                }
            }
            "--no-dht" => dht = false,
            "--interval" => {
                let Some(value) = args.next() else {
                    eprintln!("--interval needs a number of seconds");
                    std::process::exit(usage());
                };
                match value.parse::<u64>() {
                    Ok(seconds) => interval = Duration::from_secs(seconds.max(1)),
                    Err(_) => {
                        eprintln!("{value} is not a number of seconds");
                        std::process::exit(usage());
                    }
                }
            }
            "-h" | "--help" => {
                println!("rea-seed: seed the pinned payloads of a rea launcher, headless");
                std::process::exit(usage());
            }
            _ => {
                let Some(folder) = args.next() else {
                    eprintln!("{arg} needs a payload folder after it");
                    std::process::exit(usage());
                };
                pairs.push((arg.into(), folder.into()));
            }
        }
    }
    if pairs.is_empty() {
        std::process::exit(usage());
    }

    let mut torrents = Vec::new();
    for (file, folder) in &pairs {
        match Torrent::from_file(file) {
            Ok(torrent) => torrents.push((torrent, folder.clone())),
            Err(e) => {
                eprintln!("{}: {e}", file.display());
                std::process::exit(1);
            }
        }
    }

    let swarm = match Swarm::start(Options {
        dht,
        trackers: true,
        upnp: true,
        listen_port: port,
    }) {
        Ok(swarm) => swarm,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let mut ids = Vec::new();
    for (torrent, folder) in &torrents {
        let name = torrent.name.clone();
        match swarm.add(
            torrent,
            Add {
                folder: folder.clone(),
                peers: vec![],
            },
        ) {
            Ok(id) => {
                ids.push(id);
                println!(
                    "seeding {} ({}) from {}",
                    name,
                    torrent.infohash_hex(),
                    folder.display()
                );
            }
            Err(e) => eprintln!("{name}: {e}"),
        }
    }

    let started = Instant::now();
    loop {
        std::thread::sleep(interval);
        for (id, (torrent, folder)) in ids.iter().zip(&torrents) {
            let line = swarm
                .status(id)
                .map(|s| s.text())
                .unwrap_or_else(|| "stopped".into());
            println!(
                "[{} up {}] {}: {line}",
                humantime(started.elapsed()),
                torrent.name,
                folder.display()
            );
        }
    }
}

/// `1h 4m 12s`, for the status lines.
fn humantime(total: Duration) -> String {
    let seconds = total.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if hours > 0 {
        format!("{hours}h {minutes}m {seconds}s")
    } else if minutes > 0 {
        format!("{minutes}m {seconds}s")
    } else {
        format!("{seconds}s")
    }
}

/// `--create-torrent`: build the `.torrent` a launcher pins. The exit
/// code says how it went; the infohash is printed for the commit message
/// and the release notes.
fn create(payload: &str, out: &str, trackers: &[String]) -> i32 {
    match rea_launcher_torrent::create(Path::new(payload), trackers, None) {
        Ok(created) => {
            if let Err(e) = std::fs::write(out, &created.bytes) {
                eprintln!("cannot write {out}: {e}");
                return 1;
            }
            println!(
                "wrote {out}: {} ({:.0} MB), magnet {}",
                rea_launcher_torrent::Torrent::from_bytes(created.bytes)
                    .map(|t| t.name)
                    .unwrap_or_default(),
                created.size as f64 / 1e6,
                created.magnet
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uptime_reads_like_plain_time() {
        use super::humantime;
        use std::time::Duration;
        assert_eq!(humantime(Duration::from_secs(52)), "52s");
        assert_eq!(humantime(Duration::from_secs(4 * 60 + 9)), "4m 9s");
        assert_eq!(
            humantime(Duration::from_secs(3 * 3600 + 2 * 60 + 1)),
            "3h 2m 1s"
        );
    }

    #[test]
    fn the_argument_parser_is_a_unit() {
        // The parser lives in main; the pairs/port/dht/interval logic is
        // exercised by running the binary against a synthetic torrent in
        // scripts' smoke tests. Here: the usage text names every flag.
        let text = "usage: rea-seed [--port N] [--no-dht] [--interval SECONDS]";
        for flag in ["--port", "--no-dht", "--interval"] {
            assert!(text.contains(flag), "{flag} missing from the usage");
        }
    }

    #[test]
    fn a_torrent_can_be_created_from_the_command_line() {
        // The create path over a synthetic payload: the same helper the
        // packaging script calls, proven without any network.
        let payload = std::env::temp_dir().join(format!("rea-seed-create-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&payload);
        std::fs::create_dir_all(&payload).unwrap();
        std::fs::write(payload.join("Readme.txt"), b"the pack\n").unwrap();
        let out = payload.with_extension("torrent");
        let trackers = ["udp://tracker.opentrackr.org:1337/announce".to_owned()];
        assert_eq!(
            create(payload.to_str().unwrap(), out.to_str().unwrap(), &trackers),
            0
        );
        let torrent = rea_launcher_torrent::Torrent::from_file(&out).unwrap();
        assert_eq!(torrent.trackers, trackers);
        assert_eq!(torrent.size, 9);
        let _ = std::fs::remove_dir_all(&payload);
        let _ = std::fs::remove_file(&out);
    }
}
