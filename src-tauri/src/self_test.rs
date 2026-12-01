use crate::{
    catalog::{self, Engines, Mode},
    engine::{run_process, Cancel, Engine, Options},
    files,
    preferences::Preferences,
    wheel::{self, ShortcutGate, Wheel},
};
use anyhow::{bail, ensure, Context, Result};
use image::{GenericImageView, Rgba, RgbaImage};
use lopdf::{dictionary, Document, Object, Stream};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

struct Fixture {
    root: PathBuf,
    engine: Engine,
}

impl Fixture {
    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn image(&self) -> Result<PathBuf> {
        let path = self.path("sample with space & café.png");
        if !path.exists() {
            RgbaImage::from_fn(80, 60, |x, _| {
                if x < 40 {
                    Rgba([240, 180, 100, 255])
                } else {
                    Rgba([45, 90, 240, 180])
                }
            })
            .save(&path)?;
        }
        Ok(path)
    }

    fn sample(&self, name: &str, contents: &str) -> Result<PathBuf> {
        let path = self.path(name);
        fs::write(&path, contents)?;
        Ok(path)
    }

    fn run(&self, files: &[PathBuf], id: &str, options: &[(&str, &str)]) -> Result<PathBuf> {
        let options = options
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        let result = self
            .engine
            .execute(files, id, &options, &Cancel::default(), |_| {});
        if let Some(error) = result.error {
            bail!("{id} failed: {error}");
        }
        ensure!(
            result.outputs.len() == 1,
            "{id} must produce exactly one output"
        );
        Ok(result.outputs[0].clone())
    }

    fn one(&self, file: &Path, id: &str, options: &[(&str, &str)]) -> Result<PathBuf> {
        self.run(&[file.to_owned()], id, options)
    }

    fn media(&self, probe: bool, args: Vec<OsString>) -> Result<String> {
        let engines = &self.engine.engines;
        run_process(
            if probe {
                engines.ffprobe.as_deref()
            } else {
                engines.ffmpeg.as_deref()
            },
            &args,
            &Cancel::default(),
        )
    }

    fn wave(&self) -> Result<PathBuf> {
        let path = self.path("tone.wav");
        if !path.exists() {
            let mut out = File::create(&path)?;
            out.write_all(b"RIFF")?;
            out.write_all(&16036u32.to_le_bytes())?;
            out.write_all(b"WAVEfmt ")?;
            out.write_all(&16u32.to_le_bytes())?;
            for value in [1u16, 1, 8000, 0, 16000, 0, 2, 16] {
                out.write_all(&value.to_le_bytes())?;
            }
            out.write_all(b"data")?;
            out.write_all(&16000u32.to_le_bytes())?;
            for i in 0..8000 {
                let sample =
                    (5000.0 * (f64::from(i) * std::f64::consts::TAU * 440.0 / 8000.0).sin()) as i16;
                out.write_all(&sample.to_le_bytes())?;
            }
        }
        Ok(path)
    }

    fn video(&self, audio: bool) -> Result<PathBuf> {
        let path = self.path(if audio {
            "with audio.mp4"
        } else {
            "silent.mp4"
        });
        if !path.exists() {
            let mut args = arguments(&[
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=orange:s=160x120:d=1.2:r=10",
            ]);
            if audio {
                args.extend(arguments(&[
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=1.2",
                    "-c:a",
                    "aac",
                ]));
            }
            args.extend(arguments(&["-c:v", "libx264", "-pix_fmt", "yuv420p"]));
            args.push(path.clone().into());
            self.media(false, args)?;
        }
        Ok(path)
    }

    fn probe(&self, path: &Path, select: &str, entries: &str) -> Result<String> {
        let mut args = arguments(&[
            "-v",
            "error",
            "-select_streams",
            select,
            "-show_entries",
            entries,
            "-of",
            "csv=p=0",
        ]);
        args.push(path.into());
        self.media(true, args)
    }

