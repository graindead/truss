//! The Settings page: one tab per section.

use super::*;
use iced::widget::column;

pub(super) const SETTINGS_SCROLL: &str = "settings";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Folders,
    CloneHero,
    /// Only with FST.
    Fst,
    Downloads,
    #[cfg(feature = "rhythmverse")]
    Sources,
    Preview,
    Appearance,
    Updates,
    Credits,
}

impl SettingsTab {
    const ALL: &'static [(SettingsTab, &'static str)] = &[
        (SettingsTab::Folders, "Folders"),
        (SettingsTab::CloneHero, "Clone Hero"),
        (SettingsTab::Fst, "FST"),
        (SettingsTab::Downloads, "Downloads"),
        #[cfg(feature = "rhythmverse")]
        (SettingsTab::Sources, "Chart sources"),
        (SettingsTab::Preview, "Chart preview"),
        (SettingsTab::Appearance, "Appearance"),
        (SettingsTab::Updates, "Updates"),
        (SettingsTab::Credits, "Credits"),
    ];
}

fn muted(t: &Theme) -> text::Style {
    text::Style { color: Some(style::muted(t)) }
}

/// A setting's name, with what it does shown on hover.
fn named(name: &'static str, tip: &'static str) -> Element<'static, Message> {
    iced::widget::tooltip(
        row![text(name).size(13), text("ⓘ").size(11).style(muted)].spacing(5).align_y(Alignment::Center),
        container(text(tip).size(12)).padding([6, 10]).max_width(340).style(style::panel_solid),
        iced::widget::tooltip::Position::Bottom,
    )
    .into()
}

fn name(label: &'static str, tip: Option<&'static str>) -> Element<'static, Message> {
    match tip {
        Some(tip) => named(label, tip),
        None => text(label).size(13).into(),
    }
}

/// One setting: its name on the left, its control on the right.
fn setting(label: &'static str, tip: Option<&'static str>, control: impl Into<Element<'static, Message>>) -> Element<'static, Message> {
    row![container(name(label, tip)).width(Length::Fill), control.into()].spacing(14).align_y(Alignment::Center).into()
}

pub(super) fn switch(label: &'static str, tip: Option<&'static str>, on: bool, msg: fn(bool) -> Message) -> Element<'static, Message> {
    setting(label, tip, toggler(on).on_toggle(msg))
}

fn small(label: &'static str, msg: Message) -> button::Button<'static, Message> {
    button(text(label).size(12)).padding([4, 10]).style(style::secondary).on_press(msg)
}

/// A folder setting: its name, the folder (or what's said instead), and its buttons.
fn folder(label: &'static str, tip: Option<&'static str>, path: String, note: Option<&'static str>, buttons: Vec<Element<'static, Message>>) -> Element<'static, Message> {
    let info = column![name(label, tip), text(path).size(12).wrapping(text::Wrapping::WordOrGlyph)]
        .push(note.map(|n| text(n).size(11).style(muted)))
        .spacing(2);
    row![info.width(Length::Fill)].extend(buttons).spacing(10).align_y(Alignment::Center).into()
}

