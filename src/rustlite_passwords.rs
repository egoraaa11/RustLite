// SPDX-License-Identifier: MPL-2.0
//! Manual, site-scoped passwords using the current user's Windows Credential Manager.
//! Explicit CSV migration only; no external browser database access, telemetry, or automatic fill.
#[cfg(windows)]
#[path = "rustlite_password_csv.rs"]
mod csv;
use url::Url;

fn key(url: &Url, account: &str) -> Option<String> {
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty()
        || url.password().is_some() || account.is_empty() || account.len() > 256 {
        return None;
    }
    use std::fmt::Write;
    let mut name = format!("RustLite.Password/{}:", url.origin().ascii_serialization());
    for byte in account.as_bytes() { write!(&mut name, "{byte:02x}").ok()?; }
    Some(name)
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{cell::RefCell, io, ptr};
    use windows_sys::Win32::Security::Credentials::{
        CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
        CredWriteW, CredReadW, CredDeleteW, CredFree,
    };

    fn wipe(bytes: &mut [u8]) {
        for byte in bytes { unsafe { ptr::write_volatile(byte, 0) }; }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
    fn clear(text: &mut String) {
        // Zero bytes are valid UTF-8. Best-effort clearing of the owned buffer.
        unsafe { wipe(text.as_bytes_mut()); }
        text.clear();
    }
    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
    fn save(name: &str, password: &str) -> io::Result<()> {
        if password.is_empty() || password.len() > 1024 {
            return Err(io::Error::other("Password length must be 1–1024 bytes"));
        }
        let mut target = wide(name);
        let mut owner = wide("RustLite");
        let mut bytes = password.as_bytes().to_vec();
        // All pointers refer to owned buffers that remain valid during this synchronous call.
        let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
        credential.Type = CRED_TYPE_GENERIC;
        credential.TargetName = target.as_mut_ptr();
        credential.UserName = owner.as_mut_ptr();
        credential.CredentialBlob = bytes.as_mut_ptr();
        credential.CredentialBlobSize = bytes.len() as u32;
        credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
        let result = unsafe { CredWriteW(&credential, 0) };
        let error = if result == 0 { Some(io::Error::last_os_error()) } else { None };
        wipe(&mut bytes);
        error.map_or(Ok(()), Err)
    }
    struct Credential(*mut CREDENTIALW);
    impl Drop for Credential {
        fn drop(&mut self) {
            unsafe {
                if !self.0.is_null() {
                    let cred = &mut *self.0;
                    if !cred.CredentialBlob.is_null() && cred.CredentialBlobSize <= 2560 {
                        wipe(std::slice::from_raw_parts_mut(cred.CredentialBlob, cred.CredentialBlobSize as usize));
                    }
                    CredFree(self.0.cast());
                }
            }
        }
    }
    fn read(name: &str) -> io::Result<String> {
        let target = wide(name);
        let mut result = ptr::null_mut();
        if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut result) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = Credential(result);
        if result.0.is_null() { return Err(io::Error::other("Empty credential")); }
        let cred = unsafe { &*result.0 };
        if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 || cred.CredentialBlobSize > 1024 {
            return Err(io::Error::other("Invalid credential size"));
        }
        let data = unsafe { std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize) };
        let text = std::str::from_utf8(data).map_err(|_| io::Error::other("Invalid credential format"))?;
        Ok(text.to_owned())
    }
    fn delete(name: &str) -> io::Result<()> {
        let target = wide(name);
        if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            Err(io::Error::last_os_error())
        } else { Ok(()) }
    }

    #[derive(Default)]
    struct ImportReport { imported: usize, existing: usize, skipped: usize, failed: usize }

    fn exists(name: &str) -> io::Result<bool> {
        let target = wide(name);
        let mut result = ptr::null_mut();
        if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut result) } != 0 {
            drop(Credential(result));
            Ok(true)
        } else {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(1168) { Ok(false) } else { Err(error) }
        }
    }

    fn import_file(path: std::path::PathBuf) -> Result<ImportReport, &'static str> {
        use std::io::Read;
        // Only the file selected through the native picker is opened, read-only.
        let file = std::fs::File::open(path).map_err(|_| "Не удалось открыть выбранный файл.")?;
        if !file.metadata().map_err(|_| "Не удалось проверить файл.")?.is_file() {
            return Err("Выберите обычный файл CSV.");
        }
        let mut bytes = Vec::new();
        let result = file.take((csv::MAX_BYTES + 1) as u64).read_to_end(&mut bytes);
        if result.is_err() || bytes.len() > csv::MAX_BYTES {
            csv::wipe(&mut bytes);
            return Err("Ошибка чтения или файл больше 8 МБ.");
        }
        let text = match String::from_utf8(bytes) {
            Ok(text) => csv::SecretText(text),
            Err(error) => {
                let mut bytes = error.into_bytes();
                csv::wipe(&mut bytes);
                return Err("Нужен экспорт CSV в UTF-8.");
            }
        };
        let export = csv::Export::parse(&text.0).map_err(|_| "Некорректный CSV: нужны колонки адреса, логина и пароля.")?;
        drop(text);
        let mut report = ImportReport::default();
        for row in export.records() {
            let Some((address, account, password)) = row else { report.skipped += 1; continue; };
            let Some(name) = Url::parse(address.trim()).ok().and_then(|url| key(&url, account))
                else { report.skipped += 1; continue; };
            if password.is_empty() || password.len() > 1024 || password.contains('\0') {
                report.skipped += 1;
                continue;
            }
            match exists(&name) {
                Ok(true) => report.existing += 1,
                Ok(false) => match save(&name, password) {
                    Ok(()) => report.imported += 1,
                    Err(_) => report.failed += 1,
                },
                Err(_) => report.failed += 1,
            }
        }
        Ok(report)
    }

    #[derive(Default)]
    struct ImportDialog {
        confirm: bool,
        status: String,
        running: Option<std::sync::mpsc::Receiver<Result<ImportReport, &'static str>>>,
    }
    thread_local! { static IMPORT: RefCell<ImportDialog> = RefCell::new(ImportDialog::default()); }
    pub(super) fn import_busy() -> bool {
        IMPORT.with(|cell| cell.borrow().running.is_some())
    }
    pub(super) fn import_menu(ui: &mut egui::Ui) {
        IMPORT.with(|cell| {
            let mut state = cell.borrow_mut();
            if let Some(rx) = &state.running {
                match rx.try_recv() {
                    Ok(result) => {
                        state.running = None;
                        state.status = match result {
                            Ok(r) => format!("Добавлено: {} · уже было: {} · пропущено: {} · ошибки: {}.",
                                r.imported, r.existing, r.skipped, r.failed),
                            Err(e) => e.to_owned(),
                        };
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        state.running = None;
                        state.status = "Импорт прерван.".into();
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
                    }
                }
            }
            ui.label("Импорт из Яндекс Браузера");
            ui.small("В Яндексе: Пароли и данные → Экспортировать пароли → В текстовый файл (CSV).");
            ui.small("Выберите свой экспорт. Пароли сохраняются локально в Windows; существующие записи не заменяются.");
            ui.small("Только HTTPS. Пустые логины, неподдерживаемые записи и ZIP пропускаются. После проверки удалите незашифрованный CSV самостоятельно.");
            if state.running.is_some() {
                ui.spinner();
                ui.label("Импорт выполняется…");
                return;
            }
            if !state.status.is_empty() { ui.label(&state.status); }
            ui.checkbox(&mut state.confirm, "Это мой файл экспорта; я разрешаю импорт");
            if ui.add_enabled(state.confirm, egui::Button::new("Выбрать CSV и импортировать")).clicked() {
                state.confirm = false;
                if let Some(path) = rfd::FileDialog::new().add_filter("Экспорт паролей CSV", &["csv"]).pick_file() {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let ctx = ui.ctx().clone();
                    match std::thread::Builder::new().name("rustlite-password-import".into()).spawn(move || {
                        let _ = tx.send(import_file(path));
                        ctx.request_repaint();
                    }) {
                        Ok(_) => { state.running = Some(rx); state.status.clear(); },
                        Err(_) => { state.status = "Не удалось начать импорт.".into(); },
                    }
                }
            }
        });
    }

    struct Dialog { site: Url, account: String, password: String, status: String, confirm: bool }
    impl Drop for Dialog { fn drop(&mut self) { clear(&mut self.password); } }
    thread_local! { static DIALOG: RefCell<Option<Dialog>> = const { RefCell::new(None) }; }

    pub(super) fn open(url: &Url) {
        if import_busy() || key(url, "check").is_none() { return; }
        DIALOG.with(|d| *d.borrow_mut() = Some(Dialog {
            site: url.clone(), account: String::new(), password: String::new(),
            status: String::new(), confirm: false,
        }));
    }

    pub(super) fn show(ctx: &egui::Context, active: Option<&Url>) {
        DIALOG.with(|cell| {
            let mut slot = cell.borrow_mut();
            if import_busy() { *slot = None; return; }
            let Some(dialog) = slot.as_mut() else { return; };
            if active.is_none_or(|url| key(url, "check") != key(&dialog.site, "check"))
                || !ctx.input(|i| i.focused)
            {
                *slot = None;
                return;
            }
            let mut open = true;
            egui::Window::new("Пароли RustLite")
                .id(egui::Id::new("rustlite-password-vault"))
                .open(&mut open).collapsible(false).resizable(false)
                .default_width(380.0).show(ctx, |ui| {
                    ui.label(format!("Сайт: {}", dialog.site.origin().ascii_serialization()));
                    ui.small("Хранилище Windows, только текущий пользователь. Не синхронизируется. Не импортирует чужие пароли.");
                    ui.label("Логин (точное написание)");
                    if ui.add(egui::TextEdit::singleline(&mut dialog.account).char_limit(256)).changed() {
                        clear(&mut dialog.password);
                        dialog.confirm = false;
                    }
                    ui.label("Новый пароль");
                    ui.add(egui::TextEdit::singleline(&mut dialog.password).password(true).char_limit(1024));
                    let name = key(&dialog.site, &dialog.account);
                    if let Some(name) = name {
                        if ui.add_enabled(!dialog.password.is_empty(), egui::Button::new("Сохранить / заменить")).clicked() {
                            dialog.status = match save(&name, &dialog.password) {
                                Ok(()) => "Сохранено в диспетчере учётных данных Windows.".into(),
                                Err(e) => format!("Ошибка Windows: {e}"),
                            };
                            clear(&mut dialog.password);
                        }
                        if ui.button("Скопировать сохранённый пароль").clicked() {
                            clear(&mut dialog.password);
                            dialog.status = match read(&name) {
                                Ok(secret) => {
                                    ui.ctx().copy_text(secret);
                                    "Скопировано. Очистите буфер обмена после использования.".into()
                                },
                                Err(e) => format!("Ошибка Windows: {e}"),
                            };
                        }
                        if ui.button("Удалить сохранённый пароль…").clicked() { dialog.confirm = true; }
                        if dialog.confirm {
                            ui.horizontal(|ui| {
                                if ui.button("Подтвердить удаление").clicked() {
                                    dialog.status = match delete(&name) {
                                        Ok(()) => "Удалено.".into(),
                                        Err(e) => format!("Ошибка Windows: {e}"),
                                    };
                                    dialog.confirm = false;
                                }
                                if ui.button("Отмена").clicked() { dialog.confirm = false; }
                            });
                        }
                    }
                    ui.small(&dialog.status);
                    ui.small("Буфер обмена доступен другим приложениям Windows. Автозаполнение отключено.");
                });
            if !open { *slot = None; }
        });
    }
}
pub(crate) fn import_menu(ui: &mut egui::Ui) {
    #[cfg(windows)] platform::import_menu(ui);
    #[cfg(not(windows))] ui.label("Импорт доступен в Windows.");
}
pub(crate) fn available(url: &Url) -> bool { cfg!(windows) && key(url, "check").is_some() }
pub(crate) fn open(url: &Url) {
    #[cfg(windows)] platform::open(url);
    #[cfg(not(windows))] let _ = url;
}
pub(crate) fn show(ctx: &egui::Context, active: Option<&Url>) {
    #[cfg(windows)] platform::show(ctx, active);
    #[cfg(not(windows))] let _ = (ctx, active);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn exact_origin_and_account() {
        let a = Url::parse("https://example.org/a?token=secret").unwrap();
        let b = Url::parse("https://example.org/b").unwrap();
        assert_eq!(key(&a, "Alice"), key(&b, "Alice"));
        assert_ne!(key(&a, "Alice"), key(&b, "alice"));
        assert!(!key(&a, "Alice").unwrap().contains("secret"));
        assert_ne!(key(&a, "Alice"), key(&Url::parse("https://example.org:8443/").unwrap(), "Alice"));
        assert_ne!(key(&a, "Alice"), key(&Url::parse("https://sub.example.org/").unwrap(), "Alice"));
    }
    #[test] fn reject_insecure_and_internal() {
        for url in ["http://example.org", "file:///test", "servo:newtab", "https://alice:pw@example.org"] {
            assert!(key(&Url::parse(url).unwrap(), "user").is_none());
        }
        assert!(key(&Url::parse("https://example.org").unwrap(), "").is_none());
    }
}