    fn pdf(&self) -> Result<PathBuf> {
        let path = self.path("readable.pdf");
        if !path.exists() {
            let mut doc = Document::with_version("1.4");
            let pages = doc.new_object_id();
            let font = doc.add_object(
                dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
            );
            let stream = doc.add_object(Stream::new(
                dictionary! {},
                b"BT /F1 10 Tf 10 50 Td (ShiftDrag local test) Tj ET\n".to_vec(),
            ));
            let page = doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 144.into(), 96.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } }, "Contents" => stream,
            });
            doc.objects.insert(pages, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::Reference(page)] }.into());
            let xml = doc.add_object(Stream::new(
                dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
                b"<test>private tags</test>".to_vec(),
            ));
            let root = doc.add_object(
                dictionary! { "Type" => "Catalog", "Pages" => pages, "Metadata" => xml },
            );
            let info =
                doc.add_object(dictionary! { "Author" => Object::string_literal("Test Author") });
            doc.trailer.set("Root", root);
            doc.trailer.set("Info", info);
            doc.save(&path)?;
        }
        Ok(path)
    }
}

fn arguments(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

fn no_stages(dir: &Path) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        ensure!(
            !entry?
                .file_name()
                .to_string_lossy()
                .starts_with(".shiftdrag-"),
            "A temporary stage was left behind"
        );
    }
    Ok(())
}

fn wheel_shortcuts(f: &Fixture) -> Result<()> {
    let mut gate = ShortcutGate::default();
    ensure!(gate.accept(160, true));
    for _ in 0..100 {
        ensure!(!gate.accept(160, true));
    }
    ensure!(!gate.accept(160, false) && gate.accept(160, true));
    let mut wheel = Wheel::new(
        Mode::Tools,
        vec![f.image()?, f.image()?],
        true,
        true,
        0,
        &f.engine.engines,
    );
    ensure!(wheel.pages() == 2 && wheel.current().len() == 8);
    for _ in 0..100 {
        ensure!(!wheel.update_mode(Mode::Tools, &f.engine.engines));
    }
    ensure!(wheel.revision == 0);
    ensure!(wheel.change_page(-1) && wheel.page == 1 && wheel.current().len() == 8);
    ensure!(wheel.update_mode(Mode::Actions, &f.engine.engines) && wheel.page == 0);
    ensure!(wheel.current().len() == 6 && wheel::hit(190.0, 190.0, 8).is_none());
    ensure!(wheel::hit(190.0, 67.0, 8) == Some(0) && wheel::hit(313.0, 190.0, 8) == Some(2));
    Ok(())
}

fn selection_catalog(f: &Fixture) -> Result<()> {
    let engines = &f.engine.engines;
    let files = vec![f.image()?, f.root.clone()];
    ensure!(catalog::operations(&files, Mode::Actions, engines).len() == 6);
    ensure!(
        catalog::operations(
            &[f.path("doc.pdf"), f.path("doc.docx")],
            Mode::Convert,
            engines
        )[0]
        .id == "zip"
    );
    ensure!(
        catalog::operations(&[f.path("doc.pdf")], Mode::Convert, &Engines::default())[0].id
            == "zip"
    );
    ensure!(!catalog::operations(&[f.image()?], Mode::Convert, engines)
        .iter()
        .any(|op| op.id == "to:png"));
    Ok(())
}

fn preference_migration(f: &Fixture) -> Result<()> {
    fs::write(
        f.path("settings.json"),
        r#"{"Enabled":false,"FFmpeg":"","LibreOffice":"","OutputFolder":"","Quality":91}"#,
    )?;
    let mut prefs = Preferences::load(&f.root);
    ensure!(
        !prefs.enabled && prefs.glass && prefs.video_preset == "veryfast" && prefs.quality == 91
    );
    prefs.output_folder = f.root.to_string_lossy().into_owned();
    prefs.validate()?;
    prefs.save(&f.root)?;
    ensure!(Preferences::load(&f.root).output_folder == prefs.output_folder);
    prefs.quality = 0;
    ensure!(prefs.validate().is_err());
    Ok(())
}

