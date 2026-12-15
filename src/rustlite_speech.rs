// SPDX-License-Identifier: MPL-2.0
//! User-triggered speech synthesis via the locally installed Windows voices.
#[cfg(windows)]
mod platform {
    use std::{io::Write, path::PathBuf, process::{Child, Command, Stdio}, sync::Mutex};
    use std::os::windows::process::CommandExt;

    static CHILD: Mutex<Option<Child>> = Mutex::new(None);
    const SCRIPT: &str = "$ErrorActionPreference='Stop'; [Console]::InputEncoding=[Text.UTF8Encoding]::new($false); Add-Type -AssemblyName System.Speech; $s=[System.Speech.Synthesis.SpeechSynthesizer]::new(); try { $s.Speak([Console]::In.ReadToEnd()) } finally { $s.Dispose() }";

    pub(super) fn stop() {
        if let Ok(mut active) = CHILD.lock() {
            if let Some(mut child) = active.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    pub(super) fn speak(text: String) {
        if text.trim().is_empty() || text.len() > 8192 { return; }
        stop();
        let Some(root) = std::env::var_os("SystemRoot") else { return; };
        let executable = PathBuf::from(root).join("System32")
            .join("WindowsPowerShell").join("v1.0").join("powershell.exe");
        let Ok(mut child) = Command::new(executable)
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", SCRIPT])
            .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
            .creation_flags(0x08000000).spawn()
        else { return; };
        let Some(mut input) = child.stdin.take() else {
            let _ = child.kill(); let _ = child.wait(); return;
        };
        // Input is data, never interpolated into the command or interpreted as SSML.
        // Transfer off the GUI thread to avoid blocking on the pipe.
        if let Ok(mut active) = CHILD.lock() {
            *active = Some(child);
        } else {
            let _ = child.kill(); let _ = child.wait(); return;
        }
        let _ = std::thread::Builder::new().name("rustlite-speech-input".into()).spawn(move || {
            let _ = input.write_all(text.as_bytes());
        });
    }
}
pub(crate) fn speak(text: String) {
    #[cfg(windows)] platform::speak(text);
    #[cfg(not(windows))] let _ = text;
}
pub(crate) fn stop() {
    #[cfg(windows)] platform::stop();
}
