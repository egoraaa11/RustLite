"""Integrate native browser tools into the pinned, already patched Servo tree."""
import pathlib
import sys

root = pathlib.Path(sys.argv[1]).resolve()
shell = root / "ports" / "servoshell"
gui = shell / "desktop" / "gui.rs"
win = shell / "window.rs"
app = shell / "running_app_state.rs"

def once(code, old, new):
    if code.count(old) != 1:
        raise RuntimeError("Unexpected source anchor: " + old[:140])
    return code.replace(old, new, 1)

code = app.read_text(encoding="utf-8")
code = once(code, "    NewWebView,\n", "    NewWebView,\n    OpenUrlInTab(Url),\n    RestoreClosedTab,\n")
app.write_text(code, encoding="utf-8")

code = win.read_text(encoding="utf-8")
code = once(code, "    sleeping_webviews: RefCell<Vec<(WebViewId, Url, String)>>,\n", """    sleeping_webviews: RefCell<Vec<(WebViewId, Url, String)>>,
    pinned_webviews: RefCell<std::collections::HashSet<WebViewId>>,
    recently_closed: RefCell<Vec<Url>>,
""")
code = once(code, "            sleeping_webviews: Default::default(),\n", """            sleeping_webviews: Default::default(),
            pinned_webviews: Default::default(),
            recently_closed: Default::default(),
""")
code = once(code, "    fn sleep_webview(&self, id: WebViewId) {\n        if self.webview_collection.borrow().active_id() == Some(id) {", """    #[allow(dead_code)]
    pub(crate) fn is_pinned(&self, id: WebViewId) -> bool {
        self.pinned_webviews.borrow().contains(&id)
    }

    #[allow(dead_code)]
    pub(crate) fn toggle_pin(&self, id: WebViewId) {
        let mut pinned = self.pinned_webviews.borrow_mut();
        if !pinned.remove(&id) { pinned.insert(id); }
        self.set_needs_update();
        self.set_needs_repaint();
    }

    #[allow(dead_code)]
    pub(crate) fn has_closed_tabs(&self) -> bool {
        !self.recently_closed.borrow().is_empty()
    }

    fn sleep_webview(&self, id: WebViewId) {
        if self.is_pinned(id) || self.webview_collection.borrow().active_id() == Some(id) {""")
code = once(code, "        self.platform_window\n            .dismiss_embedder_controls_for_webview(webview_id);", """        self.pinned_webviews.borrow_mut().remove(&webview_id);
        self.platform_window
            .dismiss_embedder_controls_for_webview(webview_id);""")
code = once(code, "                UserInterfaceCommand::CloseWebView(id) => {\n                    self.set_needs_update();", """                UserInterfaceCommand::OpenUrlInTab(url) => {
                    self.create_and_activate_toplevel_webview(
                        state.clone(), TopLevelWebViewCreationRequest::WithUrl(url),
                    );
                },
                UserInterfaceCommand::RestoreClosedTab => {
                    let url = self.recently_closed.borrow_mut().pop();
                    if let Some(url) = url {
                        self.create_and_activate_toplevel_webview(
                            state.clone(), TopLevelWebViewCreationRequest::WithUrl(url),
                        );
                    }
                },
                UserInterfaceCommand::CloseWebView(id) => {
                    if self.is_pinned(id) { continue; }
                    if let Some(url) = self.webview_by_id(id).and_then(|view| view.url()) {
                        if matches!(url.scheme(), "http" | "https") &&
                            url.username().is_empty() && url.password().is_none() &&
                            url.as_str().len() <= 8192
                        {
                            let mut closed = self.recently_closed.borrow_mut();
                            if closed.len() >= 32 { closed.remove(0); }
                            closed.push(url);
                        }
                    }
                    self.set_needs_update();""")
win.write_text(code, encoding="utf-8")

code = gui.read_text(encoding="utf-8")
code = once(code, "    tiles: Vec<LibraryEntry>,\n    error: Option<String>,", """    tiles: Vec<LibraryEntry>,
    error: Option<String>,
    tab_query: String,
    notes: String,
    notes_status: String,
    saved_set: Vec<LibraryEntry>,""")
