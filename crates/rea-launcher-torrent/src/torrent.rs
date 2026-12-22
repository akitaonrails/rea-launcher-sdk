//! The swarm side of a pin: a bundled `.torrent` file.
//!
//! The HTTPS side of a download is pinned by URL and SHA-256
//! (`rea_launcher::download::Pin`). This is the other side: the
//! `.torrent` file, pinned by committing it, whose infohash fixes
//! every piece of the payload. Bundling the file itself (a few hundred
//! KB at most) means a cold swarm never blocks metadata: the player
//! who presses "from other players" always has the piece hashes, and
//! so the content, before the first peer is found.
//!
//! The `.torrent` is metadata only — file names, sizes and piece
//! hashes, never game bytes — so committing it is not shipping the
//! payload (STANDARDS, "Never ship the game"). What it describes is
//! the owner's decision to record, per launcher, in `RESEARCH.md`.

use librqbit_core::Id20;

/// A parsed `.torrent` file: what the swarm shares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Torrent {
    /// The v1 infohash: the SHA-1 of the `info` dictionary. It pins
    /// the payload's every piece.
    pub infohash: [u8; 20],
    /// The payload's name (the folder, or the file's name).
    pub name: String,
    /// The payload's total size in bytes.
    pub size: u64,
    /// Announce URLs: the pin's trackers (open trackers, typically).
    pub trackers: Vec<String>,
    /// The `.torrent` file itself, kept so it can be handed to the
    /// engine without re-reading it.
    pub bytes: Vec<u8>,
}

impl Torrent {
    /// Parses a `.torrent` file's bytes. An error is a short reason
    /// for the player's window.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Torrent, String> {
        let meta = librqbit::torrent_from_bytes(&bytes)
            .map_err(|e| format!("the torrent file can't be read: {e:#}"))?;
        let trackers = meta
            .iter_announce()
            .filter_map(|t| std::str::from_utf8(t.as_ref()).ok().map(str::to_owned))
            .collect();
        let info = &meta.info.data;
        let size = match (info.length, &info.files) {
            (Some(length), _) => length,
            (None, Some(files)) => files.iter().map(|f| f.length).sum(),
            (None, None) => 0,
        };
        let name = info
            .name
            .as_ref()
            .and_then(|n| std::str::from_utf8(n.as_ref()).ok())
            .unwrap_or_default()
            .to_owned();
        Ok(Torrent {
            infohash: meta.info_hash.0,
            name,
            size,
            trackers,
            bytes,
        })
    }

    /// Reads and parses a `.torrent` file.
    pub fn from_file(path: &std::path::Path) -> std::io::Result<Torrent> {
        Self::from_bytes(std::fs::read(path)?).map_err(std::io::Error::other)
    }

    /// The infohash as 40 lower-case hex digits, the id the swarm and
    /// the logs know this payload by.
    pub fn infohash_hex(&self) -> String {
        Id20::new(self.infohash).as_string()
    }

    /// The magnet link for this payload: the infohash, the name and
    /// the pin's trackers.
    pub fn magnet(&self) -> String {
        let magnet =
            librqbit::Magnet::from_id20(Id20::new(self.infohash), self.trackers.clone(), None);
        magnet.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_torrent_parses_with_its_hash_name_size_and_trackers() {
        let created = crate::create(
            &crate::tests::payload("parse"),
            &[
                "udp://tracker.opentrackr.org:1337/announce".into(),
                "http://tracker.example:6969/announce".into(),
            ],
            Some(64 * 1024),
        )
        .unwrap();
        let torrent = Torrent::from_bytes(created.bytes.clone()).unwrap();
        assert_eq!(torrent.infohash, created.infohash);
        assert_eq!(torrent.size, created.size);
        assert_eq!(torrent.name, created.name);
        assert_eq!(torrent.trackers.len(), 2);
        assert!(torrent.trackers[0].starts_with("udp://tracker.opentrackr.org"));
        assert_eq!(torrent.infohash_hex().len(), 40);
        assert!(
            torrent
                .infohash_hex()
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
        );
    }

    #[test]
    fn the_magnet_round_trips_the_infohash_and_trackers() {
        let created = crate::create(
            &crate::tests::payload("magnet"),
            &["udp://t.example:1337/a".into()],
            Some(64 * 1024),
        )
        .unwrap();
        let torrent = Torrent::from_bytes(created.bytes).unwrap();
        let magnet = librqbit::Magnet::parse(&torrent.magnet()).unwrap();
        assert_eq!(magnet.as_id20().unwrap().0, torrent.infohash);
        assert_eq!(magnet.trackers, torrent.trackers);
    }

    #[test]
    fn a_broken_torrent_file_is_rejected_with_a_reason() {
        assert!(Torrent::from_bytes(b"not a torrent".to_vec()).is_err());
        let empty = Torrent::from_bytes(Vec::new());
        assert!(empty.is_err());
    }
}
