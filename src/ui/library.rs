//! Library: search, filter and sort over every installed profile, with a
//! press + key-up waveform for each one.

use egui::{Align, Label, Layout, RichText, Ui, vec2};

use super::page_header;
use super::theme::{self, Palette, mix};
use super::widgets::{self, ButtonKind, CardStyle, Icon};
use super::{Action, App, LibrarySort, Nav};
use crate::config::{self, Profile, SwitchKind};

/// Kinds the filter pills expose, in display order.
const KINDS: [SwitchKind; 6] = [
    SwitchKind::Clicky,
    SwitchKind::Tactile,
    SwitchKind::Linear,
    SwitchKind::Thocky,
    SwitchKind::Vintage,
    SwitchKind::Custom,
];

/// Everything the row needs, resolved before painting so the view never touches
/// the engine (or the disk) while laying out.
struct Row {
    profile: Profile,
    press_peaks: Vec<f32>,
    release_peaks: Vec<f32>,
    press_ms: f32,
    release_ms: f32,
}

/// The three controls above the rows. Kept apart from the view so the matching
/// rules can be tested without an egui context.
#[derive(Clone, Debug, Default)]
pub struct Filters {
    query: String,
    kind: Option<SwitchKind>,
}

impl Filters {
    pub fn new(query: &str, kind: Option<SwitchKind>) -> Self {
        Self {
            query: query.trim().to_lowercase(),
            kind,
        }
    }

    pub fn active(&self) -> bool {
        !self.query.is_empty() || self.kind.is_some()
    }

    pub fn kind(&self) -> Option<SwitchKind> {
        self.kind
    }

    /// True when `profile` should be listed under `query` and the kind filter.
    pub fn matches(&self, profile: &Profile) -> bool {
        if let Some(kind) = self.kind
            && profile.kind != kind
        {
            return false;
        }
        self.matches_query(profile)
    }

    /// Query half of the filter on its own, so the family pills can report how
    /// many profiles each kind holds *within the current search* rather than
    /// collapsing to zero as soon as one pill is selected.
    pub fn matches_query(&self, profile: &Profile) -> bool {
        if self.query.is_empty() {
            return true;
        }
        let q = self.query.as_str();
        profile.name.to_lowercase().contains(q)
            || profile.author.to_lowercase().contains(q)
            || profile.description.to_lowercase().contains(q)
            || profile.kind.label().to_lowercase().contains(q)
            || profile.id.to_lowercase().contains(q)
            || (if profile.builtin {
                "built-in"
            } else {
                "custom"
            })
            .contains(q)
    }
}

