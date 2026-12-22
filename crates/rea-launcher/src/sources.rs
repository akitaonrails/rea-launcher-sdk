//! Where the game itself comes from: the curated links behind a
//! launcher's "Get the game" button.
//!
//! The launcher never ships the game, so the player has to get it
//! somewhere — and searching an old game's name leads straight to
//! malware. Each launcher therefore records the places it knows: the
//! store that still sells it, the page that explains where it went when
//! it was delisted. The list is the owner's, checked link by link
//! (`Source::validate`), and a link that would hand the player a
//! DRM-stripped build never goes in it (STANDARDS, "DRM").
//!
//! The window draws the list as link buttons ([`rea_launcher_ui`]) and
//! `--get-game` prints it; both come from the same table:
//!
//! ```
//! use rea_launcher::sources::{self, Source};
//! const SOURCES: &[Source] = &[
//!     Source {
//!         label: "GOG",
//!         url: "https://www.gog.com/en/game/colin_mcrae_rally_2005",
//!         note: Some("the v1.1 installer the launcher unpacks"),
//!     },
//!     Source {
//!         label: "PCGamingWiki",
//!         url: "https://www.pcgamingwiki.com/wiki/OutRun_2006",
//!         note: None,
//!     },
//! ];
//! assert!(sources::validate_all(SOURCES).is_ok());
//! assert_eq!(
//!     sources::printed("OutRun 2006: Coast 2 Coast", SOURCES),
//!     "Get OutRun 2006: Coast 2 Coast\n\
//!      GOG: https://www.gog.com/en/game/colin_mcrae_rally_2005\n\
//!      (the v1.1 installer the launcher unpacks)\n\
//!      PCGamingWiki: https://www.pcgamingwiki.com/wiki/OutRun_2006"
//! );
//! ```

use std::fmt::Write as _;

/// One place the game can be got, by the owner's decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    /// The button's text: where it goes ("GOG", "PCGamingWiki").
    pub label: &'static str,
    /// The page it opens; `https`, no credentials, no spaces.
    pub url: &'static str,
    /// One line under the button when the place needs explaining (which
    /// build to buy, what the page tells the player).
    pub note: Option<&'static str>,
}

impl Source {
    /// Why this source is not shippable, when it isn't: an insecure,
    /// empty or malformed URL, or credentials in it (they would be sent
    /// with every request and pasted into bug reports).
    pub fn validate(&self) -> Result<(), String> {
        let rest = self
            .url
            .strip_prefix("https://")
            .ok_or_else(|| format!("{} is not an https link", self.url))?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
        if authority.is_empty() {
            return Err(format!("{} has no host", self.url));
        }
        if authority.contains('@') {
            return Err(format!("{} carries credentials", self.url));
        }
        if self.url.contains(char::is_whitespace) {
            return Err(format!("{} contains spaces", self.url));
        }
        if self.label.trim().is_empty() {
            return Err(format!("{} has no label", self.url));
        }
        Ok(())
    }
}

/// A table the launcher can show: at least one source, every one valid.
pub fn validate_all(sources: &[Source]) -> Result<(), String> {
    if sources.is_empty() {
        return Err("no sources: the launcher cannot tell the player where \
                    the game comes from"
            .into());
    }
    sources
        .iter()
        .try_for_each(|s| s.validate().map_err(|e| e.to_string()))
}

/// The `--get-game` text: the game, then each source and its note.
pub fn printed(title: &str, sources: &[Source]) -> String {
    let mut text = format!("Get {title}");
    for source in sources {
        let _ = writeln!(text);
        let _ = write!(text, "{}: {}", source.label, source.url);
        if let Some(note) = source.note {
            let _ = writeln!(text);
            let _ = write!(text, "({note})");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn source(label: &'static str, url: &'static str) -> Source {
        Source {
            label,
            url,
            note: None,
        }
    }

    #[test]
    fn a_store_link_is_valid() {
        assert!(
            source("GOG", "https://www.gog.com/en/game/dirt_rally")
                .validate()
                .is_ok()
        );
        assert!(
            source("Steam", "https://store.steampowered.com/app/316450/")
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn insecure_empty_and_malformed_links_are_rejected() {
        assert!(
            source("A site", "http://example.org/game")
                .validate()
                .is_err()
        );
        assert!(source("Nowhere", "https://").validate().is_err());
        assert!(
            source("Spaced", "https://example.org/out run")
                .validate()
                .is_err()
        );
        assert!(source("", "https://example.org/game").validate().is_err());
    }

    #[test]
    fn credentials_in_a_link_are_rejected() {
        // A pasted link that carries a session or a login never ships.
        assert!(
            source("A site", "https://user:pass@example.org/game")
                .validate()
                .is_err()
        );
        assert!(
            source("A site", "https://token@example.org/game")
                .validate()
                .is_err()
        );
    }

    #[test]
    fn a_table_needs_at_least_one_valid_source() {
        let one = [source("GOG", "https://www.gog.com/en/game/outrun")];
        assert!(validate_all(&one).is_ok());
        let bad = [
            source("GOG", "https://www.gog.com/en/game/outrun"),
            source("A site", "http://example.org"),
        ];
        assert!(validate_all(&bad).is_err());
        assert!(validate_all(&[]).is_err());
    }

    #[test]
    fn the_printed_text_lists_every_source_and_note() {
        let sources = [
            Source {
                label: "GOG",
                url: "https://www.gog.com/en/game/colin_mcrae_rally_2005",
                note: Some("the v1.1 installer the launcher unpacks"),
            },
            source(
                "PCGamingWiki",
                "https://www.pcgamingwiki.com/wiki/Colin_McRae_Rally_2005",
            ),
        ];
        assert_eq!(
            printed("Colin McRae Rally 2005", &sources),
            "Get Colin McRae Rally 2005\n\
             GOG: https://www.gog.com/en/game/colin_mcrae_rally_2005\n\
             (the v1.1 installer the launcher unpacks)\n\
             PCGamingWiki: https://www.pcgamingwiki.com/wiki/Colin_McRae_Rally_2005"
        );
    }
}