/// Settings that belong together, in a panel with a line between them.
pub(super) fn group(settings: Vec<Element<'static, Message>>) -> Element<'static, Message> {
    let mut col = column![].spacing(12);
    for (i, s) in settings.into_iter().enumerate() {
        if i > 0 {
            col = col.push(rule::horizontal(1).style(style::rule));
        }
        col = col.push(s);
    }
    container(col).padding(16).width(Length::Fill).style(style::panel).into()
}

impl App {
    pub(super) fn view_settings(&self) -> Element<'_, Message> {
        let has_fst = self.has_fst();
        // FST's tab goes when FST does.
        let open = if self.settings_tab == SettingsTab::Fst && !has_fst { SettingsTab::CloneHero } else { self.settings_tab };
        let tabs = SettingsTab::ALL.iter().filter(|(t, _)| has_fst || *t != SettingsTab::Fst).fold(row![].spacing(6), |r, &(t, label)| {
            r.push(style::tab(label, open == t, 14, Message::SettingsTab(t)))
        });
        let body = match open {
            SettingsTab::Folders => self.folder_settings(),
            SettingsTab::CloneHero => self.clone_hero_settings(),
            SettingsTab::Fst => self.fst_settings(),
            SettingsTab::Downloads => self.download_settings(),
            #[cfg(feature = "rhythmverse")]
            SettingsTab::Sources => self.rv_settings_section(),
            SettingsTab::Preview => self.preview_settings(),
            SettingsTab::Appearance => self.appearance_settings(),
            SettingsTab::Updates => self.update_section(),
            SettingsTab::Credits => credits_section(),
        };
        // Each tab opens at its top, whatever the last one was scrolled to.
        let page = scrollable(container(container(body).max_width(760)).padding([18, 24]).center_x(Length::Fill)).id(SETTINGS_SCROLL).height(Length::Fill);
        column![container(tabs.wrap()).padding([8, 12]), rule::horizontal(1).style(style::rule), page].height(Length::Fill).into()
    }

    fn folder_settings(&self) -> Element<'static, Message> {
        let folders = self.settings.all_library_folders();
        let mut songs = column![row![
            container(name("Songs folders", None)).width(Length::Fill),
            small("Rescan", Message::RescanLibrary),
            button(text("Add folder…").size(12)).padding([4, 10]).on_press(Message::AddLibraryFolder),
        ]
        .spacing(10)
        .align_y(Alignment::Center)]
        .spacing(10);
        if folders.is_empty() {
            songs = songs.push(text("Not set: downloads need a songs folder").size(12).style(text::danger));
        }
        for (idx, f) in folders.iter().enumerate() {
            let default: Element<'static, Message> = if idx == 0 {
                container(text("Downloads go here").size(12)).padding([4, 10]).style(style::panel).into()
            } else {
                small("Make default", Message::MakeDefaultLibrary(idx)).into()
            };
            songs = songs.push(
                row![
                    text(f.display().to_string()).size(13).width(Length::Fill).wrapping(text::Wrapping::WordOrGlyph),
                    default,
                    button(text("Remove").size(12)).padding([4, 10]).style(style::subtle).on_press(Message::RemoveLibraryFolder(idx)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        if self.library_scanning {
            songs = songs.push(text(format!("Scanning… {} charts so far", thousands(self.library_scan_found))).size(12).style(muted));
        } else if !folders.is_empty() {
            songs = songs.push(text(format!("{} charts", thousands(self.library_charts))).size(12).style(muted));
        }

        let (path, note) = match (&self.settings.pack_path, &self.settings.library_path) {
            (Some(p), _) => (p.display().to_string(), None),
            (None, Some(l)) => (l.display().to_string(), Some("Same as your songs folder")),
            (None, None) => ("Not set".to_string(), None),
        };
        let mut buttons = vec![small("Choose…", Message::PickPackFolder).into()];
        if self.settings.pack_path.is_some() {
            buttons.push(button(text("Use songs folder").size(12)).padding([4, 10]).style(style::subtle).on_press(Message::ClearPackFolder).into());
        }
        let mut out = vec![songs.into(), folder("Pack downloads folder", None, path, note, buttons)];

        // The Issue scanner's folders, while it's switched on (it's hidden for now).
        if tools_ui::ISSUE_SCANNER_ENABLED {
            let shown = |p: &Option<PathBuf>| p.as_ref().map_or("Not set".to_string(), |p| p.display().to_string());
            out.push(folder("Issue scanner: folder to check", None, shown(&self.settings.issue_scan_path), None, vec![small("Choose…", Message::PickIssueFolder(false)).into()]));
            out.push(folder("Issue scanner: save the spreadsheet in", None, shown(&self.settings.spreadsheet_output_path), None, vec![small("Choose…", Message::PickIssueFolder(true)).into()]));
        }
        group(out)
    }

    fn clone_hero_settings(&self) -> Element<'static, Message> {
        let s = &self.settings;
        let (path, note) = match (&s.ch_folder, ch_sprites::find_install()) {
            (Some(p), _) if ch_sprites::chosen_install().is_some() => (p.display().to_string(), None),
            (Some(p), _) => (p.display().to_string(), Some("This isn't a Clone Hero folder (it has no Clone Hero_Data)")),
            (None, Some(p)) => (p.display().to_string(), Some("Found automatically")),
            (None, None) => ("Not found".to_string(), None),
        };
        let mut buttons = vec![small("Choose…", Message::PickChFolder).into()];
        if s.ch_folder.is_some() {
            buttons.push(button(text("Find it automatically").size(12)).padding([4, 10]).style(style::subtle).on_press(Message::ChFolderAuto).into());
        }
        let path = match &self.fst_game {
            Some(g) => format!("{path}\nVersion {g}"),
            None => path,
        };
        let game = folder("Clone Hero folder", Some("Charts and colors are shown as Clone Hero draws them, with its own pictures."), path, note, buttons);

        // Nothing to install into until Truss knows where Clone Hero is.
        let fst = self.fst_installed.is_some().then(|| group(vec![self.fst_setting()]));
        column![group(vec![game, self.ch_account_setting()])].push(fst).spacing(14).into()
    }

    /// FST's own options (FST.ini), and what Truss does with it.
    fn fst_settings(&self) -> Element<'static, Message> {
        use fst_options::{Change, Layout, Switch};
        let s = &self.settings;
        let mut page = column![].spacing(14);
        if let Some(o) = &self.fst_options {
            let layout = |i: usize, label: &'static str| {
                let players = i as u8 + 2;
                let list = pick_list(Layout::all(players), Some(Layout::shown(players, o.layouts[i])), |l| Message::FstOption(Change::Layout(l))).text_size(13);
                setting(label, Some("Where the highways go in online songs with this many players. F8 during a song switches it too."), list)
            };
            let mut own = Vec::new();
            if o.has_layouts {
                own.extend([layout(0, "Highways with 2 players"), layout(1, "Highways with 3 players"), layout(2, "Highways with 4 players")]);
            }
            let toggle = |s: Switch, on: bool| toggler(on).on_toggle(move |b| Message::FstOption(Change::Switch(s, b)));
            for (s, label, tip) in [
                (Switch::Mouse, "Mouse in the server browser", "Scroll, click to join, and sort by several columns."),
                (Switch::MenuMouse, "Mouse in the menus (experimental)", "Click for green, right-click for red, and scroll. In Clone Hero's settings, click checkboxes and dropdowns and drag sliders."),
                (Switch::EscapePause, "Escape to pause", "Escape pauses a song, the same as Start."),
                (Switch::PlayHistory, "Play history", "Keeps each song's results for Missed notes, Weak spots and the squeeze marks in Pathing."),
                (Switch::LongPaths, "Long paths", "Lets Clone Hero open songs whose paths are longer than 260 characters."),
                (Switch::FastScans, "Full-speed scans", "Reads more songs at a time. May cause performance issues during scans."),
            ] {
                if let Some(on) = o.switch(s) {
                    own.push(setting(label, Some(tip), toggle(s, on)));
                }
            }
            if let Some(on) = o.switch(Switch::BackgroundCap) {
                own.push(
                    row![
                        column![
                            name("Frame cap in the background", Some("60 FPS in menus and the pause menu while another window is in front.")),
                            text("Recommended. Without it, Clone Hero can run uncapped behind other windows and keep your GPU busy.").size(11).style(if on { muted } else { text::warning }),
                        ]
                        .spacing(3)
                        .width(Length::Fill),
                        toggle(Switch::BackgroundCap, on),
                    ]
                    .spacing(14)
                    .align_y(Alignment::Center)
                    .into(),
                );
            }
            match &self.fst_options_note {
                Some(Ok(())) if !o.live => own.push(text("Restart Clone Hero to apply.").size(12).into()),
                Some(Err(e)) => own.push(text(e.clone()).size(12).style(text::danger).into()),
                _ => {}
            }
            if !own.is_empty() {
                page = page.push(group(own));
            }
        }
        page.push(group(vec![
            switch("Connect to Clone Hero through FST", Some("Adds a Rescan button to Truss while Clone Hero is running with FST."), s.fst_connect, Message::ToggleFstConnect),
            setting(
                "Rescan Clone Hero after downloads",
                Some("Needs Clone Hero running with FST."),
                toggler(s.rescan_ch_after_downloads && s.fst_connect).on_toggle_maybe(s.fst_connect.then_some(Message::ToggleRescanAfterDownloads)),
            ),
        ]))
        .into()
    }

    /// The Clone Hero account Library's scores are from: its name when there's just one, a
    /// choice when several have played on this computer.
    fn ch_account_setting(&self) -> Element<'static, Message> {
        let accounts: Vec<AccountChoice> = self.settings.ch_accounts.iter().map(|(id, name)| AccountChoice { id: *id, name: name.clone() }).collect();
        let current = self.score_account().and_then(|id| accounts.iter().find(|a| a.id == id).cloned());
        let (state, tip): (Element<'static, Message>, &'static str) = match accounts.len() {
            0 => (text("Not found yet").size(12).into(), "Whose scores Library shows. Load a leaderboard in Clone Hero while signed in, and it's found the next time Library opens."),
            1 => (text(current.map(|c| c.to_string()).unwrap_or_default()).size(12).into(), "Whose scores Library shows. Found in Clone Hero's logs."),
            _ => (
                pick_list(accounts, current, Message::PickAccount).text_size(12).padding([4, 8]).into(),
                "Whose scores Library shows. The one Clone Hero uses most, until you choose.",
            ),
        };
        setting("Clone Hero account", Some(tip), state)
    }

    fn download_settings(&self) -> Element<'static, Message> {
        let s = &self.settings;
        group(vec![
            column![
                named("Chart folder name", "{name} {artist} {album} {genre} {year} {charter}. Use / for subfolders."),
                text_input("{artist} - {name} ({charter})", &s.chart_folder_name).on_input(Message::FolderTemplateChanged).size(13).padding(8),
            ]
            .spacing(6)
            .into(),
            switch("Save as .sng files", Some("Keeps each chart as one file instead of extracting it to a folder."), s.is_sng, Message::ToggleSng),
            switch("Download background videos", None, s.download_videos, Message::ToggleVideos),
            switch("Show a notice when downloads finish or fail", None, s.download_notices, Message::ToggleDownloadNotices),
        ])
    }

    /// Note speed and highway length for previews drawn in Clone Hero's layout, stepped and
    /// limited as the game's own settings are. Until changed they follow the player's profile.
    fn preview_settings(&self) -> Element<'static, Message> {
        let s = &self.settings;
        let player = ch_sprites::player_color_profile();
        let mut choices = vec![ProfileChoice(None, format!("Your Clone Hero profile's ({})", player.as_deref().unwrap_or("DefaultColors")))];
        if let Some(dir) = color_profile::folder() {
            choices.extend(color_profile::list(&dir).into_iter().map(|n| ProfileChoice(Some(n.clone()), n)));
        }
        let current = choices.iter().find(|c| c.0 == s.preview_color_profile).cloned().or_else(|| s.preview_color_profile.clone().map(|n| ProfileChoice(Some(n.clone()), n)));

        let profile = if s.preview_note_speed.is_none() || s.preview_highway_length.is_none() {
            ch_sprites::find_install().map(|i| ch_sprites::profile_settings(&i)).unwrap_or((None, None))
        } else {
            (None, None)
        };
        let speed = s.preview_note_speed.or(profile.0).unwrap_or(preview::NOTE_SPEED_DEFAULT);
        let length = s.preview_highway_length.or(profile.1).unwrap_or(preview::HIGHWAY_LENGTH_DEFAULT);
        let stepper = |value: String, v: f32, (lo, hi, step): (f32, f32, f32), on: fn(f32) -> Message| {
            let b = |t: &'static str, to: f32, ok: bool| button(text(t).size(13)).padding([2, 10]).style(style::quiet_button(false)).on_press_maybe(ok.then(|| on(to)));
            row![b("−", v - step, v > lo), text(value).size(13).width(52).align_x(Alignment::Center), b("+", v + step, v < hi)].spacing(6).align_y(Alignment::Center)
        };
        let mut out = vec![
            setting("Note colors", None, pick_list(choices, current, Message::PreviewProfilePicked).text_size(13)),
            setting("Frame rate", Some("Higher frame rates are smoother but use more CPU."), pick_list(FpsChoice::ALL, Some(FpsChoice(s.preview_fps)), Message::FpsPicked).text_size(13)),
            setting("Note speed", None, stepper(format!("{speed}"), speed, preview::NOTE_SPEED_RANGE, Message::PreviewNoteSpeed)),
            setting("Highway length", None, stepper(format!("{length}%"), length, preview::HIGHWAY_LENGTH_RANGE, Message::PreviewHighwayLength)),
        ];
        if s.preview_note_speed.is_some() || s.preview_highway_length.is_some() {
            out.push(button(text("Use my Clone Hero profile's speed and length").size(12)).padding([4, 10]).style(style::quiet_button(false)).on_press(Message::PreviewSpeedFromProfile).into());
        }
        group(out)
    }

    fn appearance_settings(&self) -> Element<'static, Message> {
        let s = &self.settings;
        let picked = backdrop::Backdrop::from_key(&s.window_backdrop);
        let looks = group(vec![
            setting("Theme", None, pick_list(all_themes(&s.custom_themes), Some(ThemeChoice(self.theme.clone())), Message::ThemePicked).text_size(13)),
            setting("Layout", None, pick_list(variants::UiVariant::ALL, Some(self.ui), Message::LayoutPicked).text_size(13)),
            switch("Fretwork tiers next to difficulties", Some("When off, hover a difficulty to see its tier."), s.show_fretwork, Message::ToggleFretwork),
            switch("Colored song names, artists and charters", Some("As charters styled them for Clone Hero."), s.text_colors, Message::ToggleTextColors),
        ]);

        let mut glass = vec![setting("Transparency", None, pick_list(backdrop::Backdrop::ALL, Some(picked), Message::BackdropPicked).text_size(13))];
        if active_backdrop(s) != self.backdrop {
            glass.push(text("Restart Truss to apply.").size(12).into());
        }
        if picked == backdrop::Backdrop::Frosted {
            glass.push(setting(
                "See-through",
                None,
                row![
                    iced::widget::slider(0.1..=1.0, s.glass_transparency, Message::GlassTransparency).step(0.05_f32).on_release(Message::SaveSettings).width(220),
                    text(format!("{:.0}%", s.glass_transparency * 100.0)).size(12).width(40),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            ));
        }
        if theme_transparency(s).is_some() {
            glass.push(text(format!("Your theme \u{201c}{}\u{201d} sets its own transparency, so these don't apply while you use it.", s.theme)).size(12).style(muted).into());
        }
        column![looks, group(glass)].spacing(14).into()
    }

    /// The FST mod in Clone Hero's folder: what's there, a list of its releases (each says which
    /// Clone Hero build it's for) to install any of them, and Remove.
    fn fst_setting(&self) -> Element<'static, Message> {
        let Some(have) = self.fst_installed.clone() else { return space().width(0).height(0).into() };
        let all: &[fst::Release] = match &self.fst_releases {
            Some(Ok(v)) => v,
            _ => &[],
        };
        let current = self.fst_current();
        let chosen = self.fst_chosen();
        let for_game = |r: &fst::Release| r.game.is_some() && r.game == self.fst_game;
        let status = match (&have, current) {
            (fst::Installed::Other, _) => "Clone Hero's folder has a winhttp.dll from another mod, so FST can't go alongside it.".to_string(),
            (fst::Installed::Fst { .. }, Some(r)) => format!(
                "Installed: v{}{}",
                r.release.version,
                r.game.as_ref().map_or(String::new(), |g| format!(", for Clone Hero v{g}"))
            ),
            (fst::Installed::Fst { version, .. }, None) if !all.is_empty() => format!("Experimental build{}", version.as_ref().map_or(String::new(), |v| format!(" (v{v})"))),
            (fst::Installed::Fst { version, .. }, None) => format!("Installed{}", version.as_ref().map_or(String::new(), |v| format!(" (v{v})"))),
            (fst::Installed::None, _) => "Not installed".to_string(),
        };
        let mut info = column![
            named("FST mod", "Faster Scanning Thing: faster song scans, F9 to rescan, and Rescan from Truss. Each version works with one Clone Hero build."),
            text(status).size(12),
        ]
        .spacing(2);
        // The installed FST is for another build of the game: it does nothing there.
        if let (Some(r), Some(g)) = (current, &self.fst_game)
            && r.game.as_ref().is_some_and(|rg| rg != g)
        {
            let fix = match all.iter().find(|r| for_game(r)) {
                Some(m) => format!("pick v{} to use it", m.release.version),
                None => "no FST release is for this build yet".to_string(),
            };
            info = info.push(text(format!("This FST is for another Clone Hero build, so it does nothing on yours: {fix}.")).size(11).style(text::danger));
        } else if let (Some(r), Some(newer)) = (current, all.iter().find(|r| for_game(r))) {
            if newer.release.version != r.release.version && for_game(r) {
                info = info.push(text(format!("v{} is out for your build.", newer.release.version)).size(11).style(muted));
            }
        }
        if let Some(Err(e)) = &self.fst_releases {
            info = info.push(text(format!("Couldn't check GitHub: {e}")).size(11).style(text::danger));
        }
        match &self.fst_install_result {
            Some(Ok(m)) => info = info.push(text(m.clone()).size(11).style(text::success)),
            Some(Err(e)) => info = info.push(text(e.clone()).size(11).style(text::danger)),
            None => {}
        }
        // The list and buttons go on a row of their own under the text, which keeps its width.
        let mut r = row![].spacing(10).align_y(Alignment::Center);
        if !all.is_empty() && have != fst::Installed::Other {
            let choice = |x: &fst::Release| {
                let game = x.game.as_ref().map_or("Clone Hero build not stated".to_string(), |g| format!("for Clone Hero {g}"));
                let mut marks = Vec::new();
                if current.is_some_and(|c| c.sha256 == x.sha256) {
                    marks.push("installed");
                }
                if for_game(x) && all.iter().find(|r| for_game(r)).is_some_and(|n| n.sha256 == x.sha256) {
                    marks.push("best for yours");
                }
                let marks = if marks.is_empty() { String::new() } else { format!("  ({})", marks.join(", ")) };
                FstChoice { version: x.release.version.clone(), label: format!("v{} · {game}{marks}", x.release.version) }
            };
            let options: Vec<FstChoice> = all.iter().map(choice).collect();
            let selected = chosen.map(choice);
            r = r.push(pick_list(options, selected, Message::FstPick).placeholder("Releases").text_size(12).padding([4, 8]));
            if let Some(c) = chosen.filter(|c| current.is_none_or(|cur| cur.sha256 != c.sha256)) {
                let label = if self.fst_installing {
                    "Installing…".to_string()
                } else if matches!(have, fst::Installed::None) {
                    "Install".to_string()
                } else {
                    format!("Switch to v{}", c.release.version)
                };
                r = r.push(button(text(label).size(12)).padding([4, 10]).style(button::primary).on_press_maybe((!self.fst_installing).then_some(Message::InstallFst)));
            }
        }
        if matches!(have, fst::Installed::Fst { .. }) {
            // Like Delete: a second click confirms (back to "Remove" after 5 seconds).
            let armed = self.fst_confirm_remove;
            r = r.push(
                button(text(if armed { "Confirm" } else { "Remove" }).size(12))
                    .padding([4, 10])
                    .style(move |t: &Theme, s| if armed { button::danger(t, s) } else { style::secondary(t, s) })
                    .on_press_maybe((!self.fst_installing).then_some(Message::RemoveFst)),
            );
        }
        r = r.push(space().width(Length::Fill));
        r = r.push(button(text("Releases ↗").size(12)).padding([4, 10]).style(crate::style::subtle).on_press(Message::OpenUrl(fst::RELEASES.into())));
        column![info.width(Length::Fill), r].spacing(8).into()
    }

    fn update_section(&self) -> Element<'static, Message> {
        let current = updater::current_version();
        let (status, action): (String, Option<Element<'static, Message>>) = match &self.update {
            UpdateState::Idle => (format!("Truss {current}"), None),
            UpdateState::Checking { .. } => (format!("Truss {current}. Checking for updates…"), None),
            UpdateState::UpToDate => (format!("Truss {current} is up to date."), None),
            UpdateState::Available(rel) => (
                format!("Truss {} is available (you have {current}).", rel.version),
                Some(
                    row![
                        button(text("What's new ↗").size(13))
                            .padding([6, 12])
                            .style(crate::style::secondary)
                            .on_press(Message::OpenUrl(rel.page_url.clone())),
                        button(text(format!("Update to {}", rel.version)).size(13)).padding([6, 12]).on_press(Message::InstallUpdate),
                    ]
                    .spacing(8)
                    .into(),
                ),
            ),
            UpdateState::Installing(rel, p) => (
                format!("Downloading Truss {}… {:.0}%", rel.version, p * 100.0),
                Some(progress_bar(0.0..=1.0, *p).length(160).girth(8).into()),
            ),
            UpdateState::Ready(v) => (
                format!("Truss {v} is installed. Restart to start using it."),
                Some(button(text("Restart now").size(13)).padding([6, 12]).on_press(Message::RestartForUpdate).into()),
            ),
            UpdateState::Failed(e) => (format!("Update failed: {e}"), None),
        };
        let busy = matches!(self.update, UpdateState::Checking { .. } | UpdateState::Installing(..));
        let mut r = row![text(status).size(13).width(Length::Fill)].spacing(10).align_y(Alignment::Center);
        if let Some(a) = action {
            r = r.push(a);
        }
        if !matches!(self.update, UpdateState::Available(_) | UpdateState::Ready(_) | UpdateState::Installing(..)) {
            r = r.push(
                button(text("Check now").size(13))
                    .padding([6, 12])
                    .style(crate::style::secondary)
                    .on_press_maybe((!busy).then_some(Message::CheckUpdates)),
            );
        }
        column![
            group(vec![r.into(), switch("Check for updates when Truss starts", None, self.settings.check_updates, Message::ToggleCheckUpdates)]),
            changelog_view(&current),
        ]
        .spacing(14)
        .into()
    }
}

