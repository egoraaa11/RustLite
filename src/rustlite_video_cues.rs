// SPDX-License-Identifier: MPL-2.0
//! Bounded subtitle model. No network or browser access.
pub(crate) const MAX_CUES: usize = 100;
pub(crate) const MAX_CHARS: usize = 8000;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cue {
    pub(crate) start: f64,
    pub(crate) end: f64,
    pub(crate) text: String,
}

pub(crate) fn valid(cue: &Cue) -> bool {
    cue.start.is_finite() && cue.end.is_finite() && cue.start >= 0.0 &&
        cue.end > cue.start && cue.end <= 7.0 * 24.0 * 3600.0 &&
        !cue.text.trim().is_empty() && cue.text.chars().count() <= 1500
}

pub(crate) fn batch(mut cues: Vec<Cue>, at: f64) -> Vec<Cue> {
    cues.retain(|c| valid(c) && c.end > at.max(0.0));
    cues.sort_by(|a,b| a.start.total_cmp(&b.start).then(a.end.total_cmp(&b.end)));
    let mut chars = 0;
    cues.into_iter().take(MAX_CUES).take_while(|cue| {
        chars += cue.text.chars().count();
        chars <= MAX_CHARS
    }).collect()
}

fn seconds(value: &str) -> Option<f64> {
    let parts: Vec<_> = value.split(':').collect();
    if !(2..=3).contains(&parts.len()) { return None; }
    let sec: f64 = parts.last()?.replace(',', ".").parse().ok()?;
    let min: u64 = parts[parts.len()-2].parse().ok()?;
    let hr: u64 = if parts.len()==3 { parts[0].parse().ok()? } else { 0 };
    if !sec.is_finite() || !(0.0..60.0).contains(&sec) || min >= 60 || hr > 168 { return None; }
    Some(hr as f64 * 3600.0 + min as f64 * 60.0 + sec)
}

pub(crate) fn parse_file(text: &str, at: f64) -> Vec<Cue> {
    let normalized = text.trim_start_matches('\u{feff}').replace("\r\n","\n").replace('\r',"\n");
    let mut cues = Vec::new();
    for block in normalized.split("\n\n") {
        let mut lines = block.lines().peekable();
        if lines.peek().is_some_and(|s| s.starts_with("WEBVTT") || s.starts_with("NOTE") || s.starts_with("STYLE") || s.starts_with("REGION")) { continue; }
        let Some(mut time) = lines.next() else { continue; };
        if !time.contains("-->") {
            let Some(line) = lines.next() else { continue; }; time = line;
        }
        let Some((a,b)) = time.split_once("-->") else { continue; };
        let Some(start) = seconds(a.trim()) else { continue; };
        let Some(end) = b.split_whitespace().next().and_then(seconds) else { continue; };
        let text = lines.collect::<Vec<_>>().join("\n");
        let cue = Cue { start, end, text };
        if valid(&cue) && cue.end > at { cues.push(cue); }
        if cues.len() >= 20000 { break; }
    }
    batch(cues, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn srt_and_vtt() {
        let s = "1\r\n00:00:01,000 --> 00:00:02,500\r\nHello\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\nWorld";
        let c = parse_file(s, 2.6);
        assert_eq!(c, vec![Cue{start:3.0,end:4.0,text:"World".into()}]);
        let v = "WEBVTT\n\n00:01.200 --> 00:03.500 align:start\nHi\nthere";
        assert_eq!(parse_file(v,0.0)[0].text,"Hi\nthere");
    }
    #[test] fn bounds() {
        let cues = (0..200).map(|i| Cue{start:i as f64,end:i as f64+1.0,text:"x".repeat(100)}).collect();
        assert_eq!(batch(cues,0.0).len(),80);
        assert!(parse_file("1\n00:61:01,000 --> 00:62:01,000\nBad",0.0).is_empty());
        assert!(!valid(&Cue{start:f64::NAN,end:1.0,text:"x".into()}));
    }
}