fn image_conversion(f: &Fixture) -> Result<()> {
    let input = f.image()?;
    for ext in ["jpg", "tiff", "bmp", "gif", "png"] {
        let path = f.one(&input, &format!("to:{ext}"), &[])?;
        ensure!(image::image_dimensions(path)? == (80, 60));
    }
    let compressed = f.one(&input, "compress", &[])?;
    ensure!(image::image_dimensions(compressed)? == (80, 60));
    ensure!(input.is_file());
    let (width, height, preview) = f.engine.image_preview(&input, &Cancel::default())?;
    ensure!(
        (width, height) == (80, 60) && image::load_from_memory(&preview)?.dimensions() == (80, 60)
    );
    Ok(())
}

fn image_geometry(f: &Fixture) -> Result<()> {
    let input = f.image()?;
    for (id, opts, size) in [
        ("resize", &[("width", "40")][..], (40, 30)),
        (
            "crop",
            &[("x", "5"), ("y", "7"), ("width", "20"), ("height", "15")][..],
            (20, 15),
        ),
        ("rotate", &[][..], (60, 80)),
        ("rotate270", &[][..], (60, 80)),
        ("half", &[][..], (40, 30)),
        ("rotate180", &[][..], (80, 60)),
        ("flipy", &[][..], (80, 60)),
    ] {
        ensure!(
            image::image_dimensions(f.one(&input, id, opts)?)? == size,
            "{id}"
        );
    }
    let flip = image::open(f.one(&input, "flipx", &[])?)?;
    ensure!(flip.get_pixel(0, 0) == Rgba([45, 90, 240, 180]));
    ensure!(f.one(&input, "crop", &[("width", "9999")]).is_err());
    no_stages(&f.root)
}

fn image_style(f: &Fixture) -> Result<()> {
    let input = f.image()?;
    let transparent = f.path("transparent.png");
    RgbaImage::new(2, 1).save(&transparent)?;
    let background = image::open(f.one(&transparent, "background", &[("color", "#0000FF")])?)?;
    ensure!(background.get_pixel(1, 0) == Rgba([0, 0, 255, 255]));
    let gray = image::open(f.one(&input, "grayscale", &[])?)?.get_pixel(0, 0);
    ensure!(gray[0] == gray[1] && gray[1] == gray[2]);
    let mark = image::open(f.one(&input, "watermark", &[("text", "Test")])?)?;
    ensure!(mark.dimensions() == (80, 60) && mark.to_rgba8() != image::open(&input)?.to_rgba8());
    let collage = f.run(&[input.clone(), input], "collage", &[])?;
    ensure!(image::image_dimensions(collage)? == (1036, 524));
    Ok(())
}

fn metadata_and_image_pdf(f: &Fixture) -> Result<()> {
    let input = f.image()?;
    let jpg = f.one(&input, "to:jpg", &[])?;
    let data = fs::read(&jpg)?;
    let author = b"ShiftDrag Test Author";
    let mut tagged = vec![0xff, 0xd8, 0xff, 0xfe, 0, (author.len() + 2) as u8];
    tagged.extend_from_slice(author);
    tagged.extend_from_slice(&data[2..]);
    let path = f.path("tagged.jpg");
    fs::write(&path, tagged)?;
    let result = fs::read(f.one(&path, "strip", &[])?)?;
    ensure!(!result.windows(author.len()).any(|window| window == author));
    let pdf = f.run(&[input.clone(), input], "to:pdf", &[])?;
    ensure!(Document::load(pdf)?.get_pages().len() == 2);
    Ok(())
}

