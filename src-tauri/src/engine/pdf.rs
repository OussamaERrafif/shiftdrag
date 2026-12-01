use super::{images::save_image, integer, Cancel, Engine, Options};
use anyhow::{anyhow, bail, Context, Result};
use lopdf::Document;
use pdfium_render::prelude::*;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

pub(super) fn library_name() -> &'static str {
    if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    }
}

static PDFIUM: OnceLock<Pdfium> = OnceLock::new();
static INIT: Mutex<()> = Mutex::new(());

fn library(path: &Path) -> Result<&'static Pdfium> {
    let _guard = INIT.lock().unwrap();
    if let Some(library) = PDFIUM.get() {
        return Ok(library);
    }
    let path = std::path::absolute(path)?;
    let binding = Pdfium::bind_to_library(&path)
        .with_context(|| format!("Could not load PDFium from {}", path.display()))?;
    Ok(PDFIUM.get_or_init(|| Pdfium::new(binding)))
}

fn open<'a>(pdfium: &'a Pdfium, path: &Path) -> Result<PdfDocument<'a>> {
    pdfium.load_pdf_from_file(path, None).with_context(|| {
        format!(
            "Could not open {}. Encrypted PDFs may require an unlocked copy.",
            super::filename(path)
        )
    })
}

impl Engine {
    pub(super) fn pdf_operation(
        &self,
        files: &[PathBuf],
        output: &Path,
        id: &str,
        options: &Options,
        cancel: &Cancel,
    ) -> Result<()> {
        let path = self
            .engines
            .pdfium
            .as_deref()
            .ok_or_else(|| anyhow!("Install the local PDFium engine to use PDF tools."))?;
        let pdfium = library(path)?;
        if matches!(id, "compress" | "strip") {
            return rewrite(&files[0], output, id, cancel);
        }
        let source = open(pdfium, &files[0])?;
        match id {
            "to:png" | "to:jpg" => {
                let ext = &id[3..];
                fs::create_dir(output)?;
                for (index, page) in source.pages().iter().enumerate() {
                    cancel.check()?;
                    let width = (f64::from(page.width().value) * 300.0 / 72.0).ceil();
                    let height = (f64::from(page.height().value) * 300.0 / 72.0).ceil();
                    if width < 1.0
                        || height < 1.0
                        || !width.is_finite()
                        || !height.is_finite()
                        || width * height > 100_000_000.0
                    {
                        bail!("Page exceeds the 100 megapixel render limit at 300 DPI or has invalid dimensions.");
                    }
                    let image = page
                        .render_with_config(
                            &PdfRenderConfig::new().set_target_size(width as i32, height as i32),
                        )?
                        .as_image()?;
                    save_image(
                        &image,
                        &output.join(format!("page-{:03}.{ext}", index + 1)),
                        ext,
                        self.preferences.quality,
                    )?;
                }
            }
            "splitpdf" => {
                fs::create_dir(output)?;
                for index in source.pages().as_range() {
                    cancel.check()?;
                    let mut document = pdfium.create_new_pdf()?;
                    document
                        .pages_mut()
                        .copy_page_from_document(&source, index, 0)?;
                    document.save_to_file(&output.join(format!("page-{:03}.pdf", index + 1)))?;
                }
            }
            "mergepdf" => {
                let mut document = pdfium.create_new_pdf()?;
                document.pages_mut().append(&source)?;
                for path in &files[1..] {
                    cancel.check()?;
                    document.pages_mut().append(&open(pdfium, path)?)?;
                }
                document.save_to_file(output)?;
            }
            "organizepdf" => {
                let order = options.get("pages").map_or("", |value| value.trim());
                if order.is_empty() {
                    bail!("Enter page numbers separated by commas, for example 3,1,2.");
                }
                let rotation = integer(options, "rotation", 0);
                let mut document = pdfium.create_new_pdf()?;
                for number in order.split(',') {
                    cancel.check()?;
                    let number: i32 = number
                        .trim()
                        .parse()
                        .context("Enter valid page numbers separated by commas.")?;
                    if !(1..=source.pages().len()).contains(&number) {
                        bail!(
                            "Page {number} does not exist. The document has {} pages.",
                            source.pages().len()
                        );
                    }
                    let index = document.pages().len();
                    document
                        .pages_mut()
                        .copy_page_from_document(&source, number - 1, index)?;
                    if rotation != 0 {
                        let mut page = document.pages().get(index)?;
                        let rotation = (page.rotation()?.as_degrees() as u32 + rotation) % 360;
                        page.set_rotation(match rotation {
                            90 => PdfPageRenderRotation::Degrees90,
                            180 => PdfPageRenderRotation::Degrees180,
                            270 => PdfPageRenderRotation::Degrees270,
                            _ => PdfPageRenderRotation::None,
                        });
                    }
                }
                document.save_to_file(output)?;
            }
            "to:txt" | "to:md" | "to:docx" | "to:epub" => {
                let mut pages = Vec::new();
                for page in source.pages().iter() {
                    cancel.check()?;
                    pages.push(page.text()?.all().replace("\r\n", "\n"));
                }
                if !pages.iter().any(|text| !text.trim().is_empty()) {
                    bail!("This PDF has no selectable text. Export PNG or JPG images for OCR.");
                }
                match id {
                    "to:docx" => docx(&pages, output)?,
                    "to:epub" => epub(&pages, output)?,
                    _ => fs::write(output, pages.join("\n\n"))?,
                }
            }
            _ => bail!("This PDF operation is unavailable."),
        }
        Ok(())
    }
}

