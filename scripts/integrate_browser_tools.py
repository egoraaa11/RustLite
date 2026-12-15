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


# User-configurable browser appearance and local preferences.
project = pathlib.Path(__file__).resolve().parents[1]
(shell / "rustlite_personalization.rs").write_bytes((project / "src" / "rustlite_personalization.rs").read_bytes())
(shell / "rustlite_settings.rs").write_bytes((project / "src" / "rustlite_settings.rs").read_bytes())
lib = shell / "lib.rs"
code = lib.read_text(encoding="utf-8")
code = once(code, "mod prefs;\n", 'mod prefs;\n#[cfg(not(any(target_os = "android", target_env = "ohos")))]\nmod rustlite_personalization;\n')
lib.write_text(code, encoding="utf-8")

code = win.read_text(encoding="utf-8")
code = once(code, "                    let Some(url) = location_bar_input_to_url(\n                        &location.clone(),\n                        &state.servoshell_preferences.searchpage,\n", """                    let searchpage = &state.servoshell_preferences.searchpage;
                    #[cfg(not(any(target_os = "android", target_env = "ohos")))]
                    let searchpage = crate::rustlite_personalization::search_template(searchpage);
                    let Some(url) = location_bar_input_to_url(
                        &location,
                        searchpage,
""")
win.write_text(code, encoding="utf-8")

code = gui.read_text(encoding="utf-8")
code = once(code, "        context\n            .egui_winit\n            .init_accesskit", """        crate::rustlite_personalization::apply(&context.egui_ctx);
        context
            .egui_winit
            .init_accesskit""")
code = once(code, """            ui.menu_button("Внешний вид", |ui| {
                let mut animate = ui.style().animation_time > 0.0;
                if ui.checkbox(&mut animate, "Плавные переходы").changed() {
                    for theme in [egui::Theme::Light, egui::Theme::Dark] {
                        ui.ctx().style_mut_of(theme, |style| style.animation_time = if animate { 0.10 } else { 0.0 });
                    }
                    ui.ctx().request_repaint();
                }
            });""", '            ui.menu_button("Персонализация", crate::rustlite_personalization::menu);')
code = once(code, """            ui.menu_button("Сервисы Яндекса (веб)", |ui| {
                for (title, url) in YANDEX_SERVICES {
                    if ui.button(title).clicked() { open_service_tab(ui, window, url); }
                }
            });""", """            if crate::rustlite_personalization::show_services() {
                ui.menu_button("Сервисы Яндекса (веб)", |ui| {
                    for (title, url) in YANDEX_SERVICES {
                        if ui.button(title).clicked() { open_service_tab(ui, window, url); }
                    }
                });
            }""")
code = once(code, "    fn remember(&mut self, entry: LibraryEntry) {\n", "    fn remember(&mut self, entry: LibraryEntry) {\n        if !crate::rustlite_personalization::record_history() { return; }\n")
code = once(code, '.hint_text("Поиск Яндекса или адрес")', '.hint_text("Поиск или адрес")')
# Indicate insecure HTTP without pretending to provide a malware reputation service.
code = once(code, '                                    if ui.button("⌂").on_hover_text("Домой").clicked() {', """                                    if let Some(url) = window.active_webview().and_then(|view| view.url()) {
                                        if url.scheme() == "http" {
                                            ui.colored_label(egui::Color32::from_rgb(240, 150, 65), "HTTP")
                                                .on_hover_text("Незашифрованное соединение. Не вводите пароли или платёжные данные.");
                                        }
                                    }
                                    if ui.button("⌂").on_hover_text("Домой").clicked() {""")
