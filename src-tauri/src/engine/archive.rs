use super::{is_reparse_point, transfer, Cancel};
use anyhow::{anyhow, bail, Result};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    path::Path,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const LIMIT: u64 = 20 * 1024 * 1024 * 1024;
const ENTRIES: usize = 100_000;

pub(super) fn create(
    paths: &[std::path::PathBuf],
    output: &Path,
    stage: &Path,
    cancel: &Cancel,
) -> Result<()> {
    let mut zip = ZipWriter::new(File::create(output)?);
    let mut names = HashSet::new();
    let stage = fs::canonicalize(stage)?;
    for path in paths {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| anyhow!("Choose files or folders with valid names."))?;
        if !names.insert(name.to_lowercase()) {
            bail!("Two selected items share the same name. Archive them separately.");
        }
        add(&mut zip, path, name, &stage, cancel)?;
    }
    zip.finish()?;
    Ok(())
}

fn add(
    zip: &mut ZipWriter<File>,
    path: &Path,
    name: &str,
    stage: &Path,
    cancel: &Cancel,
) -> Result<()> {
    cancel.check()?;
    let meta = fs::symlink_metadata(path)?;
    if is_reparse_point(&meta) {
        bail!(
            "Links and junctions are not included in archives: {}",
            path.display()
        );
    }
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(meta.len() >= 0xffff_ffff);
    if meta.is_dir() {
        if fs::canonicalize(path)? == stage {
            return Ok(());
        }
        zip.add_directory(format!("{name}/"), options)?;
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let child = entry.file_name();
            let child = child
                .to_str()
                .ok_or_else(|| anyhow!("A file name cannot be stored as UTF-8."))?;
            add(
                zip,
                &entry.path(),
                &format!("{name}/{child}"),
                stage,
                cancel,
            )?;
        }
    } else if meta.is_file() {
        zip.start_file(name, options)?;
        transfer(File::open(path)?, zip, cancel, |_| Ok(()))?;
    } else {
        bail!("The archive contains an unsupported file type.");
    }
    Ok(())
}

pub(super) fn extract(input: &Path, output: &Path, cancel: &Cancel) -> Result<()> {
    let mut archive = ZipArchive::new(File::open(input)?)?;
    if archive.len() > ENTRIES {
        bail!("Archive has too many entries.");
    }
    fs::create_dir(output)?;
    let mut declared = 0u64;
    let mut written = 0u64;
    for index in 0..archive.len() {
        cancel.check()?;
        let mut entry = archive.by_index(index)?;
        declared = add_bytes(declared, entry.size())?;
        let relative = entry.name().replace('\\', "/");
        let directory = relative.ends_with('/');
        let relative = relative.trim_end_matches('/');
        if relative.is_empty() || relative.split('/').any(unsafe_component) {
            bail!("Unsafe archive path: {}", entry.name());
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            bail!("Archive links are not supported.");
        }
        let destination = output.join(relative);
        if directory {
            fs::create_dir_all(destination)?;
        } else {
            fs::create_dir_all(destination.parent().unwrap())?;
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(destination)?;
            transfer(&mut entry, file, cancel, |bytes| {
                written = add_bytes(written, bytes)?;
                Ok(())
            })?;
        }
    }
    Ok(())
}

fn add_bytes(total: u64, next: u64) -> Result<u64> {
    total
        .checked_add(next)
        .filter(|size| *size <= LIMIT)
        .ok_or_else(|| anyhow!("Archive exceeds the 20 GB extraction limit."))
}

fn unsafe_component(part: &str) -> bool {
    if part.is_empty()
        || part.ends_with(['.', ' '])
        || part
            .chars()
            .any(|c| c.is_control() || "<>:\"|?*".contains(c))
    {
        return true;
    }
    let stem = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(
            &stem[3..],
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
        )
}