impl App {
    pub(super) fn view_library(&mut self, ui: &mut Ui, act: &mut Option<Action>) {
        let pal = self.pal;
        page_header(ui, &pal, "Library", Nav::Library.subtitle(), |ui| {
            if widgets::button(ui, &pal, "Import Audio", ButtonKind::Primary)
                .on_hover_text("Pick local .wav, .ogg, .flac or .mp3 files for your library")
                .clicked()
            {
                *act = Some(Action::Import);
            }
            if widgets::button(ui, &pal, "Rescan", ButtonKind::Ghost).clicked() {
                *act = Some(Action::Rescan);
            }
        });

        let filters = Filters::new(&self.library_query, self.library_kind);
        let total = self.profiles.len();
        let builtins = self.profiles.iter().filter(|p| p.builtin).count();
        // Waveforms are resolved only for what the search leaves, so decoding a
        // large library stays off the filtered-out rows.
        let searched: Vec<Profile> = self
            .profiles
            .iter()
            .filter(|p| filters.matches_query(p))
            .cloned()
            .collect();

        let mut rows: Vec<Row> = searched
            .iter()
            .filter(|p| filters.matches(p))
            .cloned()
            .map(|profile| {
                let press_peaks = self.engine.waveform(&profile.press, 40);
                let press_ms = self.engine.sample_duration_ms(&profile.press);
                let (release_peaks, release_ms) = match profile.release.as_ref() {
                    Some(src) => (
                        self.engine.waveform(src, 40),
                        self.engine.sample_duration_ms(src),
                    ),
                    None => (Vec::new(), 0.0),
                };
                Row {
                    profile,
                    press_peaks,
                    release_peaks,
                    press_ms,
                    release_ms,
                }
            })
            .collect();
        sort_rows(&mut rows, self.library_sort);
        let shown = rows.len();

        self.library_controls(ui, &pal, &searched, &filters, act);
        ui.add_space(10.0);

        if shown == 0 {
            self.library_empty(ui, &pal, total, act);
        } else {
            let width = ui.available_width();
            for (group, label) in [(true, "Built-in switches"), (false, "Installed packs")] {
                let group_rows: Vec<&Row> = rows
                    .iter()
                    .filter(|row| row.profile.builtin == group)
                    .collect();
                if group_rows.is_empty() {
                    continue;
                }
                widgets::section_label(ui, &pal, label);
                ui.add_space(6.0);
                for row in group_rows {
                    self.library_row(ui, &pal, row, width, act);
                    ui.add_space(8.0);
                }
                ui.add_space(6.0);
            }
        }

        ui.add_space(6.0);
        widgets::mount_card(ui, &pal, 96.0, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    widgets::label(ui, "Where do packs live?", theme::medium(12.5), pal.text);
                    ui.add_space(2.0);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "Anything you import or install is written to your sound library. \
                                 Import two files at once to pair a key-down with a key-up sample.",
                            )
                            .font(theme::font(11.0))
                            .color(pal.text_muted),
                        )
                        .wrap(),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, &pal, "Open library", ButtonKind::Secondary).clicked() {
                        *act = Some(Action::OpenFolder);
                    }
                });
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            widgets::label(
                ui,
                &config::sounds_dir().display().to_string(),
                theme::mono(10.0),
                pal.text_faint,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::label(
                    ui,
                    &format!(
                        "{builtins} built-in / {} custom",
                        total.saturating_sub(builtins)
                    ),
                    theme::mono(10.5),
                    pal.text_faint,
                );
            });
        });
    }

    /// Search field, kind pills and the sort cycle button. `searched` is the
    /// query-matched set *before* the kind filter, so pill counts stay useful
    /// while a family is selected.
    fn library_controls(
        &self,
        ui: &mut Ui,
        pal: &Palette,
        searched: &[Profile],
        filters: &Filters,
        act: &mut Option<Action>,
    ) {
        let width = ui.available_width();
        let mut query = self.library_query.clone();
        let field_w = (width * 0.42).clamp(220.0, 340.0);
        let filtered = filters.active();
        widgets::search_field(
            ui,
            pal,
            &mut query,
            "Search name, family, author...",
            field_w,
        );
        // Compare rather than trust `Response::changed()`: the clear button
        // inside the field rewrites the value without editing the TextEdit.
        if query != self.library_query {
            // Views never mutate state while painting: the shell applies it.
            *act = Some(Action::LibrarySearch(query));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::sort_pill(ui, pal, self.library_sort.label()).clicked() {
                *act = Some(Action::CycleSort);
            }
        });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::chip(ui, pal, "All", filters.kind().is_none(), searched.len()).clicked() {
                *act = Some(Action::FilterKind(None));
            }
            for kind in KINDS {
                let count = searched.iter().filter(|p| p.kind == kind).count();
                let selected = filters.kind() == Some(kind);
                if widgets::chip(ui, pal, kind.label(), selected, count).clicked() {
                    *act = Some(Action::FilterKind(Some(kind)));
                }
            }
            if filtered {
                ui.add_space(6.0);
                if widgets::text_button(ui, pal, "Clear filters").clicked() {
                    *act = Some(Action::ClearLibraryFilters);
                }
            }
        });
    }

    fn library_empty(&self, ui: &mut Ui, pal: &Palette, total: usize, act: &mut Option<Action>) {
        widgets::mount_card(ui, pal, 92.0, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    widgets::label(ui, "Nothing matches", theme::medium(13.0), pal.text);
                    ui.add_space(2.0);
                    widgets::label(
                        ui,
                        &format!(
                            "{total} profile(s) installed - widen the search or drop a filter."
                        ),
                        theme::font(11.5),
                        pal.text_muted,
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, pal, "Clear filters", ButtonKind::Secondary).clicked() {
                        *act = Some(Action::ClearLibraryFilters);
                    }
                });
            });
        });
    }

    fn library_row(
        &self,
        ui: &mut Ui,
        pal: &Palette,
        row: &Row,
        width: f32,
        act: &mut Option<Action>,
    ) {
        let profile = &row.profile;
        let active = profile.id == self.cfg.profile_id;
        let confirming = self.confirm_delete.as_deref() == Some(profile.id.as_str());
        let kind_color = pal.kind_color(profile.kind);
        let style = CardStyle {
            selected: active,
            interactive: true,
            spotlight: Some(kind_color),
        };
        // Driven by the resolved duration, not the peak count: a release that
        // failed to decode reads as 0 ms and shows the "no sample" state.
        let has_release = row.release_ms > 0.0;
        let (response, _) = widgets::card(ui, pal, vec2(width, 104.0), style, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(236.0, 54.0), Layout::top_down(Align::Min), |ui| {
                    ui.horizontal(|ui| {
                        widgets::label(ui, &profile.name, theme::medium(13.0), pal.text);
                        if !profile.builtin {
                            widgets::badge(ui, pal, "Custom", pal.text_faint);
                        }
                    });
                    ui.add(
                        Label::new(
                            RichText::new(format!(
                                "{} / {} / {}",
                                profile.kind.label(),
                                profile.author,
                                profile.description
                            ))
                            .font(theme::font(10.5))
                            .color(pal.text_faint),
                        )
                        .truncate(),
                    );
                });

                // 236 px of title text on the left, ~272 px of controls on the
                // right; the two meters share whatever is left between them.
                let meters = (ui.available_width() - 508.0).clamp(96.0, 300.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.horizontal(|ui| {
                        widgets::label(ui, "PRESS", theme::mono(9.0), pal.text_faint);
                        widgets::label(
                            ui,
                            &format!("{:.0} ms", row.press_ms),
                            theme::mono(9.0),
                            pal.text_faint,
                        );
                    });
                    widgets::waveform(ui, pal, &row.press_peaks, meters, 22.0, kind_color);
                });

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.horizontal(|ui| {
                        widgets::label(ui, "KEY-UP", theme::mono(9.0), pal.text_faint);
                        let detail = if has_release {
                            format!("{:.0} ms", row.release_ms)
                        } else {
                            "no sample".into()
                        };
                        widgets::label(ui, &detail, theme::mono(9.0), pal.text_faint);
                    });
                    widgets::waveform(
                        ui,
                        pal,
                        &row.release_peaks,
                        meters,
                        22.0,
                        mix(kind_color, pal.text_faint, 0.45),
                    );
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if confirming {
                        if widgets::button(ui, pal, "Remove", ButtonKind::Danger).clicked() {
                            *act = Some(Action::ConfirmDelete);
                        }
                        if widgets::button(ui, pal, "Keep", ButtonKind::Ghost).clicked() {
                            *act = Some(Action::CancelDelete);
                        }
                    } else {
                        if !profile.builtin
                            && widgets::icon_button(ui, pal, Icon::Trash, false)
                                .on_hover_text("Delete this pack")
                                .clicked()
                        {
                            *act = Some(Action::Delete(profile.id.clone()));
                        }
                        if !profile.builtin
                            && widgets::icon_button(ui, pal, Icon::Share, false)
                                .on_hover_text("Share / Export Pack")
                                .clicked()
                        {
                            *act = Some(Action::ExportPack(profile.id.clone()));
                        }
                        if active {
                            widgets::status_pill(ui, pal, "In use", pal.success);
                        } else if widgets::button(ui, pal, "Use", ButtonKind::Secondary).clicked() {
                            *act = Some(Action::Select(profile.id.clone()));
                        }
                        if widgets::icon_button(ui, pal, Icon::Play, false)
                            .on_hover_text("Preview the press")
                            .clicked()
                        {
                            *act = Some(Action::PreviewProfile(profile.id.clone()));
                        }
                        if has_release
                            && widgets::icon_button(ui, pal, Icon::Play, true)
                                .on_hover_text("Preview the key-up")
                                .clicked()
                        {
                            *act = Some(Action::PreviewRelease(profile.id.clone()));
                        }
                    }
                });
            });
        });
        if response.clicked() && !active {
            *act = Some(Action::Select(profile.id.clone()));
        }
    }
}