# Local bookmark migration, only from the user's default Yandex profile on explicit request.
code = once(code, "    fn read_notes() -> String {", """    fn import_yandex_bookmarks(&mut self) -> Result<usize, Box<dyn std::error::Error>> {
        use std::io::Read;
        let base = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA not found")?;
        let source = std::path::PathBuf::from(base).join("Yandex").join("YandexBrowser")
            .join("User Data").join("Default").join("Bookmarks");
        let file = std::fs::File::open(source)?;
        let mut data = Vec::new();
        file.take(16 * 1024 * 1024 + 1).read_to_end(&mut data)?;
        if data.len() > 16 * 1024 * 1024 { return Err("Bookmark file too large".into()); }
        let tree: serde_json::Value = serde_json::from_slice(&data)?;
        let roots = tree.get("roots").and_then(|r| r.as_object()).ok_or("Missing roots")?;
        let mut stack: Vec<&serde_json::Value> = roots.values().collect();
        let mut merged = self.bookmarks.clone();
        let mut seen: HashSet<String> = merged.iter().map(|e| e.url.clone()).collect();
        let mut visited = 0;
        while let Some(node) = stack.pop() {
            visited += 1;
            if visited > 25000 || merged.len() >= BOOKMARK_LIMIT { break; }
            if node.get("type").and_then(|v| v.as_str()) == Some("url") {
                if let Some(entry) = node.get("url").and_then(|v| v.as_str()).and_then(|s| Url::parse(s).ok())
                    .and_then(|url| LibraryEntry::new(&url, node.get("name").and_then(|v| v.as_str()).unwrap_or_default()))
                {
                    if seen.insert(entry.url.clone()) { merged.push(entry); }
                }
            }
            if let Some(children) = node.get("children").and_then(|v| v.as_array()) { stack.extend(children.iter()); }
        }
        let added = merged.len() - self.bookmarks.len();
        Self::write("bookmarks.tsv", &merged)?;
        self.bookmarks = merged;
        Ok(added)
    }

    fn export_bookmarks(&self) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
        use std::io::Write;
        fn escape(text: &str) -> String {
            text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
        }
        let path = Self::path("bookmarks-export.html").ok_or("No profile directory")?;
        std::fs::create_dir_all(path.parent().ok_or("No library folder")?)?;
        let tmp = path.with_extension("tmp");
        let mut file = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        writeln!(file, "<!DOCTYPE NETSCAPE-Bookmark-file-1>\\n<META HTTP-EQUIV=\\"Content-Type\\" CONTENT=\\"text/html; charset=UTF-8\\">\\n<TITLE>RustLite Bookmarks</TITLE>\\n<H1>Bookmarks</H1>\\n<DL><p>")?;
        for entry in &self.bookmarks {
            writeln!(file, "<DT><A HREF=\\"{}\\">{}</A>", escape(&entry.url), escape(&entry.title))?;
        }
        writeln!(file, "</DL><p>")?;
        file.flush()?;
        drop(file);
        std::fs::rename(tmp, &path)?;
        Ok(path)
    }

    fn read_notes() -> String {""")
code = once(code, '            ui.menu_button("Закладки", |ui| library_menu(ui, window, &library.bookmarks, "bookmarks"));', """            ui.menu_button("Закладки", |ui| {
                library_menu(ui, window, &library.bookmarks, "bookmarks");
                ui.separator();
                ui.menu_button("Импорт из Яндекс Браузера", |ui| {
                    ui.label("Только закладки из локального профиля Default. Пароли, cookies и история не читаются.");
                    if ui.button("Импортировать и объединить").clicked() {
                        library.notes_status = match library.import_yandex_bookmarks() {
                            Ok(count) => format!("Добавлено закладок: {count}"),
                            Err(error) => format!("Импорт: {error}"),
                        };
                    }
                });
                if ui.button("Экспорт закладок в HTML").clicked() {
                    library.notes_status = match library.export_bookmarks() {
                        Ok(path) => format!("Экспорт: {}", path.display()),
                        Err(error) => format!("Экспорт: {error}"),
                    };
                }
                ui.label(&library.notes_status);
            });""")
gui.write_text(code, encoding="utf-8")
# The web start page uses the Yandex search form. Native search provider selection applies to the address bar.
page = root / "resources" / "resource_protocol" / "newtab.html"
html = page.read_text(encoding="utf-8")
html = html.replace("Для выгрузки фоновой страницы нажмите «Сон» на её вкладке.", "Для выгрузки фоновой страницы откройте контекстное меню вкладки.")
page.write_text(html, encoding="utf-8")
print("Local personalization, bookmark migration and HTTP connection indicator integrated.")


