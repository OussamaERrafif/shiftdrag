use super::{args, integer, run_process, Cancel, Engine, Options};
use crate::catalog::extension;
use ab_glyph::FontArc;
use anyhow::{anyhow, bail, Context, Result};
use image::{
    codecs::jpeg::JpegEncoder,
    imageops::{self, FilterType},
    DynamicImage, GenericImageView, ImageFormat, ImageReader, Rgba, RgbaImage,
};
use imageproc::{
    drawing::{draw_filled_rect_mut, draw_text_mut, text_size},
    rect::Rect,
};
use lopdf::{dictionary, Document, Object, Stream};
use std::{
    fs::{self, File},
    io::{BufWriter, Cursor},
    path::{Path, PathBuf},
};

impl Engine {
    pub fn image_preview(&self, path: &Path, cancel: &Cancel) -> Result<(u32, u32, Vec<u8>)> {
        let image = self.decode(path, cancel)?;
        let (width, height) = image.dimensions();
        let mut bytes = Cursor::new(Vec::new());
        let image = if width > 1000 || height > 750 {
            image.thumbnail(1000, 750)
        } else {
            image
        };
        image.write_to(&mut bytes, ImageFormat::Png)?;
        cancel.check()?;
        Ok((width, height, bytes.into_inner()))
    }

    fn decode(&self, path: &Path, cancel: &Cancel) -> Result<DynamicImage> {
        cancel.check()?;
        let failure = match ImageReader::open(path)
            .and_then(ImageReader::with_guessed_format)?
            .decode()
        {
            Ok(image) => return Ok(image),
            Err(error) => error,
        };
        #[cfg(all(windows, feature = "desktop"))]
        if let Ok(image) = crate::windows_native::decode_image(path) {
            return Ok(image);
        }
        if self.engines.ffmpeg.is_none() {
            return Err(failure).context("Could not decode the image");
        }
        let temp = tempfile::tempdir()?;
        let output = temp.path().join("decoded.png");
        let mut arguments = args(&["-nostdin", "-v", "error", "-i"]);
        arguments.push(path.into());
        arguments.extend(args(&["-frames:v", "1"]));
        arguments.push(output.clone().into());
        run_process(self.engines.ffmpeg.as_deref(), &arguments, cancel)?;
        Ok(image::open(output)?)
    }

    pub(super) fn image_operation(
        &self,
        input: &Path,
        output: &Path,
        id: &str,
        options: &Options,
        cancel: &Cancel,
    ) -> Result<()> {
        let ext = extension(output);
        if matches!(ext.as_str(), "webp" | "avif") {
            let mut arguments = args(&["-nostdin", "-v", "error", "-i"]);
            arguments.push(input.into());
            arguments.extend(args(&["-frames:v", "1"]));
            arguments.push(output.into());
            if self.engines.ffmpeg.is_some() {
                return run_process(self.engines.ffmpeg.as_deref(), &arguments, cancel).map(|_| ());
            }
        }
        let source = self.decode(input, cancel)?;
        let (width, height) = source.dimensions();
        let result = match id {
            "resize" => {
                let target = integer(options, "width", 1600).min(width);
                let new_height =
                    ((height as f64 * target as f64 / width as f64).round() as u32).max(1);
                source.resize_exact(target, new_height, FilterType::Lanczos3)
            }
            "half" => source.resize_exact(
                (width / 2).max(1),
                (height / 2).max(1),
                FilterType::Lanczos3,
            ),
            "rotate" => source.rotate90(),
            "rotate180" => source.rotate180(),
            "rotate270" => source.rotate270(),
            "flipx" => source.fliph(),
            "flipy" => source.flipv(),
            "grayscale" => DynamicImage::ImageLuma8(source.to_luma8()),
            "crop" => {
                let x = integer(options, "x", 0);
                let y = integer(options, "y", 0);
                let w = integer(options, "width", width);
                let h = integer(options, "height", height);
                if w == 0 || h == 0 || x.saturating_add(w) > width || y.saturating_add(h) > height {
                    bail!("The crop rectangle must fit within the image.");
                }
                source.crop_imm(x, y, w, h)
            }
            "background" => {
                let color = options.get("color").map_or("#FFFFFF", |value| value.trim());
                let hex = color
                    .strip_prefix('#')
                    .filter(|value| value.len() == 6)
                    .and_then(|value| u32::from_str_radix(value, 16).ok())
                    .ok_or_else(|| anyhow!("Enter a color such as #FFFFFF."))?;
                let [_, r, g, b] = hex.to_be_bytes();
                DynamicImage::ImageRgba8(flatten(&source, Rgba([r, g, b, 255])))
            }
            "watermark" => DynamicImage::ImageRgba8(watermark(source.into_rgba8(), options)?),
            _ => source,
        };
        cancel.check()?;
        let mut quality = self.preferences.quality;
        if id == "compress" {
            quality = quality.min(75);
        }
        save_image(&result, output, &ext, quality)
    }

