//! Clean, compact single-window GTK4/libadwaita Settings UI for KeySwitch UA (Linux).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use gtk::{gio, glib};
use ks_config::config::SettingsStore;
use ks_config::constants::MODE_CUSTOM;
use ks_engine::{Hotkey, KeySwitchEngine};
use ks_ui::i18n::{LANGUAGE_CHOICES, UiLang, hotkey_problem_text, strings, trigger_choices};
use ks_ui::update_view::update_view;
use ks_updates::{UpdateController, UpdateSnapshot};

use crate::linux_app::VERSION;
use crate::system::AutostartManager;

pub struct Services {
    pub settings: Arc<SettingsStore>,
    pub engine: Arc<KeySwitchEngine>,
    pub updates: Arc<dyn UpdateController>,
    pub autostart: Arc<AutostartManager>,
}

pub struct MainWindow {
    pub window: adw::ApplicationWindow,
    services: Rc<Services>,
    current_lang: UiLang,
    update_status: gtk::Label,
    update_check: gtk::Button,
    update_release: gtk::Button,
    release_url: std::cell::RefCell<String>,
    enabled_switch: gtk::Switch,
    autostart_switch: gtk::Switch,
    syncing: Cell<bool>,
}

fn installed_applications() -> Vec<(String, String)> {
    let mut apps: Vec<(String, String)> = Vec::new();
    for info in gio::AppInfo::all() {
        let name = info.name().to_string();
        let ident = info
            .id()
            .map(|id| id.to_string().trim_end_matches(".desktop").to_owned())
            .unwrap_or_else(|| name.clone());
        if !ident.is_empty() && !apps.iter().any(|(existing, _)| existing.eq_ignore_ascii_case(&ident)) {
            apps.push((ident, name));
        }
    }
    apps.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    apps
}

impl MainWindow {
    #[must_use]
    #[expect(clippy::too_many_lines, reason = "compact single-window GTK settings layout")]
    pub fn build(app: &adw::Application, services: Rc<Services>, on_quit: Rc<dyn Fn()>) -> Rc<Self> {
        let cfg = services.settings.snapshot();
        let lang = UiLang::from_code(&cfg.language);
        let s = strings(lang);

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(s.window_title)
            .default_width(520)
            .default_height(600)
            .build();

        let header = adw::HeaderBar::new();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&header);

        let scroll = gtk::ScrolledWindow::builder().vexpand(true).build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();

        let subtitle = gtk::Label::builder().label(s.subtitle).xalign(0.0).wrap(true).build();
        subtitle.add_css_class("dim-label");
        content.append(&subtitle);

        // Status label
        let status_label = gtk::Label::builder().xalign(0.0).build();

        // Language row
        let lang_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let lang_lbl = gtk::Label::builder().label(s.language_label).hexpand(true).xalign(0.0).build();
        let lang_names: Vec<&str> = LANGUAGE_CHOICES.iter().map(|(_, name)| *name).collect();
        let lang_drop = gtk::DropDown::from_strings(&lang_names);
        let lang_idx = LANGUAGE_CHOICES.iter().position(|(code, _)| *code == cfg.language).unwrap_or(0);
        lang_drop.set_selected(u32::try_from(lang_idx).unwrap_or(0));
        lang_row.append(&lang_lbl);
        lang_row.append(&lang_drop);
        content.append(&lang_row);

        // Trigger row
        let trig_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let trig_lbl = gtk::Label::builder().label(s.trigger_label).hexpand(true).xalign(0.0).build();
        let triggers = trigger_choices(lang);
        let trig_names: Vec<&str> = triggers.iter().map(|(_, name)| *name).collect();
        let trig_drop = gtk::DropDown::from_strings(&trig_names);
        let trig_idx = triggers.iter().position(|(code, _)| *code == cfg.convert_mode).unwrap_or(0);
        trig_drop.set_selected(u32::try_from(trig_idx).unwrap_or(0));
        trig_row.append(&trig_lbl);
        trig_row.append(&trig_drop);
        content.append(&trig_row);

        // Custom hotkey row
        let hk_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let hk_lbl = gtk::Label::builder().label(s.custom_hotkey_label).xalign(0.0).build();
        let hk_entry = gtk::Entry::builder()
            .text(&cfg.convert_hotkey)
            .placeholder_text(s.custom_hotkey_placeholder)
            .hexpand(true)
            .sensitive(cfg.convert_mode == MODE_CUSTOM)
            .build();
        let hk_apply = gtk::Button::builder().label(s.apply_button).sensitive(cfg.convert_mode == MODE_CUSTOM).build();
        hk_row.append(&hk_lbl);
        hk_row.append(&hk_entry);
        hk_row.append(&hk_apply);
        content.append(&hk_row);

