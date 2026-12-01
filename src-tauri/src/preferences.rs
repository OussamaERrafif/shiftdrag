use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Preferences {
    pub enabled: bool,
    #[serde(rename = "FFmpeg")]
    pub ffmpeg: String,
    #[serde(rename = "LibreOffice")]
    pub libre_office: String,
    pub output_folder: String,
    pub quality: u8,
    pub glass: bool,
    pub video_preset: String,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: true,
            ffmpeg: String::new(),
            libre_office: String::new(),
            output_folder: String::new(),
            quality: 85,
            glass: true,
            video_preset: "veryfast".into(),
        }
    }
}

impl Preferences {
    pub fn home() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("ShiftDrag")
    }

    pub fn load(home: &Path) -> Self {
        let mut prefs: Self = fs::read(home.join("settings.json"))
            .ok()
            .and_then(|bytes| {
                let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
                serde_json::from_slice(json).ok()
            })
            .unwrap_or_default();
        if !(1..=100).contains(&prefs.quality) {
            prefs.quality = Self::default().quality;
        }
        if !["veryfast", "fast", "medium"].contains(&prefs.video_preset.as_str()) {
            prefs.video_preset = Self::default().video_preset;
        }
        prefs
    }

    pub fn validate(&mut self) -> Result<()> {
        self.ffmpeg = self.ffmpeg.trim().to_owned();
        self.libre_office = self.libre_office.trim().to_owned();
        self.output_folder = self.output_folder.trim().to_owned();
        if !(1..=100).contains(&self.quality) {
            bail!("JPEG quality must be between 1 and 100.");
        }
        if !["veryfast", "fast", "medium"].contains(&self.video_preset.as_str()) {
            bail!("Choose a supported video encoding preset.");
        }
        for executable in [&self.ffmpeg, &self.libre_office] {
            if executable.is_empty() {
                continue;
            }
            let path = Path::new(executable);
            if !path.is_file() || !crate::catalog::extension(path).eq_ignore_ascii_case("exe") {
                bail!("Engine overrides must point to an existing .exe file.");
            }
        }
        let output = Path::new(&self.output_folder);
        if !self.output_folder.is_empty() && (!output.is_absolute() || !output.is_dir()) {
            bail!("Choose an existing absolute output folder.");
        }
        Ok(())
    }

    pub fn save(&self, home: &Path) -> Result<()> {
        fs::create_dir_all(home)?;
        let mut stage = tempfile::NamedTempFile::new_in(home)?;
        serde_json::to_writer_pretty(stage.as_file_mut(), self)?;
        stage.flush()?;
        stage.persist(home.join("settings.json"))?;
        Ok(())
    }
}
