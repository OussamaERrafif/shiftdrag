mod archive;
mod images;
mod media;
mod pdf;
mod text;

use crate::{
    catalog::{self, Engines, Kind},
    preferences::Preferences,
};
use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

pub type Options = BTreeMap<String, String>;

#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn canceled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    pub fn check(&self) -> Result<()> {
        if self.canceled() {
            bail!("Job canceled");
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct Outcome {
    pub outputs: Vec<PathBuf>,
    pub error: Option<String>,
    pub canceled: bool,
}

#[derive(Clone)]
pub struct Engine {
    pub preferences: Preferences,
    pub engines: Engines,
}

impl Engine {
    pub fn new(preferences: Preferences, locations: &[PathBuf]) -> Self {
        let engine_paths = |name: &str| {
            locations
                .iter()
                .map(|dir| dir.join("engines").join(name))
                .collect::<Vec<_>>()
        };
        let mut media = engine_paths(exe("ffmpeg"));
        let mut office = engine_paths(exe("soffice"));
        if cfg!(windows) {
            media.push(PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe"));
            for name in ["ProgramFiles", "ProgramFiles(x86)"] {
                if let Some(root) = std::env::var_os(name) {
                    office.push(PathBuf::from(root).join("LibreOffice/program/soffice.exe"));
                }
            }
        }
        let ffmpeg = find(&preferences.ffmpeg, media, exe("ffmpeg"));
        let ffprobe = find(
            "",
            ffmpeg
                .iter()
                .map(|path| path.with_file_name(exe("ffprobe")))
                .collect(),
            exe("ffprobe"),
        );
        let office = find(&preferences.libre_office, office, exe("soffice"));
        let pdfium = std::env::var_os("SHIFTDRAG_PDFIUM")
            .map(PathBuf::from)
            .into_iter()
            .chain(engine_paths(pdf::library_name()))
            .chain(locations.iter().map(|path| path.join(pdf::library_name())))
            .find(|path| path.is_file());
        Self {
            preferences,
            engines: Engines {
                ffmpeg,
                ffprobe,
                office,
                pdfium,
            },
        }
    }

    pub fn execute(
        &self,
        files: &[PathBuf],
        id: &str,
        options: &Options,
        cancel: &Cancel,
        mut progress: impl FnMut(String),
    ) -> Outcome {
        let mut outputs = Vec::new();
        let result = self.process(files, id, options, cancel, &mut progress, &mut outputs);
        Outcome {
            outputs,
            canceled: result.is_err() && cancel.canceled(),
            error: result.err().map(|e| format!("{e:#}")),
        }
    }

    fn process(
        &self,
        files: &[PathBuf],
        id: &str,
        options: &Options,
        cancel: &Cancel,
        progress: &mut impl FnMut(String),
        outputs: &mut Vec<PathBuf>,
    ) -> Result<()> {
        cancel.check()?;
        if files.is_empty() {
            bail!("Choose at least one file.");
        }
        for path in files {
            if !path.is_file() && !path.is_dir() {
                bail!("The source no longer exists: {}", path.display());
            }
        }
        validate_options(id, options)?;
        let image_pdf = id == "pdf"
            || (id == "to:pdf" && files.iter().all(|path| catalog::kind(path) == Kind::Image));
        let group = image_pdf || matches!(id, "zip" | "mergepdf" | "joinvideo" | "collage");
        let total = if group { 1 } else { files.len() };
        for (index, input) in files[..total].iter().enumerate() {
            cancel.check()?;
            progress(format!(
                "Processing {} / {total} · {}",
                index + 1,
                filename(input)
            ));
            let from_pdf = catalog::extension(input) == "pdf";
            let ext = output_extension(input, id);
            let dir_suffix = match id {
                "extract" => Some("extracted"),
                "splitpdf" => Some("pages"),
                "splitvideo" => Some("clips"),
                "to:png" | "to:jpg" if from_pdf => Some("images"),
                _ => None,
            };
            let output_dir = if self.preferences.output_folder.is_empty() {
                input
                    .parent()
                    .filter(|path| !path.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."))
            } else {
                Path::new(&self.preferences.output_folder)
            };
            fs::create_dir_all(output_dir)?;
            let mut name = input
                .file_stem()
                .or_else(|| input.file_name())
                .unwrap_or_else(|| OsStr::new("selection"))
                .to_os_string();
            let suffix = dir_suffix.unwrap_or_else(|| {
                if id.starts_with("to:") {
                    "converted"
                } else {
                    id
                }
            });
            name.push(format!("-{suffix}"));
            if dir_suffix.is_none() {
                name.push(format!(".{ext}"));
            }
            let target = output_dir.join(name);
            let stage = tempfile::Builder::new()
                .prefix(".shiftdrag-")
                .tempdir_in(output_dir)?;
            let output = stage.path().join(format!("output.{ext}"));
            let selection = if group {
                files
            } else {
                std::slice::from_ref(input)
            };
            match id {
                "zip" => archive::create(files, &output, stage.path(), cancel)?,
                "extract" => archive::extract(input, &output, cancel)?,
                _ if from_pdf => self.pdf_operation(selection, &output, id, options, cancel)?,
                _ if image_pdf => self.image_pdf(files, &output, cancel)?,
                "collage" => self.collage(files, &output, cancel)?,
                "joinvideo" => self.join_video(files, &output, cancel)?,
                _ => match catalog::kind(input) {
                    Kind::Image => self.image_operation(input, &output, id, options, cancel)?,
                    Kind::Audio | Kind::Video => {
                        self.media_operation(input, &output, id, options, cancel)?
                    }
                    Kind::Subtitle => text::subtitle(input, &output, &ext)?,
                    Kind::Text => text::text_file(input, &output, &ext)?,
                    Kind::Document => self.office_convert(input, &output, &ext, cancel)?,
                    _ => bail!("This operation is unavailable for this file type."),
                },
            }
            cancel.check()?;
            let valid = if dir_suffix.is_some() {
                output.is_dir() && (id == "extract" || fs::read_dir(&output)?.next().is_some())
            } else {
                fs::metadata(&output).is_ok_and(|metadata| {
                    metadata.is_file() && (metadata.len() > 0 || catalog::kind(input) == Kind::Text)
                })
            };
            if !valid {
                bail!("The engine produced no output.");
            }
            outputs.push(publish(&output, &target, dir_suffix.is_some())?);
        }
        Ok(())
    }
}

pub fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn exe(name: &str) -> &str {
    match (cfg!(windows), name) {
        (true, "ffmpeg") => "ffmpeg.exe",
        (true, "ffprobe") => "ffprobe.exe",
        (true, "soffice") => "soffice.exe",
        _ => name,
    }
}

fn find(configured: &str, paths: Vec<PathBuf>, executable: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = (!configured.is_empty())
        .then(|| PathBuf::from(configured))
        .into_iter()
        .chain(paths)
        .chain(
            std::env::split_paths(&path)
                .filter(|dir| dir.is_absolute())
                .map(|dir| dir.join(executable)),
        )
        .find(|path| path.is_file())?;
    std::path::absolute(found).ok()
}

fn output_extension(input: &Path, id: &str) -> String {
    let ext = if let Some(ext) = id.strip_prefix("to:") {
        ext
    } else {
        match id {
            "zip" => "zip",
            "pdf" => "pdf",
            "frame" => "png",
            "audio" => "mp3",
            "visualize" => "mp4",
            _ => match catalog::kind(input) {
                Kind::Image if id == "compress" => "jpg",
                Kind::Image => "png",
                Kind::Video => "mp4",
                Kind::Audio => "m4a",
                _ => return catalog::extension(input),
            },
        }
    };
    ext.to_owned()
}

fn publish(stage: &Path, target: &Path, directory: bool) -> Result<PathBuf> {
    for i in 0..10_000 {
        let mut candidate = target.to_owned();
        if i != 0 {
            let mut name = if directory {
                target.file_name()
            } else {
                target.file_stem()
            }
            .unwrap_or_default()
            .to_os_string();
            name.push(format!(" ({i})"));
            if !directory {
                if let Some(ext) = target.extension() {
                    name.push(".");
                    name.push(ext);
                }
            }
            candidate.set_file_name(name);
        }
        match move_no_replace(stage, &candidate, directory) {
            Ok(()) => return Ok(candidate),
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists
                    || fs::symlink_metadata(&candidate).is_ok() =>
            {
                continue
            }
            Err(e) => return Err(e).context("Could not save the output"),
        }
    }
    bail!("Could not find an unused output name.")
}

#[cfg(windows)]
pub fn move_no_replace(from: &Path, to: &Path, _directory: bool) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    }
    let encode = |path: &Path| -> io::Result<Vec<u16>> {
        let path = std::path::absolute(path)?;
        let chars: Vec<u16> = path.as_os_str().encode_wide().collect();
        if chars.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Path contains a null character",
            ));
        }
        let wide = if chars.len() >= 248 && !path.as_os_str().to_string_lossy().starts_with(r"\\?\")
        {
            let path = path.to_string_lossy();
            (if let Some(unc) = path.strip_prefix(r"\\") {
                format!(r"\\?\UNC\{unc}")
            } else {
                format!(r"\\?\{path}")
            })
            .encode_utf16()
            .collect()
        } else {
            chars
        };
        Ok(wide.into_iter().chain([0]).collect())
    };
    let from = encode(from)?;
    let to = encode(to)?;
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn move_no_replace(from: &Path, to: &Path, directory: bool) -> io::Result<()> {
    if directory {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = LOCK.lock().unwrap();
        if fs::symlink_metadata(to).is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        return fs::rename(from, to);
    }
    fs::hard_link(from, to)?;
    if let Err(e) = fs::remove_file(from) {
        let _ = fs::remove_file(to);
        return Err(e);
    }
    Ok(())
}