        // Enabled switch
        let en_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let en_lbl = gtk::Label::builder().label(s.enabled_label).hexpand(true).xalign(0.0).build();
        let enabled_switch = gtk::Switch::builder().active(cfg.enabled).valign(gtk::Align::Center).build();
        en_row.append(&en_lbl);
        en_row.append(&enabled_switch);
        content.append(&en_row);

        // Autostart switch
        let auto_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let auto_lbl = gtk::Label::builder().label(s.autostart_label).hexpand(true).xalign(0.0).build();
        let autostart_switch = gtk::Switch::builder().active(cfg.autostart).valign(gtk::Align::Center).build();
        auto_row.append(&auto_lbl);
        auto_row.append(&autostart_switch);
        content.append(&auto_row);

        // Exclusions
        content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let ex_lbl = gtk::Label::builder().label(s.exclusions_label).xalign(0.0).build();
        ex_lbl.add_css_class("heading");
        content.append(&ex_lbl);
        let ex_hint = gtk::Label::builder().label(s.exclusions_hint).xalign(0.0).wrap(true).build();
        ex_hint.add_css_class("dim-label");
        content.append(&ex_hint);

        let catalog = installed_applications();
        let mut picker_labels = vec![s.app_picker_placeholder.to_owned()];
        for (ident, name) in &catalog {
            picker_labels.push(format!("{name} ({ident})"));
        }
        let picker_refs: Vec<&str> = picker_labels.iter().map(String::as_str).collect();
        let pick_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let app_picker = gtk::DropDown::from_strings(&picker_refs);
        app_picker.set_hexpand(true);
        let add_btn = gtk::Button::with_label(s.add_button);
        pick_row.append(&app_picker);
        pick_row.append(&add_btn);
        content.append(&pick_row);

        let text_view = gtk::TextView::builder().height_request(96).build();
        text_view.buffer().set_text(&cfg.excluded_applications.join("\n"));
        let tv_frame = gtk::Frame::new(None);
        let tv_scroll = gtk::ScrolledWindow::builder().min_content_height(96).child(&text_view).build();
        tv_frame.set_child(Some(&tv_scroll));
        content.append(&tv_frame);

        let save_ex_btn = gtk::Button::builder().label(s.save_exclusions_button).halign(gtk::Align::Start).build();
        content.append(&save_ex_btn);

        // Updates section
        content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let upd_heading = gtk::Label::builder()
            .label(format!("{} ({} {VERSION})", s.updates_label, s.version_prefix))
            .xalign(0.0)
            .build();
        upd_heading.add_css_class("heading");
        content.append(&upd_heading);

        let priv_note = gtk::Label::builder().label(s.updates_privacy_note).xalign(0.0).wrap(true).build();
        priv_note.add_css_class("dim-label");
        content.append(&priv_note);

        let update_status = gtk::Label::builder().label(s.update_idle).xalign(0.0).wrap(true).build();
        content.append(&update_status);

        let upd_btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let update_check = gtk::Button::with_label(s.check_updates_button);
        let update_release = gtk::Button::with_label(s.update_open_release_button);
        update_release.set_visible(false);
        upd_btns.append(&update_check);
        upd_btns.append(&update_release);
        content.append(&upd_btns);

        // Footer
        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        status_label.set_hexpand(true);
        let quit_btn = gtk::Button::with_label(s.quit_button);
        footer.append(&status_label);
        footer.append(&quit_btn);
        content.append(&footer);

        scroll.set_child(Some(&content));
        root.append(&scroll);
        window.set_content(Some(&root));

        let main = Rc::new(MainWindow {
            window,
            services: Rc::clone(&services),
            current_lang: lang,
            update_status,
            update_check: update_check.clone(),
            update_release: update_release.clone(),
            release_url: std::cell::RefCell::new(String::new()),
            enabled_switch: enabled_switch.clone(),
            autostart_switch: autostart_switch.clone(),
            syncing: Cell::new(false),
        });