# Personal quick links on the internal start page, never on a normal web origin.
code = gui.read_text(encoding="utf-8")
code = once(code, "    last_library_url: Option<String>,\n", "    last_library_url: Option<String>,\n    last_personalized_newtab: Option<(WebViewId, u64)>,\n")
code = once(code, "            last_library_url: None,\n", "            last_library_url: None,\n            last_personalized_newtab: None,\n")
code = once(code, "    pub(crate) fn update_webview_data(&mut self, window: &ServoShellWindow) -> bool {\n", """    pub(crate) fn update_webview_data(&mut self, window: &ServoShellWindow) -> bool {
        if let Some(view) = window.active_webview() {
            if view.url().is_some_and(|url| url.as_str() == "servo:newtab") &&
                view.load_status() == LoadStatus::Complete
            {
                let stamp = (view.id(), crate::rustlite_personalization::revision());
                if self.last_personalized_newtab != Some(stamp) {
                    self.last_personalized_newtab = Some(stamp);
                    personalize_newtab(&view);
                }
            } else {
                self.last_personalized_newtab = None;
            }
        } else {
            self.last_personalized_newtab = None;
        }
""")
code = once(code, "fn current_library_entry(window: &ServoShellWindow) -> Option<LibraryEntry> {", """fn personalize_newtab(view: &WebView) {
    let (action, name, provider) = crate::rustlite_personalization::start_page_search();
    let data = BROWSER_LIBRARY.with(|cell| {
        let library = cell.borrow();
        let tiles: Vec<_> = library.tiles.iter().map(|entry| {
            serde_json::json!({"url": entry.url, "title": entry.title})
        }).collect();
        serde_json::json!({"tiles": tiles, "action": action, "name": name, "provider": provider,
            "services": crate::rustlite_personalization::show_services(),
            "appearance": crate::rustlite_personalization::newtab_appearance()})
    });
    let template = r#"(() => {
        if (location.href !== 'servo:newtab') return;
        const settings = __RUSTLITE_DATA__;
        const appearance = settings.appearance;
        const root = document.documentElement;
        root.dataset.rlTheme = appearance.theme;
        root.dataset.rlBackdrop = appearance.backdrop;
        root.dataset.rlCompact = String(appearance.compact);
        root.dataset.rlMotion = String(appearance.motion);
        root.style.setProperty('--rl-accent-dark', appearance.accentDark);
        root.style.setProperty('--rl-accent-light', appearance.accentLight);
        root.style.setProperty('--rl-radius', appearance.radius + 'px');
        const form = document.querySelector('main form');
        if (form) {
            form.action = settings.action;
            const input = form.querySelector('input');
            if (input) {
                input.name = settings.name;
                input.placeholder = 'Поиск: ' + settings.provider;
            }
        }
        const tagline = document.getElementById('rustlite-tagline');
        if (tagline) tagline.textContent = 'Лёгкий браузер на Servo · поиск: ' + settings.provider;
        const services = document.getElementById('rustlite-services');
        if (services) services.hidden = !settings.services;
        const grid = document.getElementById('rustlite-personal-tiles');
        const section = document.getElementById('rustlite-personal-section');
        if (!grid || !section) return;
        grid.replaceChildren();
        for (const tile of settings.tiles) {
            try {
                const url = new URL(tile.url);
                if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) continue;
                const link = document.createElement('a');
                link.href = url.href;
                const icon = document.createElement('span');
                icon.className = 'tile-icon';
                icon.setAttribute('aria-hidden', 'true');
                icon.textContent = (url.hostname[0] || '•').toUpperCase();
                const title = document.createElement('span');
                title.textContent = tile.title || url.hostname;
                link.append(icon, title);
                grid.append(link);
            } catch (_) {}
        }
        section.hidden = grid.children.length === 0;
    })()"#;
    let script = template.replace("__RUSTLITE_DATA__", &data.to_string());
    view.evaluate_javascript(&script, |_| {});
}

fn current_library_entry(window: &ServoShellWindow) -> Option<LibraryEntry> {""")
gui.write_text(code, encoding="utf-8")
html = page.read_text(encoding="utf-8")
html = once(html, "<p>Лёгкий браузер на Servo · поиск Яндекса</p>", '<p id="rustlite-tagline">Лёгкий браузер на Servo · поиск Яндекса</p>')
html = once(html, '<nav aria-label="Сервисы Яндекса">', '''<section id="rustlite-personal-section" hidden>
      <h2>Моё Табло</h2>
      <nav id="rustlite-personal-tiles" aria-label="Мои сайты"></nav>
    </section>
    <nav id="rustlite-services" aria-label="Сервисы Яндекса">''')