fn rewrite(input: &Path, output: &Path, id: &str, cancel: &Cancel) -> Result<()> {
    let mut doc = Document::load(input)?;
    if doc.is_encrypted() {
        bail!("Encrypted PDFs need an unlocked copy before conversion.");
    }
    if id == "strip" {
        doc.trailer.remove(b"Info");
        doc.catalog_mut()?.remove(b"Metadata");
        doc.prune_objects();
    } else {
        let streams = doc
            .page_iter()
            .flat_map(|id| doc.get_page_contents(id))
            .collect::<Vec<_>>();
        for id in streams {
            cancel.check()?;
            doc.get_object_mut(id)?.as_stream_mut()?.compress()?;
        }
    }
    cancel.check()?;
    doc.save(output)?;
    Ok(())
}

fn add(zip: &mut ZipWriter<File>, path: &str, contents: &str) -> Result<()> {
    let compression = if path == "mimetype" {
        CompressionMethod::Stored
    } else {
        CompressionMethod::Deflated
    };
    zip.start_file(
        path,
        SimpleFileOptions::default().compression_method(compression),
    )?;
    zip.write_all(contents.as_bytes())?;
    Ok(())
}

fn xml(value: &str) -> String {
    let value = value.replace(
        |c: char| c.is_control() && c != '\t' || matches!(c, '\u{fffe}' | '\u{ffff}'),
        "\u{fffd}",
    );
    html_escape::encode_text(&value).into_owned()
}

fn docx(pages: &[String], path: &Path) -> Result<()> {
    let mut zip = ZipWriter::new(File::create(path)?);
    add(
        &mut zip,
        "[Content_Types].xml",
        r#"<?xml version="1.0"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
    )?;
    add(
        &mut zip,
        "_rels/.rels",
        r#"<?xml version="1.0"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#,
    )?;
    let mut body = String::new();
    for (index, page) in pages.iter().enumerate() {
        if index > 0 {
            body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
        }
        for line in page.lines() {
            body.push_str(&format!(
                r#"<w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                xml(line)
            ));
        }
    }
    add(
        &mut zip,
        "word/document.xml",
        &format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}<w:sectPr/></w:body></w:document>"#
        ),
    )?;
    zip.finish()?;
    Ok(())
}

fn epub(pages: &[String], path: &Path) -> Result<()> {
    let mut zip = ZipWriter::new(File::create(path)?);
    add(&mut zip, "mimetype", "application/epub+zip")?;
    add(
        &mut zip,
        "META-INF/container.xml",
        r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles>
  <rootfile full-path="content.opf" media-type="application/oebps-package+xml"/>
</rootfiles></container>"#,
    )?;
    add(
        &mut zip,
        "content.opf",
        r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="book">shiftdrag-local-export</dc:identifier>
    <dc:title>Converted document</dc:title><dc:language>en</dc:language>
    <meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="content" href="content.xhtml" media-type="application/xhtml+xml"/>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
  </manifest>
  <spine><itemref idref="content"/></spine>
</package>"#,
    )?;
    let mut body = String::new();
    let mut nav = String::new();
    for (index, page) in pages.iter().enumerate() {
        let number = index + 1;
        body.push_str(&format!(r#"<section id="p{number}">"#));
        for line in page.lines() {
            body.push_str(&format!("<p>{}</p>", xml(line)));
        }
        body.push_str("</section>");
        nav.push_str(&format!(
            r#"<li><a href="content.xhtml#p{number}">Page {number}</a></li>"#
        ));
    }
    add(
        &mut zip,
        "content.xhtml",
        &format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Converted document</title></head><body>{body}</body></html>"#
        ),
    )?;
    add(
        &mut zip,
        "nav.xhtml",
        &format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>Contents</title></head><body>
  <nav epub:type="toc"><ol>{nav}</ol></nav>
</body></html>"#
        ),
    )?;
    zip.finish()?;
    Ok(())
}
