//! The "Get the game" row: the launcher's curated links to the places
//! the game legitimately comes from.
//!
//! A player without the game searches its name and lands on malware;
//! the launcher knows better. The list is the owner's
//! (`rea_launcher::sources`), shown as link buttons wherever the
//! launcher wants them — the Play tab's "no game found" state, most
//! of all. Pressing one opens the page in the browser (under Wine,
//! the desktop's); the row reports which, for the log:
//!
//! ```
//! # use rea_launcher_ui::egui;
//! # use rea_launcher_ui::sources::{self, Source};
//! # fn ui(ui: &mut rea_launcher_ui::egui::Ui) {
//! const GET: &[Source] = &[
//!     Source {
//!         label: "GOG",
//!         url: "https://www.gog.com/en/game/colin_mcrae_rally_2005",
//!         note: Some("the v1.1 installer the launcher unpacks"),
//!     },
//!     Source {
//!         label: "PCGamingWiki",
//!         url: "https://www.pcgamingwiki.com/wiki/Colin_McRae_Rally_2005",
//!         note: None,
//!     },
//! ];
//! if let Some(opened) = sources::row(ui, GET) {
//!     // "opened the game's GOG page" → launcher.log
//!     let _ = opened;
//! }
//! # }
//! ```
//!
//! Accessibility: each button is a link role named by its label, with
//! the source's note as its description; the buttons carry the focus
//! ring the theme gives every focusable widget.

use eframe::egui::{self, Role, Ui};

// Also re-exported: the row's callers get `Source` from here.
pub use rea_launcher::sources::{Source, printed, validate_all};

use crate::widgets;

/// Draws the sources as one row of link buttons and returns the index
/// of the one pressed this frame (it is already opened in the
/// browser). The player never needs this to play: it is help, not a
/// gate.
pub fn row(ui: &mut Ui, sources: &[Source]) -> Option<usize> {
    let mut opened = None;
    ui.horizontal_wrapped(|ui| {
        widgets::note(ui, "Get the game from");
        ui.add_space(6.0);
        for (index, source) in sources.iter().enumerate() {
            let mut button = widgets::outline_button(ui, source.label);
            if let Some(note) = source.note {
                button = button.on_hover_text(note);
                ui.ctx().accesskit_node_builder(button.id, |node| {
                    node.set_description(note.to_owned());
                });
            }
            // It opens a page: a link to screen readers.
            ui.ctx()
                .accesskit_node_builder(button.id, |node| node.set_role(Role::Link));
            if button.clicked() {
                ui.ctx()
                    .open_url(egui::OpenUrl::new_tab(source.url.to_owned()));
                opened = Some(index);
            }
            ui.add_space(6.0);
        }
    });
    opened
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Queryable};
    use crate::theme::{Metrics, Palette};
    use egui::Role;

    const SOURCES: &[Source] = &[
        Source {
            label: "GOG",
            url: "https://www.gog.com/en/game/colin_mcrae_rally_2005",
            note: Some("the v1.1 installer the launcher unpacks"),
        },
        Source {
            label: "PCGamingWiki",
            url: "https://www.pcgamingwiki.com/wiki/Colin_McRae_Rally_2005",
            note: None,
        },
    ];

    #[derive(Default)]
    struct Seen {
        opened: Vec<usize>,
    }

    fn open() -> testing::Harness<'static, Seen> {
        testing::harness(
            &Palette::default(),
            &Metrics::DEFAULT,
            Seen::default(),
            |ui, seen: &mut Seen| {
                if let Some(opened) = row(ui, SOURCES) {
                    seen.opened.push(opened);
                }
            },
        )
    }

    #[test]
    fn the_row_lists_the_sources_as_links() {
        let ui = open();
        assert!(ui.query_by_label("Get the game from").is_some());
        let gog = ui.get_by_role_and_label(Role::Link, "GOG");
        assert_eq!(
            testing::description(&gog).as_deref(),
            Some("the v1.1 installer the launcher unpacks")
        );
        let wiki = ui.get_by_role_and_label(Role::Link, "PCGamingWiki");
        assert_eq!(testing::description(&wiki), None);
    }

    #[test]
    fn pressing_a_source_opens_its_page_and_reports_which() {
        let mut ui = open();
        ui.get_by_role_and_label(Role::Link, "PCGamingWiki").click();
        ui.step();
        let opened = ui.output().platform_output.commands.iter().any(|command| {
            matches!(
                command,
                egui::OutputCommand::OpenUrl(url)
                    if url.url == "https://www.pcgamingwiki.com/wiki/Colin_McRae_Rally_2005"
            )
        });
        assert!(opened, "the wiki page should open in the browser");
        ui.run();
        assert_eq!(ui.state().opened, [1]);
    }
}
