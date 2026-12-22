//! Where @GAME@ legitimately comes from: the curated links behind the
//! settings window's "Get the game from" row and `--get-game`.
//!
//! The launcher never ships the game, so a player without it has to get
//! one somewhere — and searching an old game's name is how people land
//! on malware. Record the places you know here, link by link:
//!
//! - the store that still sells it (GOG, Steam, itch.io, the publisher);
//! - the page that says where it went when it was delisted
//!   (PCGamingWiki's availability box), and a wishlist/dreamlist page
//!   when there is demand for it to come back.
//!
//! Rules (`rea_launcher::sources::validate_all`, which the tests below
//! run): `https` only, no credentials in a URL, and **never** a link to
//! a build whose DRM someone else removed (STANDARDS, "DRM").
//!
//! **Replace the placeholder below before the first release.** The
//! scaffold's one entry is PCGamingWiki's search page, which finds any
//! game's page but is not yet *its* page; point it (or a row per shop)
//! at this game, and delete this note.

use rea_launcher::sources::Source;

/// The curated list: the window's row and `--get-game`.
pub const SOURCES: &[Source] = &[Source {
    label: "PCGamingWiki",
    // The scaffold's placeholder: replace with @GAME@'s own page.
    url: "https://www.pcgamingwiki.com/",
    note: Some("where it is sold, and where it went if it was delisted"),
}];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curated_sources_are_valid() {
        rea_launcher::sources::validate_all(SOURCES).unwrap();
    }

    #[test]
    fn the_printed_text_names_the_game_and_every_source() {
        let text = rea_launcher::sources::printed("@GAME@", SOURCES);
        assert!(text.starts_with("Get @GAME@\n"));
        for source in SOURCES {
            assert!(text.contains(&format!("{}: {}", source.label, source.url)));
        }
    }
}
