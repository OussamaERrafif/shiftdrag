use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const IMAGES: &[&str] = &[
    "jpg", "jpeg", "png", "bmp", "tif", "tiff", "gif", "webp", "avif", "heic", "heif", "ico",
];
const AUDIO: &[&str] = &[
    "mp3", "m4a", "wav", "flac", "ogg", "opus", "aiff", "aif", "wma", "aac",
];
const VIDEO: &[&str] = &["mp4", "mov", "mkv", "webm", "avi", "wmv", "m4v"];
const SHEETS: &[&str] = &["xls", "xlsx", "ods", "csv", "tsv"];
const SLIDES: &[&str] = &["ppt", "pptx", "odp"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Audio,
    Video,
    Archive,
    Subtitle,
    Text,
    Document,
    Folder,
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Convert,
    Tools,
    Actions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Operation {
    pub id: String,
    pub label: String,
    pub detail: String,
}

impl Operation {
    fn new(id: impl Into<String>, label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            detail: detail.into(),
        }
    }
}

#[derive(Clone, Default, Serialize)]
pub struct Engines {
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub office: Option<PathBuf>,
    pub pdfium: Option<PathBuf>,
}

pub fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub fn kind(path: &Path) -> Kind {
    let ext = extension(path);
    let ext = ext.as_str();
    if path.is_dir() {
        Kind::Folder
    } else if IMAGES.contains(&ext) {
        Kind::Image
    } else if AUDIO.contains(&ext) {
        Kind::Audio
    } else if VIDEO.contains(&ext) {
        Kind::Video
    } else if SHEETS.contains(&ext)
        || SLIDES.contains(&ext)
        || ["doc", "docx", "rtf", "odt", "epub", "pdf"].contains(&ext)
    {
        Kind::Document
    } else if ["zip", "tar", "gz", "tgz"].contains(&ext) {
        Kind::Archive
    } else if ["srt", "vtt"].contains(&ext) {
        Kind::Subtitle
    } else if ["txt", "md", "markdown", "html", "htm"].contains(&ext) {
        Kind::Text
    } else {
        Kind::File
    }
}

const ACTIONS: &[(&str, &str, &str)] = &[
    ("copy", "Copy", "Copy files to the Windows clipboard"),
    ("path", "Copy path", "Copy full paths, one per line"),
    (
        "shelf",
        "Float",
        "Keep files in a floating, draggable shelf",
    ),
    (
        "reveal",
        "Show folder",
        "Reveal the original in File Explorer",
    ),
    ("copyto", "Copy to…", "Choose a folder for duplicate files"),
    (
        "moveto",
        "Move to…",
        "Choose a folder and move the originals",
    ),
];
const IMAGE_TOOLS: &[(&str, &str, &str)] = &[
    ("compress", "Compress", "Save a smaller JPEG copy"),
    ("resize", "Resize", "Set a maximum width in pixels"),
    ("crop", "Crop", "Choose the area to keep in a visual editor"),
    ("rotate", "Rotate 90°", "Rotate clockwise into a new PNG"),
    ("grayscale", "Grayscale", "Create a black-and-white PNG"),
    (
        "strip",
        "Strip metadata",
        "Re-encode pixels without embedded metadata",
    ),
    (
        "pdf",
        "Create PDF",
        "Combine selected images, one page per image",
    ),
    ("flipx", "Flip horizontal", "Mirror the image left to right"),
    ("flipy", "Flip vertical", "Mirror the image top to bottom"),
    ("rotate180", "Rotate 180°", "Turn the image upside down"),
    (
        "rotate270",
        "Rotate left",
        "Rotate counterclockwise into a new PNG",
    ),
    (
        "half",
        "Half size",
        "Resize to 50% of the original dimensions",
    ),
    (
        "background",
        "Background",
        "Flatten transparency onto a color",
    ),
    ("watermark", "Watermark", "Add text to an image copy"),
];
const MEDIA_TOOLS: &[(&str, &str, &str)] = &[
    ("compress", "Compress", "Create a smaller media copy"),
    ("trim", "Trim", "Enter a start time and duration"),
    ("strip", "Strip metadata", "Remove metadata into a new copy"),
];
const AUDIO_TOOLS: &[(&str, &str, &str)] = &[
    (
        "normalize",
        "Normalize",
        "Normalize loudness using EBU R128",
    ),
    ("channels", "Channels", "Convert to mono or stereo"),
    ("visualize", "Visualizer", "Create an orange waveform MP4"),
    ("bleep", "Bleep", "Replace a time range with a 1 kHz tone"),
];
const VIDEO_TOOLS: &[(&str, &str, &str)] = &[
    ("mute", "Mute", "Create a video without its audio track"),
    ("audio", "Extract audio", "Export the audio as MP3"),
    (
        "frame",
        "Save frame",
        "Export the frame at a chosen time as PNG",
    ),
    ("cropvideo", "Crop", "Enter the video region to keep"),
    (
        "speed",
        "Speed",
        "Change playback speed and preserve audio pitch",
    ),
    (
        "splitvideo",
        "Split",
        "Split into clips of a chosen duration",
    ),
    (
        "redactvideo",
        "Redact",
        "Cover a rectangle throughout the video",
    ),
];
const PDF_TOOLS: &[(&str, &str, &str)] = &[
    (
        "compress",
        "Compress",
        "Losslessly compress PDF content streams",
    ),
    ("strip", "Strip tags", "Remove PDF document metadata"),
    (
        "splitpdf",
        "Split pages",
        "Save one PDF per page in a new folder",
    ),
    (
        "organizepdf",
        "Organize",
        "Reorder, duplicate, remove, or rotate pages",
    ),
];