fn safe_publication(f: &Fixture) -> Result<()> {
    let input = f.image()?;
    let original = fs::read(&input)?;
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| f.one(&input, "to:jpg", &[]));
        let b = scope.spawn(|| f.one(&input, "to:jpg", &[]));
        (a.join().unwrap(), b.join().unwrap())
    });
    ensure!(a? != b? && original == fs::read(&input)?);
    let canceled = Cancel::default();
    canceled.cancel();
    let result = f.engine.execute(
        std::slice::from_ref(&input),
        "to:bmp",
        &Options::new(),
        &canceled,
        |_| {},
    );
    ensure!(result.canceled && result.outputs.is_empty());
    let cancel = Cancel::default();
    let result = f.engine.execute(
        &[input.clone(), input],
        "to:jpg",
        &Options::new(),
        &cancel,
        |progress| {
            if progress.starts_with("Processing 2") {
                cancel.cancel();
            }
        },
    );
    ensure!(result.canceled && result.outputs.len() == 1 && result.outputs[0].exists());
    let good = f.image()?;
    let bad = f.sample("broken.png", "invalid")?;
    let result = f.engine.execute(
        &[good, bad],
        "rotate",
        &Options::new(),
        &Cancel::default(),
        |_| {},
    );
    ensure!(!result.canceled && result.error.is_some() && result.outputs.len() == 1);
    no_stages(&f.root)
}

fn text_conversion(f: &Fixture) -> Result<()> {
    let input = f.sample("notes.txt", "<hello> & café")?;
    let html = f.one(&input, "to:html", &[])?;
    ensure!(fs::read_to_string(&html)?.contains("&lt;hello&gt; &amp; café"));
    let htm = f.sample(
        "notes.htm",
        "<style>hide</style><script>hide</script><p>&lt;hello&gt; &amp; café</p>",
    )?;
    ensure!(fs::read_to_string(f.one(&htm, "to:txt", &[])?)? == "<hello> & café");
    let utf16 = f.path("wide.md");
    let bytes = [0xff, 0xfe]
        .into_iter()
        .chain("café".encode_utf16().flat_map(u16::to_le_bytes))
        .collect::<Vec<_>>();
    fs::write(&utf16, bytes)?;
    ensure!(fs::read_to_string(f.one(&utf16, "to:txt", &[])?)? == "café");
    let srt = f.sample("captions.srt", "1\r\n00:00:01,000 --> 00:00:03,500\r\nHello world\r\n\r\n2\r\n00:00:04,000 --> 00:00:05,000\r\nSecond line\r\n")?;
    let vtt = f.one(&srt, "to:vtt", &[])?;
    let text = fs::read_to_string(&vtt)?;
    ensure!(text.starts_with("WEBVTT") && text.contains("00:00:01.000 --> 00:00:03.500"));
    ensure!(
        fs::read_to_string(f.one(&vtt, "to:srt", &[])?)?.contains("00:00:01,000 --> 00:00:03,500")
    );
    let short = f.sample(
        "short.vtt",
        "WEBVTT\n\n00:01.000 --> 00:04.000 align:start\n<i>Hi</i>\n",
    )?;
    ensure!(fs::read_to_string(f.one(&short, "to:srt", &[])?)?
        .contains("00:00:01,000 --> 00:00:04,000"));
    ensure!(fs::read_to_string(f.one(&short, "to:txt", &[])?)? == "Hi\n");
    Ok(())
}

fn zip_safety(f: &Fixture) -> Result<()> {
    let image = f.image()?;
    let empty = f.path("empty.folder");
    fs::create_dir(&empty)?;
    let zip = f.run(&[image.clone(), empty], "zip", &[])?;
    let unpack = f.one(&zip, "extract", &[])?;
    ensure!(fs::read(unpack.join(image.file_name().unwrap()))? == fs::read(image)?);
    ensure!(unpack.join("empty.folder").is_dir());
    for name in [
        "../escaped.txt",
        "folder/.. /escaped.txt",
        "C:/escaped.txt",
        "folder\\CON.txt",
        "folder/../escape.txt",
    ] {
        let path = f.path("unsafe.zip");
        let mut zip = ZipWriter::new(File::create(&path)?);
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(b"unsafe")?;
        zip.finish()?;
        ensure!(
            f.one(&path, "extract", &[]).is_err(),
            "{name} must be rejected"
        );
        ensure!(!f.path("escaped.txt").exists());
        no_stages(&f.root)?;
    }
    Ok(())
}