fn sort_rows(rows: &mut [Row], mode: LibrarySort) {
    match mode {
        LibrarySort::NameAsc => rows.sort_by_cached_key(|row| key_name(&row.profile)),
        LibrarySort::NameDesc => {
            rows.sort_by_cached_key(|row| std::cmp::Reverse(key_name(&row.profile)));
        }
        LibrarySort::PressDesc => rows.sort_by(|a, b| {
            b.press_ms
                .total_cmp(&a.press_ms)
                .then_with(|| key_name(&a.profile).cmp(&key_name(&b.profile)))
        }),
        LibrarySort::Kind => rows.sort_by(|a, b| {
            kind_rank(a.profile.kind)
                .cmp(&kind_rank(b.profile.kind))
                .then_with(|| key_name(&a.profile).cmp(&key_name(&b.profile)))
        }),
    }
}

fn key_name(profile: &Profile) -> String {
    profile.name.to_lowercase()
}

fn kind_rank(kind: SwitchKind) -> u8 {
    KINDS
        .iter()
        .position(|k| *k == kind)
        .map_or(u8::MAX, |index| index as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, name: &str, kind: SwitchKind, builtin: bool) -> Profile {
        Profile {
            id: id.into(),
            name: name.into(),
            kind,
            description: format!("{name} description"),
            author: if builtin {
                "Mechanical Click"
            } else {
                "Community"
            }
            .into(),
            builtin,
            press: crate::config::SampleSource::Embedded(b"", "wav"),
            release: None,
            folder: None,
        }
    }

    fn row(name: &str, kind: SwitchKind, press_ms: f32) -> Row {
        Row {
            profile: profile(&crate::config::slug(name), name, kind, true),
            press_peaks: Vec::new(),
            release_peaks: Vec::new(),
            press_ms,
            release_ms: 0.0,
        }
    }

    #[test]
    fn empty_filters_match_everything() {
        let filters = Filters::default();
        assert!(!filters.active());
        assert!(filters.matches(&profile("x", "Gateron Red", SwitchKind::Linear, true)));
    }

    #[test]
    fn query_matches_name_family_author_and_id() {
        let p = profile(
            "keytyping-deep",
            "Mintty Keytyping Deep",
            SwitchKind::Thocky,
            false,
        );
        for q in ["mintty", "deep", "thocky", "community", "keytyping-deep"] {
            assert!(Filters::new(q, None).matches(&p), "{q} should match");
        }
        assert!(
            Filters::new("  DEEP  ", None).matches(&p),
            "query is trimmed"
        );
        assert!(!Filters::new("buckling", None).matches(&p));
    }

    #[test]
    fn kind_filter_is_exact_and_combines_with_query() {
        let clicky = profile("a", "Cherry MX Blue", SwitchKind::Clicky, true);
        let thocky = profile("b", "Novelkeys Cream", SwitchKind::Thocky, true);
        assert!(Filters::new("", Some(SwitchKind::Clicky)).matches(&clicky));
        assert!(!Filters::new("", Some(SwitchKind::Clicky)).matches(&thocky));
        // Both halves must agree.
        assert!(!Filters::new("cream", Some(SwitchKind::Clicky)).matches(&thocky));
        assert!(Filters::new("cream", Some(SwitchKind::Thocky)).matches(&thocky));
    }

    #[test]
    fn sort_modes_are_total_and_stable() {
        let make = || {
            vec![
                row("holy panda", SwitchKind::Tactile, 120.0),
                row("Alpine Winter", SwitchKind::Linear, 300.0),
                row("buckling spring", SwitchKind::Vintage, 40.0),
            ]
        };

        let mut rows = make();
        sort_rows(&mut rows, LibrarySort::NameAsc);
        // Ordering is case-insensitive; the display name keeps its own casing.
        assert_eq!(
            names(&rows),
            vec!["Alpine Winter", "buckling spring", "holy panda"]
        );

        let mut rows = make();
        sort_rows(&mut rows, LibrarySort::NameDesc);
        assert_eq!(
            names(&rows),
            vec!["holy panda", "buckling spring", "Alpine Winter"]
        );

        let mut rows = make();
        sort_rows(&mut rows, LibrarySort::PressDesc);
        assert_eq!(
            rows.iter().map(|r| r.press_ms).collect::<Vec<_>>(),
            vec![300.0, 120.0, 40.0]
        );

        let mut rows = make();
        sort_rows(&mut rows, LibrarySort::Kind);
        // Family order follows the pill row: Clicky, Tactile, Linear, ...
        assert_eq!(
            rows.iter().map(|r| r.profile.kind).collect::<Vec<_>>(),
            vec![SwitchKind::Tactile, SwitchKind::Linear, SwitchKind::Vintage]
        );
    }

    fn names(rows: &[Row]) -> Vec<String> {
        rows.iter().map(|r| r.profile.name.clone()).collect()
    }
}