fn add(list: &mut Vec<Operation>, entries: &[(&str, &str, &str)]) {
    list.extend(
        entries
            .iter()
            .map(|&(id, label, detail)| Operation::new(id, label, detail)),
    );
}

pub fn operations(files: &[PathBuf], mode: Mode, engines: &Engines) -> Vec<Operation> {
    if mode == Mode::Actions {
        let mut list = Vec::new();
        add(&mut list, ACTIONS);
        return list;
    }
    let family = files.first().map_or(Kind::Image, |path| kind(path));
    let ext = files.first().map_or(String::new(), |path| extension(path));
    let mixed = files
        .iter()
        .skip(1)
        .any(|path| kind(path) != family || (family == Kind::Document && extension(path) != ext));
    if mixed || matches!(family, Kind::Folder | Kind::File) {
        return vec![Operation::new(
            "zip",
            "ZIP",
            "Pack the selection into a ZIP archive",
        )];
    }
    let mut list = Vec::new();
    if mode == Mode::Convert {
        let formats: &[&str] = match family {
            Kind::Image if engines.ffmpeg.is_some() => {
                &["png", "jpg", "webp", "tiff", "bmp", "gif", "avif", "pdf"]
            }
            Kind::Image => &["png", "jpg", "tiff", "bmp", "gif", "pdf"],
            Kind::Audio if engines.ffmpeg.is_some() => {
                &["mp3", "m4a", "wav", "flac", "ogg", "opus", "aiff", "wma"]
            }
            Kind::Video if engines.ffmpeg.is_some() => {
                &["mp4", "mov", "mkv", "webm", "avi", "wmv", "gif", "mp3"]
            }
            Kind::Subtitle => &["srt", "vtt", "txt"],
            Kind::Text => &["txt", "md", "html"],
            Kind::Document if ext == "pdf" && engines.pdfium.is_some() => {
                &["png", "jpg", "txt", "md", "docx", "epub"]
            }
            Kind::Document if ext != "pdf" && engines.office.is_some() => {
                if SHEETS.contains(&ext.as_str()) {
                    &["xlsx", "ods", "csv", "tsv", "pdf"]
                } else if SLIDES.contains(&ext.as_str()) {
                    &["pptx", "odp", "pdf"]
                } else {
                    &["docx", "odt", "rtf", "txt", "html", "pdf", "epub"]
                }
            }
            _ => &[],
        };
        for &format in formats {
            if files.len() != 1 || ext != format {
                list.push(Operation::new(
                    format!("to:{format}"),
                    format.to_ascii_uppercase(),
                    format!("Save a new .{format} copy"),
                ));
            }
        }
    } else {
        match family {
            Kind::Image => {
                add(&mut list, IMAGE_TOOLS);
                if files.len() > 1 {
                    list.push(Operation::new(
                        "collage",
                        "Make collage",
                        "Arrange selected images in a grid",
                    ));
                }
            }
            Kind::Audio | Kind::Video if engines.ffmpeg.is_some() => {
                add(&mut list, MEDIA_TOOLS);
                if family == Kind::Audio {
                    add(&mut list, AUDIO_TOOLS);
                } else {
                    list.extend(
                        VIDEO_TOOLS
                            .iter()
                            .filter(|(id, _, _)| *id != "speed" || engines.ffprobe.is_some())
                            .map(|&(id, label, detail)| Operation::new(id, label, detail)),
                    );
                    if files.len() > 1 && engines.ffprobe.is_some() {
                        list.push(Operation::new(
                            "joinvideo",
                            "Join videos",
                            "Join clips in selection order",
                        ));
                    }
                }
            }
            Kind::Document if ext == "pdf" && engines.pdfium.is_some() => {
                add(&mut list, PDF_TOOLS);
                if files.len() > 1 {
                    list.push(Operation::new(
                        "mergepdf",
                        "Merge PDFs",
                        "Combine PDFs in selection order",
                    ));
                }
            }
            _ => {}
        }
    }
    if family == Kind::Archive && ext == "zip" && files.iter().all(|path| extension(path) == "zip")
    {
        list.push(Operation::new(
            "extract",
            "Extract",
            "Safely unpack into a new folder",
        ));
    }
    if mode == Mode::Tools || list.is_empty() {
        let label = if mode == Mode::Tools {
            "ZIP selection"
        } else {
            "ZIP"
        };
        list.push(Operation::new(
            "zip",
            label,
            "Pack files and folders into a ZIP archive",
        ));
    }
    list
}
