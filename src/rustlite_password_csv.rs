// SPDX-License-Identifier: MPL-2.0
//! Bounded CSV reader for an explicitly selected password export.
//! No filesystem discovery, network, or browser database access.
pub(crate) const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ROWS: usize = 10001;
const MAX_FIELDS: usize = 32;
const MAX_FIELD_BYTES: usize = 65536;

pub(crate) fn wipe(bytes: &mut [u8]) {
    for byte in bytes { unsafe { std::ptr::write_volatile(byte, 0) }; }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

#[derive(Default)]
pub(crate) struct SecretText(pub(crate) String);
impl Drop for SecretText {
    fn drop(&mut self) { unsafe { wipe(self.0.as_bytes_mut()); } }
}

type Row = Vec<SecretText>;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error { TooLarge, Malformed, Header }

#[derive(Clone, Copy, PartialEq, Eq)]
enum State { Start, Bare, Quoted, Closed }

fn parse(text: &str, delimiter: char) -> Result<Vec<Row>, Error> {
    if text.len() > MAX_BYTES { return Err(Error::TooLarge); }
    let mut rows = Vec::new();
    let mut row = Row::new();
    let mut field = SecretText::default();
    let mut state = State::Start;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    fn push_field(row: &mut Row, field: &mut SecretText) -> Result<(), Error> {
        if row.len() >= MAX_FIELDS { return Err(Error::TooLarge); }
        row.push(std::mem::take(field)); Ok(())
    }
    fn push_row(rows: &mut Vec<Row>, row: &mut Row) -> Result<(), Error> {
        if rows.len() >= MAX_ROWS { return Err(Error::TooLarge); }
        if !(row.len() == 1 && row[0].0.is_empty()) { rows.push(std::mem::take(row)); }
        else { row.clear(); }
        Ok(())
    }
    while let Some(c) = chars.next() {
        if state == State::Quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') { chars.next(); field.0.push('"'); }
                else { state = State::Closed; }
            } else { field.0.push(c); }
        } else if c == delimiter {
            push_field(&mut row, &mut field)?;
            state = State::Start;
        } else if c == '\r' || c == '\n' {
            if c == '\r' && chars.peek() == Some(&'\n') { chars.next(); }
            push_field(&mut row, &mut field)?;
            push_row(&mut rows, &mut row)?;
            state = State::Start;
        } else if c == '"' && state == State::Start {
            state = State::Quoted;
        } else if c == '"' || state == State::Closed {
            return Err(Error::Malformed);
        } else {
            field.0.push(c);
            state = State::Bare;
        }
        if field.0.len() > MAX_FIELD_BYTES { return Err(Error::TooLarge); }
    }
    if state == State::Quoted { return Err(Error::Malformed); }
    if state != State::Start || !row.is_empty() || !field.0.is_empty() {
        push_field(&mut row, &mut field)?;
        push_row(&mut rows, &mut row)?;
    }
    Ok(rows)
}

pub(crate) struct Export {
    rows: Vec<Row>,
    url: usize, login: usize, password: usize,
    width: usize,
}
impl Export {
    pub(crate) fn parse(text: &str) -> Result<Self, Error> {
        let mut last_error = Error::Header;
        for delimiter in [',', ';', '\t'] {
            let mut rows = match parse(text, delimiter) {
                Ok(rows) => rows,
                Err(Error::TooLarge) => return Err(Error::TooLarge),
                Err(err) => { last_error = err; continue; }
            };
            if rows.is_empty() { continue; }
            let header = rows.remove(0);
            let col = |names: &[&str]| -> Option<usize> {
                let mut matching = header.iter().enumerate().filter(|(_, s)|
                    names.iter().any(|name| s.0.trim().eq_ignore_ascii_case(name)));
                let first = matching.next()?.0;
                if matching.next().is_some() { None } else { Some(first) }
            };
            let (Some(url), Some(login), Some(password)) = (
                col(&["url", "origin_url", "website", "site", "адрес", "сайт"]),
                col(&["username", "user_name", "login", "user", "логин"]),
                col(&["password", "pass", "пароль"]),
            ) else { continue; };
            return Ok(Self { rows, url, login, password, width: header.len() });
        }
        Err(last_error)
    }
    pub(crate) fn records(&self) -> impl Iterator<Item = Option<(&str, &str, &str)>> {
        self.rows.iter().map(|row| {
            if row.len() != self.width { return None; }
            Some((&*row[self.url].0, &*row[self.login].0, &*row[self.password].0))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn chrome_style_quoted_unicode_and_multiline() {
        let s = "\u{feff}name,url,username,password\r\nDemo,https://example.test/,юзер,\"p,a\"\"ss\"\r\nDemo,https://other.test/,name,\"line1\nline2\"\r\n";
        let e = Export::parse(s).unwrap();
        let rows: Vec<_> = e.records().collect();
        assert_eq!(rows, vec![Some(("https://example.test/", "юзер", "p,a\"ss")), Some(("https://other.test/", "name", "line1\nline2"))]);
    }
    #[test] fn alternate_headers_and_delimiter() {
        let e = Export::parse("url;login;password\nhttps://example.test;name;pass").unwrap();
        assert_eq!(e.records().next(), Some(Some(("https://example.test","name","pass"))));
    }
    #[test] fn reject_bad_headers_or_quotes() {
        assert!(Export::parse("name,url,username\nDemo,https://example.test/,user").is_err());
        assert!(Export::parse("url,username,password,password\nx,y,z,z").is_err());
        assert!(Export::parse("url,username,password\nx,y,\"unclosed").is_err());
        assert!(Export::parse("url,username,password\nx,y,\"z\"garbage").is_err());
    }
    #[test] fn width_mismatch_is_skipped() {
        let e = Export::parse("url,username,password\nx,y\nx,y,z").unwrap();
        assert_eq!(e.records().collect::<Vec<_>>(), vec![None, Some(("x","y","z"))]);
    }
}