pub fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn number(options: &Options, key: &str, fallback: f64) -> f64 {
    options
        .get(key)
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(fallback)
}

fn integer(options: &Options, key: &str, fallback: u32) -> u32 {
    number(options, key, f64::from(fallback)) as u32
}

fn validate_options(id: &str, options: &Options) -> Result<()> {
    for key in [
        "width", "height", "x", "y", "channels", "rotation", "start", "duration", "speed",
    ] {
        let Some(value) = options.get(key) else {
            continue;
        };
        let value: f64 = value
            .trim()
            .parse()
            .with_context(|| format!("Check {key}."))?;
        let valid = value.is_finite()
            && match key {
                "speed" => (0.5..=2.0).contains(&value),
                "channels" => value == 1.0 || value == 2.0,
                "rotation" => [0.0, 90.0, 180.0, 270.0].contains(&value),
                "start" => value >= 0.0,
                "duration" => value > 0.0,
                "width" | "height" => {
                    (1.0..=65_535.0).contains(&value)
                        && value.fract() == 0.0
                        && (id != "cropvideo" || value % 2.0 == 0.0)
                }
                _ => (0.0..=65_535.0).contains(&value) && value.fract() == 0.0,
            };
        if !valid {
            bail!("Check {key}. Video crop dimensions must be even.");
        }
    }
    Ok(())
}

