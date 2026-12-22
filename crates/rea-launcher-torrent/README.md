# rea-launcher-torrent

BitTorrent for the rea launchers: the player-to-player network that
keeps a game's files reachable after the sites that sold it go away.
Pinned torrents, seeding tied to the launcher's lifetime, and the
download the window offers as "From other players" when the primary
source is dead. The engine is
[librqbit](https://github.com/ikatson/rqbit) (Apache-2.0); this crate
is the narrow, window-friendly face of it — `unsafe`-free, quiet (no
`tracing` subscriber is installed), and synchronous from the caller's
side.

What it is for, and every rule the launchers follow with it, is in
docs/playbooks/community-components.md, "The swarm". The short
version:

- **A pin, two ways to get it.** The HTTPS pin (`rea_launcher::download`)
  stays the primary source; the `.torrent` file — committed next to it,
  metadata only — is the fallback that cannot be delisted. Its infohash
  fixes every piece, so a swarm cannot serve altered bytes, and the
  payload still passes the launcher's own SHA-256 pin.
- **Discovery needs no server of ours.** DHT through the public
  bootstrap nodes, the pin's open trackers, peer exchange, and — when
  the player opts in — a UPnP port mapping so home-NAT players are
  connectable.
- **Seeding is tied to the launcher** (`Swarm` stops on drop): nothing
  outlives the window or the game run. The headless `rea-seed` binary
  is for the machines that stay on, so a rare torrent always has one
  connectable seed.
- **HTTPS is not spoken here.** librqbit is built without TLS: pinned
  trackers must be `udp://` or `http://` announce URLs, and no build
  host gains an OpenSSL requirement (or i686 Windows a NASM one).

| Module | What it does |
|---|---|
| `torrent` | `Torrent::from_bytes/from_file`: the parsed `.torrent` pin — infohash, name, size, trackers, the file itself — and its magnet link |
| `create` | `create(path, trackers, piece_length)`: builds the `.torrent` a launcher pins, from the unpacked component's folder or the installer file; packaging-time tooling, deterministic for the same payload |
| `swarm` | `Swarm::start/add/status/pause/stop`: the engine on a private thread and runtime, `Add` (folder, first peers), `Status` (`Checking`/`Fetching`/`Sharing`/`Paused`/`Failed`, peers, rates, plain-language `text()`) |
| `bin rea-seed` | The windowless seeder: `rea-seed [--port N] [--no-dht] <torrent-file> <payload-folder>…`, a status line per torrent, Ctrl-C exits — and `rea-seed --create-torrent <payload-folder> <out.torrent> [tracker…]`, the packaging-time builder of the `.torrent` a launcher pins (deterministic for the same payload) |

`rea-launcher-ui` does **not** depend on this crate: the window takes
plain data (`DownloadState::FromPlayers`, the seed row's status string)
the launcher maps from `Swarm::status`, so launchers that don't share
compile none of the engine.

## Use it

```toml
[dependencies]
rea-launcher-torrent = { git = "https://github.com/akitaonrails/rea-launcher-sdk", tag = "v0.20.0" }
```

## Examples

### Pin a payload (packaging time)

```rust,no_run
# fn main() -> Result<(), String> {
let created = rea_launcher_torrent::create(
    std::path::Path::new("hd-pack/v0.26.09a"),
    &["udp://tracker.opentrackr.org:1337/announce".into()],
    None,
)?;
std::fs::write("hd-pack.torrent", &created.bytes).map_err(|e| e.to_string())?;
// Commit the .torrent next to the HTTPS pin; its infohash
// (created.infohash) is the identity the whole swarm shares.
# Ok(()) }
```

Only re-create a torrent for a **new version** of the payload: the
infohash is the swarm's identity, so a rebuilt payload breaks it.

### Share what is installed, fetch what is not

```rust,no_run
# fn main() -> Result<(), String> {
let torrent = rea_launcher_torrent::Torrent::from_file(std::path::Path::new("hd-pack.torrent"))
    .map_err(|e| e.to_string())?;
let mut swarm = rea_launcher_torrent::Swarm::start(Default::default())?;
let id = swarm.add(&torrent, rea_launcher_torrent::Add {
    folder: std::path::PathBuf::from("hd-pack/v0.26.09a"),
    peers: vec![],
})?;
// Poll from the window each frame; stop (or drop) when it closes.
if let Some(status) = swarm.status(&id) {
    println!("{}", status.text()); // "Sharing with 3 players (1.2 GB sent)"
}
swarm.stop();
# Ok(()) }
```

## MIGRATION

- **v0.20.0** — new crate. Launchers opt in; nothing else changes.

## Tests

Host tests cover torrent parsing, creation determinism and the magnet
round trip; the swarm is tested by two engines on loopback — one
seeding a synthetic folder, one fetching it with the seeder as its
first peer, no DHT, no trackers, no network beyond 127.0.0.1 — and the
same suite runs under Wine on the i686 Windows target
(`scripts/wine-test`). The advisories the engine tree drags in
(chrono unmaintained, ringbuf 0.4 upstream pin, crypto-hash
unmaintained) are ignored with reasons in the workspace `deny.toml`
and `.cargo/audit.toml` — a launcher adopting this crate copies the
latter next to its own `deny.toml`.
