// SPDX-License-Identifier: MPL-2.0
pub(crate) const VERSION: &str = "0.3.0";

#[cfg(target_os = "windows")]
mod windows {
    use std::{path::PathBuf, process::Command, sync::atomic::{AtomicBool, Ordering}};
    use std::os::windows::process::CommandExt;

    static RUNNING: AtomicBool = AtomicBool::new(false);
    static STARTED: AtomicBool = AtomicBool::new(false);
    const SCRIPT: &str = include_str!("rustlite_update.ps1");

    pub(super) fn root() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("RustLite").join("Updates"))
    }

    pub(super) fn start_once() {
        if !STARTED.swap(true, Ordering::AcqRel) { check(false); }
    }

    pub(super) fn check(force: bool) {
        if RUNNING.swap(true, Ordering::AcqRel) { return; }
        let result = std::thread::Builder::new().name("rustlite-update".into()).spawn(move || {
            struct Reset;
            impl Drop for Reset { fn drop(&mut self) { RUNNING.store(false, Ordering::Release); } }
            let _reset = Reset;
            let Some(system_root) = std::env::var_os("SystemRoot") else { return; };
            let executable = PathBuf::from(system_root).join("System32")
                .join("WindowsPowerShell").join("v1.0").join("powershell.exe");
            // No administrator privileges, policy bypass, or execution of downloaded installers.
            let _ = Command::new(executable)
                .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", SCRIPT])
                .env("RUSTLITE_CURRENT_VERSION", super::VERSION)
                .env("RUSTLITE_FORCE_CHECK", if force { "1" } else { "0" })
                .creation_flags(0x08000000) // CREATE_NO_WINDOW
                .status();
        });
        if result.is_err() { RUNNING.store(false, Ordering::Release); }
    }

    pub(super) fn menu(ui: &mut egui::Ui) {
        ui.label(format!("RustLite {}", super::VERSION));
        ui.label("Проверка при запуске; не чаще одного раза за 6 часов.");
        if let Some(root) = root() {
            if let Ok(status) = std::fs::read_to_string(root.join("status.txt")) {
                ui.label(status);
            }
            if ui.button("Проверить сейчас").clicked() { check(true); }
            if ui.button("Открыть папку обновлений").clicked() {
                if std::fs::create_dir_all(&root).is_ok() {
                    if let Some(system_root) = std::env::var_os("SystemRoot") {
                        let _ = Command::new(PathBuf::from(system_root).join("explorer.exe"))
                            .arg(root).spawn();
                    }
                }
            }
        }
        ui.label("Установщики не запускаются автоматически.");
    }
}

pub(crate) fn start_once() {
    #[cfg(target_os = "windows")]
    windows::start_once();
}

pub(crate) fn menu(ui: &mut egui::Ui) {
    #[cfg(target_os = "windows")]
    windows::menu(ui);
    #[cfg(not(target_os = "windows"))]
    ui.label(format!("RustLite {VERSION}: автообновления доступны в Windows."));
}
