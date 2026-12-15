// SPDX-License-Identifier: MPL-2.0
//! Bounded, local-only browser preferences; no additional dependencies.
use std::{cell::{Cell, RefCell}, io::Read, path::PathBuf};

#[path = "rustlite_settings.rs"]
mod model;
use model::{Accent, Backdrop, Search, Settings, Theme};

fn accent_rgb(accent: Accent, dark: bool) -> (u8,u8,u8) {
    match (accent, dark) {
        (Accent::Gold,true)=>(255,204,82), (Accent::Gold,false)=>(150,93,0),
        (Accent::Blue,true)=>(139,183,255), (Accent::Blue,false)=>(28,84,177),
        (Accent::Violet,true)=>(196,164,255), (Accent::Violet,false)=>(100,48,175),
        (Accent::Green,true)=>(111,224,176), (Accent::Green,false)=>(0,112,74),
        (Accent::Rose,true)=>(255,156,192), (Accent::Rose,false)=>(171,38,95),
        (Accent::Cyan,true)=>(112,221,238), (Accent::Cyan,false)=>(0,105,129),
        (Accent::Orange,true)=>(255,176,112), (Accent::Orange,false)=>(163,69,12),
        (Accent::Mono,true)=>(218,224,236), (Accent::Mono,false)=>(57,66,84),
    }
}
fn accent_hex(accent: Accent, dark: bool) -> String {
    let (r,g,b) = accent_rgb(accent,dark);
    format!("#{r:02x}{g:02x}{b:02x}")
}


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
                let (r,g,b) = accent_rgb(self.accent,dark);
                let accent = rgb(r,g,b);
                let (base, surface, hover, text, border) = if dark {
                    (rgb(17,19,24),rgb(29,32,40),rgb(40,44,55),rgb(237,241,249),rgb(53,58,70))
                } else {
                    (rgb(239,242,248),rgb(255,255,255),rgb(229,234,244),rgb(28,36,51),rgb(208,215,228))
                };
                let mix = |x: u8, y: u8| ((u16::from(x)*4 + u16::from(y))/5) as u8;
                let selected = rgb(mix(surface.r(),r),mix(surface.g(),g),mix(surface.b(),b));
                let v = &mut style.visuals;
                v.window_fill = surface;
                v.panel_fill = base;
                v.extreme_bg_color = surface;
                v.text_edit_bg_color = Some(surface);
                v.window_corner_radius = egui::CornerRadius::same(self.radius);
                v.window_stroke = egui::Stroke::new(1.0,border);
                v.selection.bg_fill = selected;
                v.selection.stroke = egui::Stroke::new(1.0,accent);
                v.hyperlink_color = accent;
                v.widgets.noninteractive.bg_fill = base;
                v.widgets.noninteractive.weak_bg_fill = base;
                v.widgets.noninteractive.fg_stroke.color = text;
                for (widget,fill,outline) in [
                    (&mut v.widgets.inactive,surface,border),
                    (&mut v.widgets.hovered,hover,accent),
                    (&mut v.widgets.active,selected,accent),
                    (&mut v.widgets.open,selected,accent),
                ] {
                    widget.bg_fill = fill;
                    widget.weak_bg_fill = fill;
                    widget.corner_radius = egui::CornerRadius::same(self.radius);
                    widget.bg_stroke = egui::Stroke::new(1.0,outline);
                    widget.fg_stroke.color = text;
                    widget.expansion = 0.0;
                }
                style.animation_time = if self.motion { 0.16 } else { 0.0 };
                style.spacing.item_spacing = if self.compact { egui::vec2(4.0,3.0) } else { egui::vec2(7.0,7.0) };
                style.spacing.button_padding = if self.compact { egui::vec2(6.0,3.0) } else { egui::vec2(11.0,6.0) };
                style.spacing.interact_size.y = if self.compact { 24.0 } else { 32.0 };
            });
        }
        ctx.request_repaint();
    }
}

thread_local! {
    static SETTINGS: RefCell<Settings> = RefCell::new(Settings::load());
    static REVISION: Cell<u64> = const { Cell::new(0) };
    static ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}
pub(crate) fn apply(ctx: &egui::Context) {
    SETTINGS.with(|s| {
        let s = s.borrow();
        crate::running_app_state::rustlite_filter::set_enabled(s.ad_filter);
        s.apply(ctx);
    });
}
pub(crate) fn set_ad_filter(value: bool) {
    crate::running_app_state::rustlite_filter::set_enabled(value);
    SETTINGS.with(|cell| {
        let mut settings = cell.borrow_mut();
        if settings.ad_filter != value {
            settings.ad_filter = value;
            ERROR.with(|e| *e.borrow_mut() = settings.save().err().map(|err| err.to_string()));
        }
    });
}
pub(crate) fn revision() -> u64 { REVISION.with(Cell::get) }
pub(crate) fn radius() -> u8 { SETTINGS.with(|s| s.borrow().radius) }
pub(crate) fn newtab_appearance() -> serde_json::Value {
    SETTINGS.with(|cell| {
        let s = cell.borrow();
        serde_json::json!({
            "theme": match s.theme { Theme::System=>"system",Theme::Light=>"light",Theme::Dark=>"dark" },
            "accentDark": accent_hex(s.accent,true), "accentLight": accent_hex(s.accent,false),
            "radius": s.radius, "compact": s.compact, "motion": s.motion,
            "backdrop": match s.backdrop { Backdrop::Aurora=>"aurora",Backdrop::Solid=>"solid",Backdrop::Dots=>"dots" },
        })
    })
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
        ui.set_min_width(290.0);
        ui.heading("Оформление RustLite");
        egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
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
            ui.selectable_value(&mut settings.accent, Accent::Rose, "Розовый");
            ui.selectable_value(&mut settings.accent, Accent::Cyan, "Бирюза");
            ui.selectable_value(&mut settings.accent, Accent::Orange, "Коралл");
            ui.selectable_value(&mut settings.accent, Accent::Mono, "Моно");
        });
        ui.horizontal(|ui| {
            let (r,g,b) = accent_rgb(settings.accent, ui.visuals().dark_mode);
            ui.colored_label(egui::Color32::from_rgb(r,g,b), "●  Предпросмотр акцента");
        });
        ui.add(egui::Slider::new(&mut settings.radius, 0..=20).text("Скругление"));
        ui.label("Фон новой вкладки");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut settings.backdrop, Backdrop::Aurora, "Градиент");
            ui.selectable_value(&mut settings.backdrop, Backdrop::Solid, "Однотонный");
            ui.selectable_value(&mut settings.backdrop, Backdrop::Dots, "Точки");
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
        if ui.button("Сбросить оформление").clicked() {
            let defaults = Settings::default();
            settings.theme = defaults.theme;
            settings.accent = defaults.accent;
            settings.radius = defaults.radius;
            settings.backdrop = defaults.backdrop;
            settings.compact = defaults.compact;
            settings.motion = defaults.motion;
        }
        });
        if *settings != old {
            settings.apply(ui.ctx());
            REVISION.with(|r| r.set(r.get().wrapping_add(1)));
            ERROR.with(|e| *e.borrow_mut() = settings.save().err().map(|err| err.to_string()));
        }
        ERROR.with(|e| {
            if let Some(error) = e.borrow().as_ref() { ui.colored_label(egui::Color32::RED, error); }
        });
    });
}