fn file_transfer(f: &Fixture) -> Result<()> {
    let folder = f.path("destination");
    fs::create_dir(&folder)?;
    let original = f.sample("source.txt", "untouched")?;
    let copy = files::transfer(std::slice::from_ref(&original), &folder, false)?;
    ensure!(original.is_file() && fs::read_to_string(&copy[0])? == "untouched");
    let next = f.sample("another.txt", "moved")?;
    ensure!(files::transfer(&[next.clone(), original.clone()], &folder, true).is_err());
    ensure!(next.is_file() && original.is_file());
    let moved = files::transfer(std::slice::from_ref(&next), &folder, true)?;
    ensure!(!next.exists() && fs::read_to_string(&moved[0])? == "moved");
    let root = f.path("tree");
    fs::create_dir_all(root.join("sub"))?;
    ensure!(files::transfer(std::slice::from_ref(&root), &root.join("sub"), true).is_err());
    ensure!(files::transfer(&[root], &folder, false)?[0]
        .join("sub")
        .is_dir());
    no_stages(&folder)
}

fn pdf_render(f: &Fixture) -> Result<()> {
    let input = f.pdf()?;
    for ext in ["png", "jpg"] {
        let rendered = f.one(&input, &format!("to:{ext}"), &[])?;
        let page = rendered.join(format!("page-001.{ext}"));
        ensure!(image::image_dimensions(&page)? == (600, 400));
        let crop = f.one(&page, "crop", &[("width", "300"), ("height", "200")])?;
        ensure!(image::image_dimensions(crop)? == (300, 200));
    }
    Ok(())
}

fn package_entry(path: &Path, entry: &str) -> Result<String> {
    let mut archive = ZipArchive::new(File::open(path)?)?;
    let mut text = String::new();
    archive.by_name(entry)?.read_to_string(&mut text)?;
    Ok(text)
}

fn pdf_text(f: &Fixture) -> Result<()> {
    let input = f.pdf()?;
    for ext in ["txt", "md"] {
        ensure!(
            fs::read_to_string(f.one(&input, &format!("to:{ext}"), &[])?)?
                .contains("ShiftDrag local test")
        );
    }
    let docx = f.one(&input, "to:docx", &[])?;
    ensure!(package_entry(&docx, "word/document.xml")?.contains("ShiftDrag local test"));
    let epub = f.one(&input, "to:epub", &[])?;
    ensure!(package_entry(&epub, "content.xhtml")?.contains("ShiftDrag local test"));
    ensure!(package_entry(&epub, "nav.xhtml")?.contains("content.xhtml#p1"));
    ensure!(package_entry(&epub, "mimetype")? == "application/epub+zip");
    Ok(())
}

fn pdf_pages(f: &Fixture) -> Result<()> {
    let input = f.pdf()?;
    let merged = f.run(&[input.clone(), input.clone()], "mergepdf", &[])?;
    ensure!(Document::load(&merged)?.get_pages().len() == 2);
    let split = f.one(&merged, "splitpdf", &[])?;
    ensure!(fs::read_dir(&split)?.count() == 2);
    ensure!(
        Document::load(split.join("page-002.pdf"))?
            .get_pages()
            .len()
            == 1
    );
    let organized = f.one(
        &input,
        "organizepdf",
        &[("pages", "1,1"), ("rotation", "90")],
    )?;
    let doc = Document::load(organized)?;
    let pages = doc.get_pages();
    ensure!(pages.len() == 2);
    for page in pages.values() {
        ensure!(doc.get_dictionary(*page)?.get(b"Rotate")?.as_i64()? == 90);
    }
    ensure!(f.one(&input, "organizepdf", &[("pages", "999")]).is_err());
    no_stages(&f.root)
}