pub fn run_process(
    executable: Option<&Path>,
    args: &[OsString],
    cancel: &Cancel,
) -> Result<String> {
    cancel.check()?;
    let executable = executable
        .ok_or_else(|| anyhow!("The required local engine is unavailable. Check Settings."))?;
    let mut command = Command::new(executable);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("Could not start {}", executable.display()))?;
    #[cfg(all(windows, feature = "desktop"))]
    let job = crate::windows_native::ProcessJob::attach(&child).ok();
    let stop = |child: &mut std::process::Child| {
        #[cfg(all(windows, feature = "desktop"))]
        if job
            .as_ref()
            .is_some_and(crate::windows_native::ProcessJob::stop)
        {
            return;
        }
        let _ = child.kill();
    };
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let (status, stdout, stderr) = thread::scope(|scope| {
        let stdout = scope.spawn(move || read_output(stdout));
        let stderr = scope.spawn(move || read_output(stderr));
        let status = loop {
            if cancel.canceled() {
                stop(&mut child);
                break child.wait();
            }
            match child.try_wait() {
                Ok(None) => thread::sleep(Duration::from_millis(30)),
                Ok(Some(status)) => break Ok(status),
                Err(error) => {
                    stop(&mut child);
                    let _ = child.wait();
                    break Err(error);
                }
            }
        };
        (status, stdout.join().unwrap(), stderr.join().unwrap())
    });
    cancel.check()?;
    if !status?.success() {
        bail!("Local engine failed: {}", stderr.trim());
    }
    Ok(stdout.trim().to_owned())
}

fn read_output(mut stream: impl Read) -> String {
    const LIMIT: usize = 64 * 1024;
    let mut buffer = [0; 8192];
    let mut bytes = Vec::new();
    while let Ok(n @ 1..) = stream.read(&mut buffer) {
        if bytes.len() + n > LIMIT {
            bytes.drain(..bytes.len() + n - LIMIT);
        }
        bytes.extend_from_slice(&buffer[..n]);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

fn transfer(
    mut source: impl Read,
    mut dest: impl Write,
    cancel: &Cancel,
    mut charge: impl FnMut(u64) -> Result<()>,
) -> Result<()> {
    let mut buffer = [0; 64 * 1024];
    loop {
        cancel.check()?;
        let len = source.read(&mut buffer)?;
        if len == 0 {
            return Ok(());
        }
        charge(len as u64)?;
        dest.write_all(&buffer[..len])?;
    }
}