page.write_text(html, encoding="utf-8")
css = page.with_name("newtab.css")
with css.open("a", encoding="utf-8") as file:
    file.write("\n[hidden] { display: none !important; }\n#rustlite-personal-section { margin: 0 0 24px; }\n#rustlite-personal-section h2 { font-size: 15px; text-align: left; color: var(--muted); font-weight: 600; margin: 0 0 10px; }\n#rustlite-personal-tiles a span:last-child { overflow-wrap: anywhere; }\n")
print("Personalized start page shows saved tiles and selected search provider on internal origin.")


# Native, manual Windows Credential Manager vault. No password collection from pages.
password_source = project / "src" / "rustlite_passwords.rs"
(gui.parent / password_source.name).write_bytes(password_source.read_bytes())
password_csv = project / "src" / "rustlite_password_csv.rs"
(gui.parent / password_csv.name).write_bytes(password_csv.read_bytes())
cargo = shell / "Cargo.toml"
code = cargo.read_text(encoding="utf-8")
code = once(code, 'features = ["Win32_Graphics_Gdi", "Win32_System_Console"]', 'features = ["Win32_Graphics_Gdi", "Win32_System_Console", "Win32_Security_Credentials"]')
cargo.write_text(code, encoding="utf-8")
code = gui.read_text(encoding="utf-8")
code = once(code, '            ui.menu_button("Персонализация", crate::rustlite_personalization::menu);', """            ui.menu_button("Пароли и безопасность", |ui| {
                ui.label("Ручное локальное хранилище паролей, только HTTPS.");
                if let Some(url) = window.active_webview().and_then(|view| view.url()) {
                    if ui.add_enabled(rustlite_passwords::available(&url), egui::Button::new("Пароли текущего сайта")).clicked() {
                        rustlite_passwords::open(&url);
                        ui.close();
                    }
                }
                ui.separator();
                ui.menu_button("Импорт паролей из Яндекса (CSV)", rustlite_passwords::import_menu);
                ui.small("Это не Нейропротект: проверка репутации сайтов пока не реализована.");
            });
            ui.menu_button("Персонализация", crate::rustlite_personalization::menu);""")
code = once(code, "            window.repaint_webviews();", """            let active_url = window.active_webview().and_then(|view| view.url());
            rustlite_passwords::show(ctx, active_url.as_ref());
            window.repaint_webviews();""")
code += '\n#[path = "rustlite_passwords.rs"]\nmod rustlite_passwords;\n'
gui.write_text(code, encoding="utf-8")
print("Native site-scoped password vault integrated.")


# Opt-in HTTPS navigation protection, using Servo's actual navigation delegate.
code = app.read_text(encoding="utf-8")
code = once(code, "    fn request_permission(&self, webview: WebView, permission_request: PermissionRequest) {", """    fn request_navigation(&self, _webview: WebView, request: servo::NavigationRequest) {
        #[cfg(not(any(target_os = "android", target_env = "ohos")))]
        if crate::rustlite_personalization::https_only() && request.url.scheme() == "http" {
            request.deny();
            return;
        }
        request.allow();
    }

    fn request_permission(&self, webview: WebView, permission_request: PermissionRequest) {""")
app.write_text(code, encoding="utf-8")
code = gui.read_text(encoding="utf-8")
code = once(code, '                ui.label("Ручное локальное хранилище паролей, только HTTPS.");', '''                ui.label("Ручное локальное хранилище паролей, только HTTPS.");
                if crate::rustlite_personalization::https_only() {
                    ui.label("HTTPS-only включён");
                } else {
                    ui.label("HTTPS-only выключен — настройте в разделе «Персонализация».");
                }''')
