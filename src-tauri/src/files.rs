use anyhow::{Context, Result, bail};
use percent_encoding::percent_decode_str;
use reqwest::Url;
use serde::Serialize;
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempPath};

pub fn parse_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw.trim()).context("Enter a complete web address.")?;
    if raw.len() > 16384
        || !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        bail!("Use an HTTP or HTTPS link without embedded credentials.");
    }
    Ok(url)
}

fn clean_name(raw: &str) -> String {
    let cleaned: String = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .chars()
        .filter(|ch| !matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .map(|ch| {
            if ch.is_control() || "<>:\"|?*".contains(ch) {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let mut name = cleaned.trim().trim_end_matches([' ', '.']).to_owned();
    if name.is_empty() {
        return "download".into();
    }
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|p| {
        base.strip_prefix(p)
            .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
    }) {
        name.insert(0, '_');
    }
    name
}

pub fn valid_saved_name(name: &str) -> bool {
    // Numbered collision suffixes may take a published name past the input limit.
    name.len() <= 200 && clean_name(name) == name
}

pub fn filename(raw: &str) -> String {
    let mut name = clean_name(raw);
    if name.len() > 180 {
        let suffix = name
            .rfind('.')
            .filter(|&i| name.len() - i < 25)
            .map(|i| &name[i..])
            .unwrap_or("");
        name = format!(
            "{}{}",
            name[..name.floor_char_boundary(180 - suffix.len())].trim_end_matches([' ', '.']),
            suffix
        );
    }
    clean_name(&name)
}

pub fn url_name(url: &Url) -> String {
    let raw = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or("");
    filename(&percent_decode_str(raw).decode_utf8_lossy())
}

pub fn disposition(raw: &str) -> Option<String> {
    let mut quoted = false;
    let mut fallback = None;
    for field in raw
        .split(|c| {
            if c == '"' {
                quoted = !quoted;
            }
            c == ';' && !quoted
        })
        .skip(1)
    {
        let Some((key, value)) = field.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        if value.is_empty() {
            continue;
        }
        if key.trim().eq_ignore_ascii_case("filename*")
            && let Some(encoded) = value.splitn(3, '\'').nth(2)
            && !encoded.is_empty()
            && let Ok(decoded) = percent_decode_str(encoded).decode_utf8()
        {
            return Some(filename(&decoded));
        }
        if key.trim().eq_ignore_ascii_case("filename") {
            fallback = Some(filename(value));
        }
    }
    fallback
}

// Write beside the destination so persisting is a single same-volume replacement.
pub fn save(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut file = NamedTempFile::new_in(path.parent().context("Missing settings folder")?)?;
    serde_json::to_writer(&mut file, value)?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

pub fn work_files(directory: &Path, id: &str) -> (PathBuf, PathBuf) {
    let root = directory.join(".bunni-parts");
    (
        root.join(format!("{id}.part")),
        root.join(format!("{id}.json")),
    )
}

pub fn discard(directory: &Path, id: &str) -> Result<()> {
    let (part, meta) = work_files(directory, id);
    for path in [part, meta] {
        if let Err(e) = fs::remove_file(path)
            && e.kind() != ErrorKind::NotFound
        {
            return Err(e.into());
        }
    }
    Ok(())
}

pub fn publish(part: &Path, directory: &Path, name: &str) -> Result<String> {
    let name = filename(name);
    let ext = Path::new(&name)
        .extension()
        .map(|s| s.len() + 1)
        .unwrap_or(0);
    let (base, suffix) = name.split_at(name.len() - ext);
    let mut ready = TempPath::try_from_path(part)?;
    ready.disable_cleanup(true);
    for n in 0..10000 {
        let candidate = if n == 0 {
            name.clone()
        } else {
            format!("{base} ({n}){suffix}")
        };
        match ready.persist_noclobber(directory.join(&candidate)) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => ready = e.path,
            Err(e) => return Err(e.error.into()),
        }
    }
    bail!("Too many files with the same name.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_and_unicode() {
        assert_eq!(filename(r"..\..\CON.doc "), "_CON.doc");
        assert_eq!(filename("a/b:bad*?.zip..."), "b_bad__.zip");
        assert_eq!(filename("..."), "download");
        assert!(filename(&format!("{}.zip", "🐇".repeat(90))).ends_with(".zip"));
        assert_eq!(
            disposition("attachment; filename=\"a;b.zip\"").unwrap(),
            "a;b.zip"
        );
        assert_eq!(
            disposition("attachment; filename=a; filename*=UTF-8''%C3%A9%20x.pdf").unwrap(),
            "é x.pdf"
        );
    }
    #[test]
    fn web_only() {
        for raw in [
            "file:///tmp/x",
            "data:text/html,test",
            "https://a:b@example.org",
            "about:blank",
        ] {
            assert!(parse_url(raw).is_err());
        }
    }
    #[test]
    fn collision_never_replaces_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path();
        fs::write(path.join("x.zip"), "old")?;
        fs::write(path.join("part"), "new")?;
        assert_eq!(publish(&path.join("part"), path, "../x.zip")?, "x (1).zip");
        assert_eq!(fs::read(path.join("x.zip"))?, b"old");
        Ok(())
    }
}
