//! Builds `assets/backdrop.bin` and `assets/satella.ico` from decoded frames.
//!
//! `cargo run --release --example backdrop_pack -- <folder with 000.png…> <delay in ms> <assets folder>`

use anyhow::{Context, Result, ensure};
use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage, imageops, imageops::FilterType};
use std::{env, fs, path::Path};

const SCALE: u32 = 2;
const QUALITY: u8 = 82;
/// Square of the source frame that becomes the icon: left, top, side.
const ICON_AT: [u32; 3] = [360, 72, 128];
const ICON_FRAME: usize = 18;

/// Averages each pixel with neighbours of a similar colour: the dither of the
/// 256-colour source goes away and drawn edges stay.
fn smooth(source: &RgbImage) -> RgbImage {
    let (w, h) = source.dimensions();
    RgbImage::from_fn(w, h, |x, y| {
        let here = source.get_pixel(x, y).0.map(f32::from);
        let mut sum = [0f32; 3];
        let mut total = 0f32;
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let at = source
                    .get_pixel(
                        (x as i32 + dx).clamp(0, w as i32 - 1) as u32,
                        (y as i32 + dy).clamp(0, h as i32 - 1) as u32,
                    )
                    .0
                    .map(f32::from);
                let apart: f32 = here.iter().zip(at).map(|(a, b)| (a - b) * (a - b)).sum();
                let weight = (-((dx * dx + dy * dy) as f32) / 3.2 - apart / 2600.).exp();
                total += weight;
                for (sum, channel) in sum.iter_mut().zip(at) {
                    *sum += channel * weight;
                }
            }
        }
        Rgb(sum.map(|channel| (channel / total).round() as u8))
    })
}

fn jpeg(image: &RgbImage) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY).encode_image(image)?;
    Ok(out)
}

fn icon_image(frame: &RgbImage, side: u32) -> RgbaImage {
    let [left, top, crop] = ICON_AT.map(|v| v * SCALE);
    let cut = imageops::crop_imm(frame, left, top, crop, crop).to_image();
    let filter = if side > crop { FilterType::CatmullRom } else { FilterType::Lanczos3 };
    let cut = imageops::resize(&cut, side, side, filter);
    let radius = side as f32 * 0.2;
    RgbaImage::from_fn(side, side, |x, y| {
        let edge = |v: u32| {
            let v = v as f32 + 0.5;
            (radius - v).max(v - (side as f32 - radius)).max(0.)
        };
        let out = edge(x).hypot(edge(y)) - radius;
        let [r, g, b] = cut.get_pixel(x, y).0;
        Rgba([r, g, b, ((0.5 - out).clamp(0., 1.) * 255.) as u8])
    })
}

/// Windows reads PNG images inside `.ico` files since Vista.
fn icon(frame: &RgbImage) -> Result<Vec<u8>> {
    let sides = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let images = sides
        .iter()
        .map(|side| {
            let mut png = std::io::Cursor::new(Vec::new());
            DynamicImage::ImageRgba8(icon_image(frame, *side)).write_to(&mut png, image::ImageFormat::Png)?;
            Ok(png.into_inner())
        })
        .collect::<Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for value in [0u16, 1, sides.len() as u16] {
        out.extend(value.to_le_bytes());
    }
    let mut at = 6 + 16 * sides.len();
    for (side, png) in sides.iter().zip(&images) {
        out.extend([(side % 256) as u8, (side % 256) as u8, 0, 0]);
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend((png.len() as u32).to_le_bytes());
        out.extend((at as u32).to_le_bytes());
        at += png.len();
    }
    out.extend(images.concat());
    Ok(out)
}

fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    ensure!(args.len() == 3, "usage: <frames folder> <delay in ms> <assets folder>");
    let mut names = fs::read_dir(&args[0])?
        .map(|entry| Ok(entry?.path()))
        .collect::<Result<Vec<_>>>()?;
    names.retain(|path| path.extension().is_some_and(|ext| ext == "png"));
    names.sort();
    let delay: u16 = args[1].parse()?;
    let assets = Path::new(&args[2]);
    let mut frames = Vec::new();
    let mut size = [0u32; 2];
    for (at, name) in names.iter().enumerate() {
        let source = image::open(name)?.to_rgb8();
        let (w, h) = source.dimensions();
        let frame = imageops::resize(&smooth(&source), w * SCALE, h * SCALE, FilterType::CatmullRom);
        size = [frame.width(), frame.height()];
        if at == ICON_FRAME {
            fs::write(assets.join("satella.ico"), icon(&frame)?)?;
            icon_image(&frame, 256).save(assets.join("satella.png"))?;
        }
        frames.push(jpeg(&frame)?);
    }
    // "SFND", frame count, delay, width, height, then one length per frame.
    let mut out = b"SFND".to_vec();
    out.extend(u16::try_from(frames.len())?.to_le_bytes());
    out.extend(delay.to_le_bytes());
    out.extend(size.iter().flat_map(|v| (*v as u16).to_le_bytes()));
    out.extend(frames.iter().flat_map(|frame| (frame.len() as u32).to_le_bytes()));
    out.extend(frames.concat());
    fs::write(assets.join("backdrop.bin"), &out).context("backdrop.bin")?;
    println!("{} frames of {}x{}, {} bytes", frames.len(), size[0], size[1], out.len());
    Ok(())
}