# Explicit hand-off to Yandex Translate. Never send browsing URLs automatically.
code = once(code, '            ui.menu_button("Инструменты страницы", |ui| {', '''            ui.menu_button("Переводчик", |ui| {
                ui.label("Веб-версия Яндекс Переводчика: сайты, текст, изображения и документы.");
                ui.small("Это не встроенный перевод. Ссылку или текст вы передаёте Яндексу самостоятельно.");
                if let Some(url) = window.active_webview().and_then(|view| view.url()) {
                    if matches!(url.scheme(), "http" | "https") &&
                        url.username().is_empty() && url.password().is_none() &&
                        ui.button("Скопировать адрес без параметров и открыть переводчик").clicked()
                    {
                        let mut sanitized = url;
                        sanitized.set_query(None);
                        sanitized.set_fragment(None);
                        ui.ctx().copy_text(sanitized.to_string());
                        open_service_tab(ui, window, "https://translate.yandex.ru/");
                    }
                }
                if ui.button("Открыть Яндекс Переводчик").clicked() {
                    open_service_tab(ui, window, "https://translate.yandex.ru/");
                }
            });
            ui.menu_button("Инструменты страницы", |ui| {''')
gui.write_text(code, encoding="utf-8")
print("HTTPS-only navigation and explicit translation handoff integrated.")


# Read selected text locally, with no external text upload or persistent service.
speech_source = project / "src" / "rustlite_speech.rs"
(gui.parent / speech_source.name).write_bytes(speech_source.read_bytes())
code = gui.read_text(encoding="utf-8")
code = once(code, '                    if ui.button("Снимок видимой части страницы (PNG)").clicked() { capture_page(&view); }', '''                    #[cfg(windows)]
                    {
                        ui.separator();
                        ui.small("Чтение вслух локальным голосом Windows (не перевод и не озвучка видео).");
                        if view.url().is_some_and(|url| matches!(url.scheme(), "http" | "https")) &&
                            ui.button("Прочитать выделенный текст").clicked()
                        {
                            view.evaluate_javascript(
                                "(() => {const e=document.activeElement;if(e&&(e.matches('input,textarea')||e.isContentEditable))return '';return String(window.getSelection()||'').slice(0,2000);})()",
                                |result| {
                                    if let Ok(servo::JSValue::String(text)) = result {
                                        rustlite_speech::speak(text);
                                    }
                                },
                            );
                        }
                        if ui.button("Остановить чтение").clicked() { rustlite_speech::stop(); }
                    }
                    if ui.button("Снимок видимой части страницы (PNG)").clicked() { capture_page(&view); }''')
code += '\n#[path = "rustlite_speech.rs"]\nmod rustlite_speech;\n'
gui.write_text(code, encoding="utf-8")
print("Local selected-text speech integrated.")


# Opt-in video translation: bounded HTML5 subtitle extraction/SRT import, native cloud
# request, timestamped overlay, and optional Windows Russian voice while active.
for name in ("rustlite_video_translate.rs", "rustlite_video_cues.rs"):
    (gui.parent / name).write_bytes((project / "src" / name).read_bytes())
code = gui.read_text(encoding="utf-8")
code = once(code, '            ui.menu_button("Инструменты страницы", |ui| {', '''            ui.menu_button("Перевод видео", |ui| {
                let view = window.active_webview();
                rustlite_video_translate::menu(ui, view.as_ref());
            });
            ui.menu_button("Инструменты страницы", |ui| {''')
code = once(code, "            rustlite_passwords::show(ctx, active_url.as_ref());", """            rustlite_passwords::show(ctx, active_url.as_ref());
            rustlite_video_translate::tick(ctx, window.active_webview().as_ref());""")
code += '\n#[path = "rustlite_video_translate.rs"]\nmod rustlite_video_translate;\n'
gui.write_text(code, encoding="utf-8")
print("Opt-in video subtitle translation and local Russian voice integrated.")