code = once(code, '            tiles: Self::read("tiles.tsv", TILE_LIMIT),\n            error: None,', """            tiles: Self::read("tiles.tsv", TILE_LIMIT),
            error: None,
            tab_query: String::new(),
            notes: Self::read_notes(),
            notes_status: String::new(),
            saved_set: Self::read("saved-tabs.tsv", 32),""")
code = once(code, "    fn write(name: &str, entries: &[LibraryEntry]) -> std::io::Result<()> {", """    fn read_notes() -> String {
        use std::io::Read;
        let Some(path) = Self::path("notes.txt") else { return String::new(); };
        let Ok(file) = std::fs::File::open(path) else { return String::new(); };
        let mut text = String::new();
        if file.take(256 * 1024).read_to_string(&mut text).is_err() { return String::new(); }
        text
    }

    fn save_notes(&mut self) {
        let result = (|| -> std::io::Result<()> {
            let path = Self::path("notes.txt").ok_or_else(|| std::io::Error::other("No profile"))?;
            std::fs::create_dir_all(path.parent().ok_or_else(|| std::io::Error::other("No folder"))?)?;
            if self.notes.len() > 256 * 1024 { return Err(std::io::Error::other("Notes limit: 256 KiB")); }
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, &self.notes)?;
            std::fs::rename(tmp, path)
        })();
        self.notes_status = match result {
            Ok(()) => "Сохранено локально".into(),
            Err(error) => format!("Ошибка: {error}"),
        };
    }

    fn write(name: &str, entries: &[LibraryEntry]) -> std::io::Result<()> {""")