fn pdf_rewrite(f: &Fixture) -> Result<()> {
    let input = f.pdf()?;
    for id in ["compress", "strip"] {
        let output = f.one(&input, id, &[])?;
        ensure!(
            fs::read_to_string(f.one(&output, "to:txt", &[])?)?.contains("ShiftDrag local test")
        );
        if id == "strip" {
            let doc = Document::load(output)?;
            ensure!(!doc.trailer.has(b"Info") && !doc.catalog()?.has(b"Metadata"));
        }
    }
    Ok(())
}

fn audio_tools(f: &Fixture) -> Result<()> {
    let wave = f.wave()?;
    for ext in ["mp3", "m4a", "wav", "flac", "ogg", "opus", "aiff", "wma"] {
        let converted = f.one(&wave, &format!("to:{ext}"), &[])?;
        ensure!(fs::metadata(converted)?.len() > 100);
    }
    for (id, options) in [
        ("compress", &[][..]),
        ("strip", &[][..]),
        ("normalize", &[][..]),
        ("visualize", &[][..]),
        ("trim", &[("start", "0.2"), ("duration", "0.4")][..]),
        ("bleep", &[("start", "0.2"), ("duration", "0.4")][..]),
        ("channels", &[("channels", "2")][..]),
    ] {
        let output = f.one(&wave, id, options)?;
        ensure!(fs::metadata(&output)?.len() > 100, "{id}");
        if id == "channels" {
            ensure!(f.probe(&output, "a:0", "stream=channels")? == "2");
        }
    }
    Ok(())
}

fn extra_image_codecs(f: &Fixture) -> Result<()> {
    let input = f.image()?;
    for ext in ["webp", "avif"] {
        let output = f.one(&input, &format!("to:{ext}"), &[])?;
        ensure!(f.probe(&output, "v:0", "stream=width,height")? == "80,60");
    }
    Ok(())
}

fn video_conversion(f: &Fixture) -> Result<()> {
    let video = f.video(true)?;
    for ext in ["mp4", "mov", "mkv", "webm", "avi", "wmv", "gif", "mp3"] {
        let output = f.one(&video, &format!("to:{ext}"), &[])?;
        ensure!(fs::metadata(output)?.len() > 100, "{ext}");
    }
    ensure!(image::image_dimensions(f.one(&video, "frame", &[("start", "0.2")])?)? == (160, 120));
    let audio = f.one(&video, "audio", &[])?;
    ensure!(!f.probe(&audio, "a:0", "stream=codec_name")?.is_empty());
    let cropped = f.one(
        &video,
        "cropvideo",
        &[("x", "10"), ("y", "10"), ("width", "100"), ("height", "80")],
    )?;
    ensure!(f.probe(&cropped, "v:0", "stream=width,height")? == "100,80");
    let redacted = f.one(
        &video,
        "redactvideo",
        &[("x", "0"), ("y", "0"), ("width", "20"), ("height", "20")],
    )?;
    let frame = image::open(f.one(&redacted, "frame", &[])?)?;
    ensure!(frame.get_pixel(10, 10)[0] < 40 && frame.get_pixel(80, 80)[0] > 150);
    Ok(())
}

fn video_streams(f: &Fixture) -> Result<()> {
    let video = f.video(true)?;
    let muted = f.one(&video, "mute", &[])?;
    let hashes = |path: &Path| {
        let mut args = arguments(&[
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "packet=data_hash",
            "-show_data_hash",
            "sha256",
            "-of",
            "csv=p=0",
        ]);
        args.push(path.into());
        f.media(true, args)
    };
    ensure!(!f.probe(&video, "a:0", "stream=index")?.is_empty());
    ensure!(f.probe(&muted, "a:0", "stream=index")?.is_empty());
    let original = hashes(&video)?;
    ensure!(!original.is_empty() && original == hashes(&muted)?);
    ensure!(original == hashes(&f.one(&video, "strip", &[])?)?);
    Ok(())
}

