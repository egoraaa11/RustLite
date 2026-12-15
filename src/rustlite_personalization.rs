// SPDX-License-Identifier: MPL-2.0
//! Bounded, local-only browser preferences; no additional dependencies.
use std::{cell::RefCell, io::Read, path::PathBuf};

#[path = "rustlite_settings.rs"]
mod model;
use model::{Accent, Search, Settings, Theme};

impl Settings {
    fn path() -> Option<PathBuf> {
        Some(crate::prefs::default_config_directory()?.join("personalization.conf"))
    }
    fn load() -> Self {
        let Some(path) = Self::path() else { return Self::default(); };
        let Ok(file) = std::fs::File::open(path) else { return Self::default(); };
        let mut data = String::new();
        if file.take(4097).read_to_string(&mut data).is_err() || data.len()>4096 { return Self::default(); }
        Self::parse(&data)
    }
    fn save(&self) -> std::io::Result<()> {
        let path = Self::path().ok_or_else(|| std::io::Error::other("No profile directory"))?;
        std::fs::create_dir_all(path.parent().ok_or_else(|| std::io::Error::other("No profile folder"))?)?;
        let temp = path.with_extension("tmp");
        std::fs::write(&temp, self.serialize())?;
        std::fs::rename(temp, path)
    }
    fn apply(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.theme {
            Theme::System => egui::ThemePreference::System,
            Theme::Light => egui::ThemePreference::Light,
            Theme::Dark => egui::ThemePreference::Dark,
        });
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            ctx.style_mut_of(theme, |style| {
                let rgb = egui::Color32::from_rgb;
                let dark = style.visuals.dark_mode;
                let accent = match (self.accent, dark) {
                    (Accent::Gold,true)=>rgb(255,204,82), (Accent::Gold,false)=>rgb(159,101,0),
                    (Accent::Blue,true)=>rgb(133,180,255), (Accent::Blue,false)=>rgb(24,83,166),
                    (Accent::Violet,true)=>rgb(197,162,255), (Accent::Violet,false)=>rgb(103,55,171),
                    (Accent::Green,true)=>rgb(107,220,174), (Accent::Green,false)=>rgb(0,115,77),
                };
                style.visuals.selection.stroke = egui::Stroke::new(1.0, accent);
                style.visuals.hyperlink_color = accent;
                style.animation_time = if self.motion { 0.10 } else { 0.0 };
                style.spacing.item_spacing = if self.compact { egui::vec2(3.0,3.0) } else { egui::vec2(5.0,5.0) };
                style.spacing.button_padding = if self.compact { egui::vec2(5.0,3.0) } else { egui::vec2(8.0,5.0) };
                style.spacing.interact_size.y = if self.compact { 24.0 } else { 28.0 };
            });
        }
        ctx.request_repaint();
    }
}

thread_local! {
    static SETTINGS: RefCell<Settings> = RefCell::new(Settings::load());
    static ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}
pub(crate) fn apply(ctx: &egui::Context) {
    SETTINGS.with(|s| s.borrow().apply(ctx));
}
pub(crate) fn record_history() -> bool { SETTINGS.with(|s| s.borrow().history) }
pub(crate) fn https_only() -> bool { SETTINGS.with(|s| s.borrow().https_only) }
pub(crate) fn show_services() -> bool { SETTINGS.with(|s| s.borrow().services) }

pub(crate) fn search_template(fallback: &str) -> &str {
    SETTINGS.with(|s| match s.borrow().search {
        Search::Default=>fallback,
        Search::Yandex=>"https://yandex.ru/search/?text=%s",
        Search::Google=>"https://www.google.com/search?q=%s",
        Search::DuckDuckGo=>"https://duckduckgo.com/?q=%s",
        Search::Bing=>"https://www.bing.com/search?q=%s",
    })
}
pub(crate) fn start_page_search() -> (&'static str, &'static str, &'static str) {
    SETTINGS.with(|s| match s.borrow().search {
        Search::Default | Search::Yandex => ("https://yandex.ru/search/", "text", "Яндекс"),
        Search::Google => ("https://www.google.com/search", "q", "Google"),
        Search::DuckDuckGo => ("https://duckduckgo.com/", "q", "DuckDuckGo"),
        Search::Bing => ("https://www.bing.com/search", "q", "Bing"),
    })
}
pub(crate) fn menu(ui: &mut egui::Ui) {
    SETTINGS.with(|cell| {
        let mut settings = cell.borrow_mut();
        let old = settings.clone();
        ui.heading("Персонализация");
        ui.label("Тема");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut settings.theme, Theme::System, "Системная");
            ui.selectable_value(&mut settings.theme, Theme::Light, "Светлая");
            ui.selectable_value(&mut settings.theme, Theme::Dark, "Тёмная");
        });
        ui.label("Акцент");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut settings.accent, Accent::Gold, "Золото");
            ui.selectable_value(&mut settings.accent, Accent::Blue, "Синий");
            ui.selectable_value(&mut settings.accent, Accent::Violet, "Фиолетовый");
            ui.selectable_value(&mut settings.accent, Accent::Green, "Зелёный");
        });
        ui.checkbox(&mut settings.compact, "Компактная панель");
        ui.checkbox(&mut settings.motion, "Плавные переходы");
        ui.separator();
        ui.label("Поисковая система (адресная строка и новая вкладка)");
        egui::ComboBox::from_id_salt("rustlite-search-provider")
            .selected_text(match settings.search {
                Search::Default=>"По умолчанию",Search::Yandex=>"Яндекс",Search::Google=>"Google",
                Search::DuckDuckGo=>"DuckDuckGo",Search::Bing=>"Bing",
            }).show_ui(ui, |ui| {
                ui.selectable_value(&mut settings.search, Search::Default,"По умолчанию");
                ui.selectable_value(&mut settings.search, Search::Yandex,"Яндекс");
                ui.selectable_value(&mut settings.search, Search::Google,"Google");
                ui.selectable_value(&mut settings.search, Search::DuckDuckGo,"DuckDuckGo");
                ui.selectable_value(&mut settings.search, Search::Bing,"Bing");
            });
        ui.checkbox(&mut settings.services, "Показывать меню сервисов Яндекса");
        ui.checkbox(&mut settings.history, "Записывать историю RustLite");
        ui.checkbox(&mut settings.https_only, "Запрещать переходы на HTTP");
        ui.small("HTTPS-only: блокирует незашифрованные HTTP-переходы, в том числе на локальные сайты; не проверяет репутацию сайтов.");
        ui.small("Пауза истории не отключает cookies, кэш и журналы сайтов. Это не режим инкогнито.");
        if ui.button("Сбросить настройки оформления").clicked() { *settings = Settings::default(); }
        if *settings != old {
            settings.apply(ui.ctx());
            ERROR.with(|e| *e.borrow_mut() = settings.save().err().map(|err| err.to_string()));
        }
        ERROR.with(|e| {
            if let Some(error) = e.borrow().as_ref() { ui.colored_label(egui::Color32::RED, error); }
        });
    });
}