code = once(code, "fn browser_library_toolbar(ui: &mut egui::Ui, window: &ServoShellWindow, state: &RunningAppState) {", """fn open_service_tab(ui: &mut egui::Ui, window: &ServoShellWindow, address: &str) {
    if let Ok(url) = Url::parse(address) {
        window.queue_user_interface_command(UserInterfaceCommand::OpenUrlInTab(url));
        ui.close();
    }
}

fn tab_manager(ui: &mut egui::Ui, window: &ServoShellWindow, query: &mut String) {
    ui.add(egui::TextEdit::singleline(query).hint_text("Название или адрес").char_limit(240));
    let query = query.trim().to_lowercase();
    egui::ScrollArea::vertical().id_salt("rustlite-tab-search").max_height(280.0).show(ui, |ui| {
        for (id, view) in window.webviews() {
            let title = view.page_title().unwrap_or_default();
            let url = view.url().map(|u| u.to_string()).unwrap_or_default();
            if !title.to_lowercase().contains(&query) && !url.to_lowercase().contains(&query) { continue; }
            let label = if title.is_empty() { &url } else { &title };
            let prefix = if window.is_pinned(id) { "● " } else { "" };
            if ui.button(format!("{prefix}{}", truncate_with_ellipsis(label, 48))).on_hover_text(&url).clicked() {
                window.activate_webview(id);
                ui.close();
            }
        }
        for (id, url, title) in window.sleeping_webviews() {
            if !title.to_lowercase().contains(&query) && !url.as_str().to_lowercase().contains(&query) { continue; }
            if ui.button(format!("Сон: {}", truncate_with_ellipsis(&title, 42))).on_hover_text(url.as_str()).clicked() {
                window.queue_user_interface_command(UserInterfaceCommand::RestoreSleepingWebView(id));
                ui.close();
            }
        }
    });
    if ui.add_enabled(window.has_closed_tabs(), egui::Button::new("Вернуть закрытую вкладку")).clicked() {
        window.queue_user_interface_command(UserInterfaceCommand::RestoreClosedTab);
        ui.close();
    }
}

fn capture_page(view: &WebView) {
    let Some(dir) = crate::prefs::default_storage_directory().map(|path| path.join("screenshots")) else { return; };
    view.take_screenshot(None, move |result| {
        let Ok(image) = result else { warn!("RustLite: screenshot capture failed"); return; };
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            std::fs::create_dir_all(&dir)?;
            let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
            image.save(dir.join(format!("page-{time}.png")))?;
            Ok(())
        })();
        if let Err(error) = result { warn!("RustLite: screenshot save failed: {error}"); }
    });
}

const READING_STYLE: &str = r#"(() => {
  const id = 'rustlite-local-reading-style';
  const old = document.getElementById(id);
  if (old) { if (old.tagName === 'STYLE') old.remove(); return; }
  if (!document.querySelector('article, main, [role=main]')) return;
  const style = document.createElement('style'); style.id = id;
  style.textContent = 'article,main,[role=main]{max-width:76ch!important;margin-inline:auto!important;line-height:1.75!important;font-size:19px!important} article p,main p{line-height:1.75!important;font-size:19px!important} article img,main img{max-width:100%!important;height:auto!important}';
  (document.head || document.documentElement).appendChild(style);
})()"#;

fn browser_library_toolbar(ui: &mut egui::Ui, window: &ServoShellWindow, state: &RunningAppState) {""")
code = once(code, "                    if ui.button(title).clicked() { library_go(ui, window, url); }", "                    if ui.button(title).clicked() { open_service_tab(ui, window, url); }")
code = once(code, '            ui.menu_button("Обновления RustLite", rustlite_update::menu);', """            ui.menu_button("Вкладки и поиск", |ui| tab_manager(ui, window, &mut library.tab_query));
            ui.menu_button("Сохранённый набор вкладок", |ui| {
                ui.label("Локальная копия адресов, без паролей и содержимого форм.");
                if ui.button("Сохранить открытые страницы (до 32)").clicked() {
                    let mut entries = Vec::new();
                    for (_, view) in window.webviews() {
                        if let Some(entry) = view.url().and_then(|url| LibraryEntry::new(&url, &view.page_title().unwrap_or_default())) {
                            if !entries.iter().any(|old: &LibraryEntry| old.url == entry.url) { entries.push(entry); }
                        }
                        if entries.len() >= 32 { break; }
                    }
                    library.error = BrowserLibrary::write("saved-tabs.tsv", &entries).err().map(|e| e.to_string());
                    if library.error.is_none() { library.saved_set = entries; }
                }
                library_menu(ui, window, &library.saved_set, "saved-tab-set");
                ui.menu_button("Открыть все", |ui| {
                    ui.label(format!("Будет открыто страниц: {}. Это увеличит расход памяти.", library.saved_set.len()));
                    if ui.button("Подтвердить").clicked() {
                        for entry in &library.saved_set {
                            if let Ok(url) = Url::parse(&entry.url) {
                                window.queue_user_interface_command(UserInterfaceCommand::OpenUrlInTab(url));
                            }
                        }
                        ui.close();
                    }
                });
            });
            ui.menu_button("Заметки", |ui| {
                ui.label("Локальные заметки · не синхронизируются");
                if ui.add(egui::TextEdit::multiline(&mut library.notes).desired_width(300.0).desired_rows(7).char_limit(65536)).changed() {
                    library.notes_status = "Есть несохранённые изменения".into();
                }
                if ui.button("Сохранить").clicked() { library.save_notes(); }
                ui.label(&library.notes_status);
            });
            ui.menu_button("Инструменты страницы", |ui| {
                if let Some(view) = window.active_webview() {
                    let zoom = view.page_zoom();
                    ui.horizontal(|ui| {
                        if ui.button("−").clicked() { view.set_page_zoom((zoom - 0.1).max(0.5)); }
                        if ui.button(format!("{}%", (zoom * 100.0).round() as i32)).on_hover_text("Сбросить масштаб").clicked() { view.set_page_zoom(1.0); }
                        if ui.button("+").clicked() { view.set_page_zoom((zoom + 0.1).min(3.0)); }
                    });
                    if view.url().is_some_and(|url| matches!(url.scheme(), "http" | "https")) &&
                        ui.button("Оформление для чтения: вкл./выкл.").clicked()
                    {
                        view.evaluate_javascript(READING_STYLE, |_| {});
                    }
                    if ui.button("Снимок видимой части страницы (PNG)").clicked() { capture_page(&view); }
                    if let Some(dir) = crate::prefs::default_storage_directory() {
                        ui.label(format!("Папка снимков: {}", dir.join("screenshots").display()));
                    }
                }
            });
            ui.menu_button("Внешний вид", |ui| {
                let mut animate = ui.style().animation_time > 0.0;
                if ui.checkbox(&mut animate, "Плавные переходы").changed() {
                    for theme in [egui::Theme::Light, egui::Theme::Dark] {
                        ui.ctx().style_mut_of(theme, |style| style.animation_time = if animate { 0.10 } else { 0.0 });
                    }
                    ui.ctx().request_repaint();
                }
            });
            ui.menu_button("Обновления RustLite", rustlite_update::menu);""")