# Unified adaptive chrome and start-page styling. No external fonts or wallpaper requests.
code = gui.read_text(encoding="utf-8")
code = once(code, "egui::Frame::NONE.corner_radius(9).begin(ui)", "egui::Frame::NONE.corner_radius(crate::rustlite_personalization::radius()).begin(ui)")
gui.write_text(code, encoding="utf-8")
with css.open("a", encoding="utf-8") as file:
    file.write("""
:root {
  color-scheme: dark; --bg:#111318; --card:#1d2028; --hover:#282c37;
  --text:#edf1f9; --muted:#a9b3c5; --line:#353a46;
  --accent:var(--rl-accent-dark,#8bb7ff); --accent-text:#111318;
  --glow:#283951; --rl-radius:14px;
}
@media (prefers-color-scheme: light) {
  :root:not([data-rl-theme="dark"]) {
    color-scheme:light; --bg:#eff2f8; --card:#fff; --hover:#e5eaf4;
    --text:#1c2433; --muted:#515d73; --line:#d0d7e4;
    --accent:var(--rl-accent-light,#1c54b1); --accent-text:#fff; --glow:#dce7fa;
  }
}
:root[data-rl-theme="light"] {
  color-scheme:light; --bg:#eff2f8; --card:#fff; --hover:#e5eaf4;
  --text:#1c2433; --muted:#515d73; --line:#d0d7e4;
  --accent:var(--rl-accent-light,#1c54b1); --accent-text:#fff; --glow:#dce7fa;
}
body { align-items:flex-start; padding: clamp(32px,9vh,100px) 24px 36px;
  background:radial-gradient(ellipse at 50% 0%,var(--glow),var(--bg) 67%); }
:root[data-rl-backdrop="solid"] body { background:var(--bg); }
:root[data-rl-backdrop="dots"] body {
  background:radial-gradient(var(--line) 1px, transparent 1px) 0 0 / 22px 22px, var(--bg);
}
main { max-width:860px; }
.mark { width:76px;height:76px;line-height:74px;font-size:43px;
  border-radius:calc(var(--rl-radius) + 10px);box-shadow:0 12px 40px rgba(0,0,0,.10); }
h1 { font-size:clamp(34px,6vw,54px);letter-spacing:-2px; }
form { margin:30px auto 34px;max-width:680px;padding:8px;
  border-radius:calc(var(--rl-radius) + 8px);box-shadow:0 14px 40px rgba(0,0,0,.08); }
input { font-size:17px;padding:14px 16px; }
button { border-radius:var(--rl-radius); }
nav { grid-template-columns:repeat(auto-fit,minmax(145px,1fr));gap:12px; }
nav a { min-height:104px; border-radius:var(--rl-radius);align-items:center;text-align:center;
  justify-content:center;gap:8px; padding:14px 10px;overflow-wrap:anywhere; }
.tile-icon { width:38px;height:38px;border-radius:calc(var(--rl-radius) * .75); }
.note { margin-top:28px; }
:root[data-rl-compact="true"] nav a { min-height:70px;padding:8px;gap:4px; }
:root[data-rl-compact="true"] .tile-icon { width:28px;height:28px; }
:root[data-rl-compact="true"] form { margin:18px auto 20px; }
:root[data-rl-motion="false"] *, :root[data-rl-motion="false"] *::before,
:root[data-rl-motion="false"] *::after { transition:none!important; transform:none!important; }
@media (max-width:520px) {
  body { padding:30px 16px; }
  nav { grid-template-columns:repeat(2,minmax(0,1fr));gap:8px; }
  input { font-size:14px;padding:10px 6px; }
  button { padding:10px 12px; }
}
""")
print("Adaptive start page and shared chrome customization integrated.")

# Persist the user's opt-in advertising filter between browser launches.
code = gui.read_text(encoding="utf-8")
code = once(code, "rustlite_filter::set_enabled(filter_enabled);", "crate::rustlite_personalization::set_ad_filter(filter_enabled);")
code = once(code, 'ui.label("Локальный фильтр, не антивирус. Может нарушать работу сайтов.");', 'ui.label("Настройка сохраняется. Блокируются известные сторонние рекламные домены. Не антивирус; может нарушать работу сайтов.");')
gui.write_text(code, encoding="utf-8")