/// What changed in each version.
fn changelog_view(current: &str) -> Element<'static, Message> {
    let mut list = column![].spacing(14);
    for (version, items) in changelog() {
        let this = version.trim_start_matches('v') == current.trim_start_matches('v');
        let mut head = row![text(version.clone()).size(14).font(BOLD)].spacing(8).align_y(Alignment::Center);
        if this {
            head = head.push(text("(this version)").size(12).style(muted));
        }
        let mut block = column![head].spacing(4);
        for item in items {
            block = block.push(row![text("\u{2022}").size(12).style(muted), text(item).size(12)].spacing(6));
        }
        list = list.push(block);
    }
    column![text("Changelog").size(15).font(BOLD), list].spacing(12).into()
}

/// The projects Truss is ported from, uses, or is built with.
fn credits_section() -> Element<'static, Message> {
    let link = |name: &'static str, url: &'static str| {
        button(text(format!("{name} ↗")).size(13).wrapping(text::Wrapping::None))
            .padding(0)
            .style(|t: &Theme, st| button::Style {
                background: None,
                text_color: if matches!(st, button::Status::Hovered | button::Status::Pressed) { style::fg(t) } else { style::accent(t) },
                ..Default::default()
            })
            .on_press(Message::OpenUrl(url.to_string()))
    };
    let entry = |name: &'static str, url: &'static str, what: &'static str| -> Element<'static, Message> {
        column![link(name, url), text(what).size(12).style(muted)].spacing(1).into()
    };
    let heading = |s: &'static str| -> Element<'static, Message> {
        container(text(s).size(12).font(BOLD)).padding(iced::Padding { top: 6.0, ..Default::default() }).into()
    };

    let libraries: &[(&str, &str)] = &[
        ("iced", "https://github.com/iced-rs/iced"),
        ("tokio", "https://github.com/tokio-rs/tokio"),
        ("reqwest", "https://github.com/seanmonstar/reqwest"),
        ("rustls", "https://github.com/rustls/rustls"),
        ("serde", "https://github.com/serde-rs/serde"),
        ("Symphonia", "https://github.com/pdeljanov/Symphonia"),
        ("cpal", "https://github.com/RustAudio/cpal"),
        ("midly", "https://github.com/kovaxis/midly"),
        ("tiny-skia", "https://github.com/linebender/tiny-skia"),
        ("cosmic-text", "https://github.com/pop-os/cosmic-text"),
        ("image", "https://github.com/image-rs/image"),
        ("zip", "https://github.com/zip-rs/zip2"),
        ("sevenz-rust2", "https://github.com/hasenbanck/sevenz-rust2"),
        ("unrar", "https://github.com/muja/unrar.rs"),
        ("rusqlite", "https://github.com/rusqlite/rusqlite"),
        ("BLAKE3", "https://github.com/BLAKE3-team/BLAKE3"),
        ("rfd", "https://github.com/PolyMeilex/rfd"),
        ("trash", "https://github.com/Byron/trash-rs"),
        ("rust_xlsxwriter", "https://github.com/jmcnamara/rust_xlsxwriter"),
        ("tokio-tungstenite", "https://github.com/snapview/tokio-tungstenite"),
    ];
    let libs = libraries.iter().fold(row![].spacing(12), |r, (n, u)| r.push(link(n, u))).wrap().vertical_spacing(6);

    column![
        heading("Chart Sources"),
        entry(
            "Chorus Encore",
            "https://www.enchor.us",
            "by Geomitron. Browse's search, chart downloads, previews, chart details and the files Truss checks charts against.",
        ),
        entry("RhythmVerse", "https://rhythmverse.co", "Extra search results (marked RV) and their downloads."),
        entry(
            "Custom Songs Central",
            "https://customsongscentral.com",
            "The Packs tab: the list of packs, their pages and their download links.",
        ),
        entry(
            "Clone Hero Master List",
            crate::game_setlists::SHEET_URL,
            "The Packs tab's game setlists: the community spreadsheet linking the Guitar Hero and Rock Band games converted for Clone Hero.",
        ),
        text("Every chart and pack is the work of its charters and pack makers. Truss only finds and downloads them; please support the sites that host them.")
            .size(12)
            .style(muted),
        heading("Ported from"),
        entry("Bridge", "https://github.com/Geomitron/Bridge", "by Geomitron (GPL-3.0). Truss is a rewrite of Bridge; its search, downloads and folder naming follow it."),
        entry("scan-chart", "https://github.com/Geomitron/scan-chart", "by Geomitron (MIT). Chart reading, the issue checks, and the track hashes leaderboards use."),
        entry("chart-preview", "https://github.com/Geomitron/chart-preview", "by Geomitron (MIT). The note highway preview."),
        entry("Fretwork", "https://github.com/Staycation44/fretwork", "by Staycation (MIT). The Fretwork difficulty tiers."),
        entry("Clone Hero leaderboards", "https://leaderboards.clonehero.net", "Scores, leaderboards and Player Stats, read by open-chl-api, an unofficial client not affiliated with Clone Hero."),
        entry("CHOpt", "https://github.com/GenericMadScientist/CHOpt", "by GMS (GPL-3.0). The Star Power path optimiser and path images."),
        entry("SngFileFormat", "https://github.com/mdsitton/SngFileFormat", "by mdsitton. The .sng file format."),
        heading("Related"),
        entry("CH Scene Switcher", "https://github.com/graindead/chswitcher", "Shares its settings with the Scene Switcher tool."),
        heading("Built with"),
        libs,
        text("Scores come from the Clone Hero leaderboards; song requests from Ouvert.")
            .size(12)
            .style(muted),
    ]
    .spacing(8)
    .into()
}