# Replace the always-visible sleep control with a compact native tab context menu.
start = '            if !active && webview.url().is_some_and(|url| matches!(url.scheme(), "http" | "https")) {'
end = '            let close_button = tab_frame'
if code.count(start) != 1:
    raise RuntimeError("Unexpected tab sleep block")
a = code.index(start)
b = code.index(end, a)
code = code[:a] + """            let pinned = window.is_pinned(webview.id());
            if pinned { tab_frame.content_ui.label("●"); }
            tab.context_menu(|ui| {
                if ui.button(if pinned { "Открепить вкладку" } else { "Закрепить вкладку" }).clicked() {
                    window.toggle_pin(webview.id());
                    ui.close();
                }
                if let Some(url) = webview.url().filter(|url| matches!(url.scheme(), "http" | "https")) {
                    if ui.button("Дублировать вкладку").clicked() {
                        window.queue_user_interface_command(UserInterfaceCommand::OpenUrlInTab(url));
                        ui.close();
                    }
                    if !pinned && !active && ui.button("Выгрузить из памяти")
                        .on_hover_text("Страница будет загружена заново; несохранённые данные потеряются.").clicked()
                    {
                        window.queue_user_interface_command(UserInterfaceCommand::SleepWebView(webview.id()));
                        ui.close();
                    }
                }
            });

""" + code[b:]
code = once(code, '.add(egui::Button::new("×").fill(egui::Color32::TRANSPARENT));', '.add_enabled(!pinned, egui::Button::new("×").fill(egui::Color32::TRANSPARENT));')
code = once(code, "            if close_button.clicked() || close_button.middle_clicked() || tab.middle_clicked() {", "            if !pinned && (close_button.clicked() || close_button.middle_clicked() || tab.middle_clicked()) {")
code = once(code, "                style.animation_time = 0.14;", "                style.animation_time = 0.10;")
# Make tab transitions respect the UI motion preference, with no timer for disabled animation.
code = once(code, """        let progress = ui.ctx().animate_bool_with_time(
            egui::Id::new(("rustlite-tab-highlight", webview.id())),
            active || response.hovered(),
            0.14,
        );""", """        let animation_time = ui.style().animation_time;
        let highlighted = active || response.hovered();
        let progress = if animation_time > 0.0 {
            ui.ctx().animate_bool_with_time(
                egui::Id::new(("rustlite-tab-highlight", webview.id())),
                highlighted,
                animation_time,
            )
        } else if highlighted { 1.0 } else { 0.0 };""")
# Get the active ID once per frame, rather than cloning the active WebView for every tab.
code = once(code, "        favicon_texture: Option<egui::load::SizedTexture>,\n    ) {", "        favicon_texture: Option<egui::load::SizedTexture>,\n        active_id: Option<WebViewId>,\n    ) {")
code = once(code, "        let active = window.active_webview().map(|webview| webview.id()) == Some(webview.id());", "        let active = active_id == Some(webview.id());")
code = once(code, "                                    for (id, webview) in window.webviews().into_iter() {", "                                    let active_id = window.active_webview().map(|view| view.id());\n                                    for (id, webview) in window.webviews().into_iter() {")
code = once(code, "                                        Self::browser_tab(ui, window, webview, favicon);", "                                        Self::browser_tab(ui, window, webview, favicon, active_id);")
gui.write_text(code, encoding="utf-8")

headed = shell / "desktop" / "headed_window.rs"
code = headed.read_text(encoding="utf-8")
code = once(code, "            .shortcut(CMD_OR_CONTROL, 'T', || {", """            .shortcut(CMD_OR_CONTROL | Modifiers::SHIFT, 'T', || {
                window.queue_user_interface_command(UserInterfaceCommand::RestoreClosedTab);
            })
            .shortcut(CMD_OR_CONTROL, 'T', || {""")
headed.write_text(code, encoding="utf-8")
print("Native tab management, local notes, saved tab set, page tools and motion controls integrated.")