fn video_timeline(f: &Fixture) -> Result<()> {
    let silent = f.video(false)?;
    let audible = f.video(true)?;
    for (input, audio) in [(&silent, false), (&audible, true)] {
        let output = f.one(input, "speed", &[("speed", "1.5")])?;
        ensure!(fs::metadata(&output)?.len() > 100);
        ensure!(f.probe(&output, "a:0", "stream=index")?.is_empty() != audio);
    }
    let clips = f.one(&silent, "splitvideo", &[("duration", "0.5")])?;
    ensure!(fs::read_dir(clips)?.count() >= 2);
    let joined = f.run(&[audible, silent], "joinvideo", &[])?;
    ensure!(f.probe(&joined, "v:0", "stream=width,height")? == "160,120");
    ensure!(!f.probe(&joined, "a:0", "stream=index")?.is_empty());
    Ok(())
}

fn office_documents(f: &Fixture) -> Result<()> {
    let doc = f.sample("note.rtf", r"{\rtf1\ansi ShiftDrag local office test}")?;
    let docx = f.one(&doc, "to:docx", &[])?;
    ensure!(package_entry(&docx, "word/document.xml")?.contains("ShiftDrag local office test"));
    let result = f.one(&docx, "to:pdf", &[])?;
    ensure!(Document::load(&result)?.get_pages().len() == 1);
    let sheet = f.sample("sheet.csv", "Name,Count\nShiftDrag,3\n")?;
    let xlsx = f.one(&sheet, "to:xlsx", &[])?;
    ensure!(package_entry(&xlsx, "xl/worksheets/sheet1.xml")?.contains("3"));
    let tsv = f.one(&xlsx, "to:tsv", &[])?;
    ensure!(fs::read_to_string(tsv)?.contains("ShiftDrag\t3"));
    let slides = f.path("slides.odp");
    let mut archive = ZipWriter::new(File::create(&slides)?);
    for (name, content) in [
        (
            "mimetype",
            "application/vnd.oasis.opendocument.presentation",
        ),
        (
            "META-INF/manifest.xml",
            r#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.presentation"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#,
        ),
        (
            "content.xml",
            r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" office:version="1.2"><office:body><office:presentation><draw:page draw:name="Slide 1"/></office:presentation></office:body></office:document-content>"#,
        ),
    ] {
        archive.start_file(
            name,
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )?;
        archive.write_all(content.as_bytes())?;
    }
    archive.finish()?;
    let pptx = f.one(&slides, "to:pptx", &[])?;
    ensure!(package_entry(&pptx, "ppt/slides/slide1.xml")?.contains("<p:sld"));
    Ok(())
}

type Check = (&'static str, &'static str, fn(&Fixture) -> Result<()>);
const CHECKS: &[Check] = &[
    (
        "core",
        "Shortcut repeats, mode idempotence, geometry, paging, and center cancel",
        wheel_shortcuts,
    ),
    (
        "core",
        "Context-sensitive catalog and mixed selections",
        selection_catalog,
    ),
    (
        "core",
        "Legacy preferences load and persist",
        preference_migration,
    ),
    (
        "core",
        "Readable image formats, compression, and crop preview",
        image_conversion,
    ),
    (
        "core",
        "Resize, exact crop, rotation, both flips, and invalid crop cleanup",
        image_geometry,
    ),
    (
        "core",
        "Background, grayscale, watermark, and collage",
        image_style,
    ),
    (
        "core",
        "Image metadata removal and multi-page image PDF",
        metadata_and_image_pdf,
    ),
    (
        "core",
        "Concurrent filenames, cancellation, and completed batch outputs",
        safe_publication,
    ),
    (
        "core",
        "Unicode text, HTML escaping, and subtitle cue timing",
        text_conversion,
    ),
    (
        "core",
        "ZIP round trip and unsafe entry rejection",
        zip_safety,
    ),
    (
        "core",
        "Folder copy, move, collisions, and nested destination checks",
        file_transfer,
    ),
    (
        "pdf",
        "Every PDF page rendered at 300 DPI and ready for crop",
        pdf_render,
    ),
    (
        "pdf",
        "PDF selectable text, Markdown, DOCX, and EPUB packages",
        pdf_text,
    ),
    (
        "pdf",
        "PDF merge, split, duplicate, rotation, and invalid page cleanup",
        pdf_pages,
    ),
    (
        "pdf",
        "PDF metadata stripping and readable compression",
        pdf_rewrite,
    ),
    (
        "media",
        "Audio formats, trim, compress, normalize, stereo, bleep, and waveform",
        audio_tools,
    ),
    ("media", "WebP and AVIF export", extra_image_codecs),
    (
        "media",
        "Video conversions, frame and audio extraction, crop, and redaction",
        video_conversion,
    ),
    (
        "media",
        "Fast mute and strip preserve compressed video packet hashes",
        video_streams,
    ),
    (
        "media",
        "Silent and audible speed, split, and ordered join",
        video_timeline,
    ),
    (
        "office",
        "LibreOffice document, spreadsheet, TSV, and presentation conversions",
        office_documents,
    ),
];

