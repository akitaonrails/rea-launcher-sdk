//! Building the `.torrent` a launcher pins.
//!
//! Packaging-time tooling, run by the owner from the payload the
//! launcher already pins (`packaging/…`): the created file records
//! every piece hash of the payload — the folder the component unpacks
//! to, or the single installer file — plus the trackers the swarm will
//! use. Commit the file next to the HTTPS pin; the infohash it computes
//! is the identity the whole swarm shares, so **regenerating the
//! torrent from a rebuilt payload breaks the swarm**: only re-create
//! it for a new version of the payload, and seed that as a new torrent.

use std::path::Path;

use librqbit::{CreateTorrentOptions, create_torrent, spawn_utils::BlockingSpawner};

/// A created `.torrent`: what to write, and what to tell the swarm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    /// The `.torrent` file, ready to commit next to the HTTPS pin.
    pub bytes: Vec<u8>,
    /// The infohash the swarm will know this payload by (40 hex digits
    /// when printed).
    pub infohash: [u8; 20],
    /// The magnet link, for release notes and `--get-game` output.
    pub magnet: String,
    /// The payload's name.
    pub name: String,
    /// The payload's total size in bytes.
    pub size: u64,
}

/// Builds a v1 `.torrent` over `payload`: a folder is shared as its
/// tree (multi-file, paths relative to the folder — so the seeder
/// points straight at the unpacked component), a file as itself.
/// `trackers` are the announce URLs (open trackers, typically); the
/// swarm's players can always find each other without them through
/// DHT, but listing two or three makes small swarms meet faster.
/// `piece_length` overrides the default 2 MiB for test payloads.
///
/// An error is a short reason. This runs on a private runtime and can
/// block: call it from packaging scripts, not the window.
pub fn create(
    payload: &Path,
    trackers: &[String],
    piece_length: Option<u32>,
) -> Result<Created, String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|e| format!("the torrent engine could not start: {e}"))?;
    // The spawner is built inside the runtime: it asks tokio for one.
    let result = runtime
        .block_on(async {
            let spawner = BlockingSpawner::new(1);
            create_torrent(
                payload,
                CreateTorrentOptions {
                    name: None,
                    trackers: trackers.to_vec(),
                    piece_length,
                },
                &spawner,
            )
            .await
        })
        .map_err(|e| format!("cannot read {payload:?} to build a torrent: {e:#}"))?;
    let infohash = result.info_hash().0;
    let name = result
        .as_info()
        .info
        .data
        .name
        .as_ref()
        .and_then(|n| std::str::from_utf8(n.as_ref()).ok())
        .unwrap_or_default()
        .to_owned();
    let size = match (
        result.as_info().info.data.length,
        &result.as_info().info.data.files,
    ) {
        (Some(length), _) => length,
        (None, Some(files)) => files.iter().map(|f| f.length).sum(),
        (None, None) => 0,
    };
    Ok(Created {
        bytes: result
            .as_bytes()
            .map_err(|e| format!("the torrent could not be serialized: {e:#}"))?
            .to_vec(),
        magnet: result.as_magnet().to_string(),
        infohash,
        name,
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_becomes_a_multi_file_torrent() {
        let folder = crate::tests::payload("create");
        let created = create(&folder, &["udp://t.example:1337/a".into()], Some(64 * 1024)).unwrap();
        assert_eq!(created.size, 150 * 1024 + 90 * 1024 + 9);
        assert!(!created.bytes.is_empty());
        assert!(created.magnet.starts_with("magnet:?xt=urn:btih:"));
        // The pieces cover three files over 64 KiB pieces: at least
        // three, so boundaries between files are exercised.
        let torrent = crate::Torrent::from_bytes(created.bytes.clone()).unwrap();
        assert_eq!(torrent.infohash_hex().len(), 40);
        assert_eq!(torrent.size, created.size);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_same_payload_makes_the_same_torrent() {
        let folder = crate::tests::payload("stable");
        let one = create(&folder, &[], Some(64 * 1024)).unwrap();
        let two = create(&folder, &[], Some(64 * 1024)).unwrap();
        assert_eq!(one.bytes, two.bytes);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_missing_payload_is_an_error_not_a_panic() {
        assert!(create(Path::new("/nowhere/at/all"), &[], None).is_err());
    }
}
