use crate::catalog::extension;
use anyhow::{bail, Result};
use regex::Regex;
use std::{fs, path::Path, sync::LazyLock};

pub(super) fn read_text(input: &Path) -> Result<String> {
    let bytes = fs::read(input)?;
    if bytes.starts_with(&[0xff, 0xfe, 0, 0]) || bytes.starts_with(&[0, 0, 0xfe, 0xff]) {
        let little = bytes[0] == 0xff;
        return Ok(bytes[4..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&unit| {
                char::from_u32(if little {
                    u32::from_le_bytes(unit)
                } else {
                    u32::from_be_bytes(unit)
                })
                .unwrap_or('\u{fffd}')
            })
            .collect());
    }
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        let little = bytes[0] == 0xff;
        let units = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&unit| {
                if little {
                    u16::from_le_bytes(unit)
                } else {
                    u16::from_be_bytes(unit)
                }
            })
            .collect::<Vec<_>>();
        return Ok(String::from_utf16_lossy(&units));
    }
    Ok(
        String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
            .into_owned(),
    )
}

pub(super) fn text_file(input: &Path, output: &Path, ext: &str) -> Result<()> {
    static MARKUP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("(?is)<script\\b[^>]*>.*?</script\\s*>|<style\\b[^>]*>.*?</style\\s*>|<!--.*?-->|<[^>]+>").unwrap()
    });
    let text = read_text(input)?;
    let contents = match ext {
        "html" => format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title></head><body><pre>{}</pre></body></html>",
            html_escape::encode_text(&super::filename(input)), html_escape::encode_text(&text)),
        "txt" | "md" if matches!(extension(input).as_str(), "html" | "htm") => {
            html_escape::decode_html_entities(&MARKUP.replace_all(&text, "")).into_owned()
        }
        _ => text,
    };
    fs::write(output, contents)?;
    Ok(())
}

pub(super) fn subtitle(input: &Path, output: &Path, ext: &str) -> Result<()> {
    static BLOCKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n[ \t]*\n+").unwrap());
    static TIMING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*((?:\d{2,}:)?\d{2}:\d{2}[.,]\d{3})\s+-->\s+((?:\d{2,}:)?\d{2}:\d{2}[.,]\d{3})(?:\s.*)?$").unwrap()
    });
    static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
    let input = read_text(input)?.replace("\r\n", "\n").replace('\r', "\n");
    let mut contents = if ext == "vtt" {
        String::from("WEBVTT\n\n")
    } else {
        String::new()
    };
    let mut count = 0;
    for block in BLOCKS.split(&input) {
        let mut lines = block.lines();
        if block.starts_with("NOTE ") || block == "NOTE" || block.starts_with("NOTE\n") {
            continue;
        }
        let Some(timing) = lines.find_map(|line| TIMING.captures(line)) else {
            continue;
        };
        let text = lines.collect::<Vec<_>>().join("\n");
        count += 1;
        if ext == "txt" {
            contents.push_str(&TAGS.replace_all(&text, ""));
            contents.push('\n');
            continue;
        }
        let stamp = |value: &str| {
            if ext == "srt" {
                let value = value.replace('.', ",");
                if value.matches(':').count() == 1 {
                    format!("00:{value}")
                } else {
                    value
                }
            } else {
                value.replace(',', ".")
            }
        };
        if ext == "srt" {
            contents.push_str(&format!("{count}\n"));
        }
        contents.push_str(&format!(
            "{} --> {}\n{text}\n\n",
            stamp(&timing[1]),
            stamp(&timing[2])
        ));
    }
    if count == 0 {
        bail!("No valid subtitle cues were found.");
    }
    fs::write(output, contents)?;
    Ok(())
}