        // Wire handlers
        {
            let svc = Rc::clone(&services);
            lang_drop.connect_selected_notify(move |drop| {
                let idx = usize::try_from(drop.selected()).unwrap_or(0);
                if let Some((code, _)) = LANGUAGE_CHOICES.get(idx) {
                    let code = (*code).to_owned();
                    let _ = svc.settings.update(|c| c.language = code);
                }
            });
        }
        {
            let svc = Rc::clone(&services);
            let hk_e = hk_entry.clone();
            let hk_a = hk_apply.clone();
            let st = status_label.clone();
            trig_drop.connect_selected_notify(move |drop| {
                let idx = usize::try_from(drop.selected()).unwrap_or(0);
                if let Some((mode, _)) = triggers.get(idx) {
                    let is_custom = *mode == MODE_CUSTOM;
                    hk_e.set_sensitive(is_custom);
                    hk_a.set_sensitive(is_custom);
                    let mode_s = (*mode).to_owned();
                    let _ = svc.settings.update(|c| c.convert_mode = mode_s);
                    st.set_label(s.saved_status);
                }
            });
        }
        {
            let svc = Rc::clone(&services);
            let hk_e = hk_entry.clone();
            let st = status_label.clone();
            hk_apply.connect_clicked(move |_| {
                let raw = hk_e.text().to_string();
                match Hotkey::parse(&raw) {
                    Ok(_) => {
                        let _ = svc.settings.update(|c| {
                            MODE_CUSTOM.clone_into(&mut c.convert_mode);
                            raw.trim().clone_into(&mut c.convert_hotkey);
                        });
                        st.set_label(s.saved_status);
                    }
                    Err(problem) => st.set_label(hotkey_problem_text(lang, problem)),
                }
            });
        }
        {
            let m = Rc::clone(&main);
            let st = status_label.clone();
            enabled_switch.connect_state_set(move |_, active| {
                if !m.syncing.get() {
                    m.services.engine.set_enabled(active);
                    st.set_label(s.saved_status);
                }
                glib::Propagation::Proceed
            });
        }
        {
            let m = Rc::clone(&main);
            let st = status_label.clone();
            autostart_switch.connect_state_set(move |sw, active| {
                if !m.syncing.get() {
                    match m.services.autostart.set_enabled(active, true) {
                        Ok(()) => {
                            let _ = m.services.settings.update(|c| c.autostart = active);
                            st.set_label(s.saved_status);
                        }
                        Err(err) => {
                            st.set_label(&err.to_string());
                            m.syncing.set(true);
                            sw.set_active(!active);
                            m.syncing.set(false);
                        }
                    }
                }
                glib::Propagation::Proceed
            });
        }
        {
            let svc = Rc::clone(&services);
            let tv = text_view.clone();
            let picker = app_picker.clone();
            let st = status_label.clone();
            add_btn.connect_clicked(move |_| {
                let idx = usize::try_from(picker.selected()).ok().and_then(|i| i.checked_sub(1));
                if let Some(i) = idx
                    && let Some((ident, _)) = catalog.get(i)
                {
                    let ident = ident.clone();
                    if let Ok(updated) = svc.settings.update(|c| c.excluded_applications.push(ident)) {
                        tv.buffer().set_text(&updated.excluded_applications.join("\n"));
                        st.set_label(s.saved_status);
                    }
                }
            });
        }
        {
            let svc = Rc::clone(&services);
            let tv = text_view.clone();
            let st = status_label.clone();
            save_ex_btn.connect_clicked(move |_| {
                let buf = tv.buffer();
                let raw = buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string();
                let apps: Vec<String> = raw.lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect();
                if let Ok(updated) = svc.settings.update(|c| c.excluded_applications = apps) {
                    buf.set_text(&updated.excluded_applications.join("\n"));
                    st.set_label(s.saved_status);
                }
            });
        }
        {
            let svc = Rc::clone(&services);
            update_check.connect_clicked(move |_| {
                svc.updates.check(false, false);
            });
        }
        {
            let m = Rc::clone(&main);
            update_release.connect_clicked(move |_| {
                let url = m.release_url.borrow().clone();
                if !url.is_empty() {
                    let _ = gio::AppInfo::launch_default_for_uri(&url, gio::AppLaunchContext::NONE);
                }
            });
        }
        {
            quit_btn.connect_clicked(move |_| on_quit());
        }

        // Hide to tray when closing the window
        main.window.connect_close_request(|win| {
            win.set_visible(false);
            glib::Propagation::Stop
        });

        let snap = services.updates.snapshot();
        main.apply_update_snapshot(&snap);
        main
    }

    #[must_use]
    pub fn language(&self) -> UiLang {
        self.current_lang
    }

    pub fn sync_from_settings(&self) {
        let cfg = self.services.settings.snapshot();
        self.syncing.set(true);
        self.enabled_switch.set_active(cfg.enabled);
        self.autostart_switch.set_active(cfg.autostart);
        self.syncing.set(false);
    }

    pub fn apply_update_snapshot(&self, snapshot: &UpdateSnapshot) {
        let view = update_view(snapshot, self.current_lang, false);
        self.update_status.set_label(&view.status_text);
        self.update_check.set_sensitive(view.check_enabled);
        *self.release_url.borrow_mut() = view.release_url;
        self.update_release.set_visible(view.open_release_enabled);
    }
}
