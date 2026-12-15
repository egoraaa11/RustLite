// SPDX-License-Identifier: MPL-2.0
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Theme { #[default] System, Light, Dark }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Accent { #[default] Gold, Blue, Violet, Green }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Search { #[default] Default, Yandex, Google, DuckDuckGo, Bing }

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    pub(crate) theme: Theme,
    pub(crate) accent: Accent,
    pub(crate) search: Search,
    pub(crate) compact: bool,
    pub(crate) motion: bool,
    pub(crate) history: bool,
    pub(crate) services: bool,
    pub(crate) https_only: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self { theme: Theme::System, accent: Accent::Gold, search: Search::Default,
            compact: false, motion: true, history: true, services: true, https_only: false }
    }
}
impl Settings {
    pub(crate) fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue; };
            match (key, value) {
                ("theme", "system") => s.theme = Theme::System,
                ("theme", "light") => s.theme = Theme::Light,
                ("theme", "dark") => s.theme = Theme::Dark,
                ("accent", "gold") => s.accent = Accent::Gold,
                ("accent", "blue") => s.accent = Accent::Blue,
                ("accent", "violet") => s.accent = Accent::Violet,
                ("accent", "green") => s.accent = Accent::Green,
                ("search", "default") => s.search = Search::Default,
                ("search", "yandex") => s.search = Search::Yandex,
                ("search", "google") => s.search = Search::Google,
                ("search", "duckduckgo") => s.search = Search::DuckDuckGo,
                ("search", "bing") => s.search = Search::Bing,
                ("compact", "true" | "false") => s.compact = value == "true",
                ("motion", "true" | "false") => s.motion = value == "true",
                ("history", "true" | "false") => s.history = value == "true",
                ("services", "true" | "false") => s.services = value == "true",
                ("https_only", "true" | "false") => s.https_only = value == "true",
                _ => {}
            }
        }
        s
    }
    pub(crate) fn serialize(&self) -> String {
        format!("theme={}\naccent={}\nsearch={}\ncompact={}\nmotion={}\nhistory={}\nservices={}\nhttps_only={}\n",
            match self.theme { Theme::System=>"system",Theme::Light=>"light",Theme::Dark=>"dark" },
            match self.accent { Accent::Gold=>"gold",Accent::Blue=>"blue",Accent::Violet=>"violet",Accent::Green=>"green" },
            match self.search { Search::Default=>"default",Search::Yandex=>"yandex",Search::Google=>"google",Search::DuckDuckGo=>"duckduckgo",Search::Bing=>"bing" },
            self.compact, self.motion, self.history, self.services, self.https_only)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn roundtrip() {
        let s = Settings { theme:Theme::Dark, accent:Accent::Blue, search:Search::DuckDuckGo,
            compact:true, motion:false, history:false, services:false, https_only:true };
        assert_eq!(Settings::parse(&s.serialize()), s);
    }
    #[test] fn unknown_and_invalid_values() {
        assert_eq!(Settings::parse("theme=bogus\nsearch=https://evil.example\nmotion=maybe\nunknown=true"), Settings::default());
    }
    #[test] fn partial_settings() {
        let s = Settings::parse("history=false\naccent=green\n");
        assert!(!s.history);
        assert!(s.motion);
        assert_eq!(s.accent, Accent::Green);
    }
}