    pub(super) fn collage(&self, files: &[PathBuf], output: &Path, cancel: &Cancel) -> Result<()> {
        if !(2..=64).contains(&files.len()) {
            bail!("Choose between 2 and 64 images for a collage.");
        }
        let tile = 500;
        let gap = 12;
        let columns = (files.len() as f64).sqrt().ceil() as u32;
        let rows = (files.len() as u32).div_ceil(columns);
        let mut collage = RgbaImage::from_pixel(
            columns * tile + (columns + 1) * gap,
            rows * tile + (rows + 1) * gap,
            Rgba([255; 4]),
        );
        for (i, path) in files.iter().enumerate() {
            let image = self
                .decode(path, cancel)?
                .resize(tile, tile, FilterType::Lanczos3)
                .into_rgba8();
            let x = gap + i as u32 % columns * (tile + gap) + (tile - image.width()) / 2;
            let y = gap + i as u32 / columns * (tile + gap) + (tile - image.height()) / 2;
            imageops::overlay(&mut collage, &image, x.into(), y.into());
        }
        collage.save_with_format(output, ImageFormat::Png)?;
        Ok(())
    }

    pub(super) fn image_pdf(
        &self,
        files: &[PathBuf],
        output: &Path,
        cancel: &Cancel,
    ) -> Result<()> {
        let mut document = Document::with_version("1.4");
        let root = document.new_object_id();
        let mut pages = Vec::new();
        for path in files {
            let image = self.decode(path, cancel)?;
            let mut jpeg = Vec::new();
            let rgb = DynamicImage::ImageRgba8(flatten(&image, Rgba([255; 4]))).into_rgb8();
            JpegEncoder::new_with_quality(&mut jpeg, 92).encode_image(&rgb)?;
            let raster = document.add_object(Stream::new(dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => image.width(),
                "Height" => image.height(), "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            }, jpeg));
            let (w, h) = (image.width() as f32 * 0.75, image.height() as f32 * 0.75);
            let contents = document.add_object(Stream::new(
                dictionary! {},
                format!("q {w} 0 0 {h} 0 0 cm /Im0 Do Q\n").into_bytes(),
            ));
            let page = document.add_object(dictionary! {
                "Type" => "Page", "Parent" => root,
                "MediaBox" => vec![0.into(), 0.into(), w.into(), h.into()],
                "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => raster } },
                "Contents" => contents,
            });
            pages.push(Object::Reference(page));
        }
        document.objects.insert(
            root,
            dictionary! {
                "Type" => "Pages", "Count" => pages.len() as u32, "Kids" => pages,
            }
            .into(),
        );
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
        document.trailer.set("Root", catalog);
        document.save(output)?;
        Ok(())
    }
}

pub(super) fn save_image(
    image: &DynamicImage,
    output: &Path,
    ext: &str,
    quality: u8,
) -> Result<()> {
    if matches!(ext, "jpg" | "jpeg") {
        let rgb = DynamicImage::ImageRgba8(flatten(image, Rgba([255; 4]))).into_rgb8();
        JpegEncoder::new_with_quality(BufWriter::new(File::create(output)?), quality)
            .encode_image(&rgb)?;
    } else {
        let format = ImageFormat::from_extension(ext)
            .ok_or_else(|| anyhow!("Unsupported image format: {ext}"))?;
        if format == ImageFormat::Gif {
            image::codecs::gif::GifEncoder::new(File::create(output)?)
                .encode_frame(image::Frame::new(image.to_rgba8()))?;
        } else {
            image.save_with_format(output, format)?;
        }
    }
    Ok(())
}

fn flatten(image: &DynamicImage, color: Rgba<u8>) -> RgbaImage {
    let mut background = RgbaImage::from_pixel(image.width(), image.height(), color);
    imageops::overlay(&mut background, &image.to_rgba8(), 0, 0);
    background
}

fn watermark(mut image: RgbaImage, options: &Options) -> Result<RgbaImage> {
    let text = options.get("text").map_or("", |value| value.trim());
    if text.is_empty() || text.chars().count() > 200 {
        bail!("Enter 1–200 characters for the watermark.");
    }
    let font = [
        std::env::var_os("WINDIR").map(|root| PathBuf::from(root).join("Fonts/segoeui.ttf")),
        Some(PathBuf::from(
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        )),
    ]
    .into_iter()
    .flatten()
    .find_map(|path| FontArc::try_from_vec(fs::read(path).ok()?).ok())
    .ok_or_else(|| anyhow!("The system watermark font could not be loaded."))?;
    let scale = (image.width() as f32 * 0.035).clamp(12.0, 96.0);
    let text = text.replace(['\n', '\r'], " ");
    let available = image.width().saturating_sub(12);
    let mut shown = text.as_str();
    while text_size(scale, &font, shown).0 > available && !shown.is_empty() {
        shown = &shown[..shown.char_indices().next_back().unwrap().0];
    }
    if shown.is_empty() {
        shown = &text[..text.chars().next().unwrap().len_utf8()];
    }
    let (w, h) = text_size(scale, &font, shown);
    let x = image.width().saturating_sub(w.saturating_add(12)).max(2) as i32;
    let y = image.height().saturating_sub(h.saturating_add(9)).max(2) as i32;
    let mut layer = RgbaImage::new(image.width(), image.height());
    draw_filled_rect_mut(
        &mut layer,
        Rect::at(x - 2, y - 2).of_size(w + 5, h + 5),
        Rgba([0, 0, 0, 125]),
    );
    imageops::overlay(&mut image, &layer, 0, 0);
    layer.fill(0);
    draw_text_mut(
        &mut layer,
        Rgba([255, 255, 255, 235]),
        x,
        y,
        scale,
        &font,
        shown,
    );
    imageops::overlay(&mut image, &layer, 0, 0);
    Ok(image)
}