fn suite(root: &Path) -> Result<(String, bool)> {
    let mut locations = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../build")];
    if let Some(parent) = std::env::current_exe()?.parent() {
        locations.insert(0, parent.to_owned());
    }
    let prefs = Preferences {
        libre_office: std::env::var("SHIFTDRAG_TEST_OFFICE").unwrap_or_default(),
        ..Preferences::default()
    };
    let engine = Engine::new(prefs, &locations);
    let required = std::env::var("SHIFTDRAG_REQUIRE_ENGINES").unwrap_or_default();
    let mut report = String::new();
    let (mut passed, mut failed, mut skipped) = (0, 0, 0);
    for (index, &(group, name, check)) in CHECKS.iter().enumerate() {
        let available = match group {
            "pdf" => engine.engines.pdfium.is_some(),
            "media" => engine.engines.ffmpeg.is_some() && engine.engines.ffprobe.is_some(),
            "office" => engine.engines.office.is_some(),
            _ => true,
        };
        let line = if available {
            let root = root.join(format!("{:02}-{group}", index + 1));
            fs::create_dir_all(&root)?;
            match check(&Fixture {
                root,
                engine: engine.clone(),
            }) {
                Ok(()) => {
                    passed += 1;
                    format!("PASS  {name}")
                }
                Err(error) => {
                    failed += 1;
                    format!("FAIL  {name}\n      {error:#}")
                }
            }
        } else if required.split(',').any(|required| required.trim() == group) {
            failed += 1;
            format!("FAIL  {name} ({group} engine unavailable)")
        } else {
            skipped += 1;
            format!("SKIP  {name} ({group} engine unavailable)")
        };
        report.push_str(&line);
        report.push('\n');
    }
    report.push_str(&format!(
        "\n{passed} passed; {failed} failed; {skipped} skipped.\n"
    ));
    Ok((report, failed == 0))
}

pub fn main() -> i32 {
    let result = (|| {
        let results = std::env::var_os("SHIFTDRAG_TEST_RESULTS")
            .map(PathBuf::from)
            .unwrap_or(std::env::current_dir()?.join("test-results"));
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
        let output = results.join(stamp.to_string());
        fs::create_dir_all(&output).context("Could not create the self-test output folder")?;
        let (report, passed) = suite(&output)?;
        fs::write(results.join("latest.txt"), &report)?;
        print!("{report}");
        Ok::<_, anyhow::Error>(passed)
    })();
    match result {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(error) => {
            eprintln!("{error:#}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn functional_regressions() {
        let temp = tempfile::tempdir().unwrap();
        let (report, passed) = super::suite(temp.path()).unwrap();
        println!("{report}");
        assert!(passed, "{report}");
    }
}
