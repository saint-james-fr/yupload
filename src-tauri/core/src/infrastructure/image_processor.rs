use crate::domain::{FitMode, ImageStyle};
use crate::utils::download_image_safely;
use anyhow::{Context, Result};
use base64::{engine::general_purpose, Engine as _};
use image::{imageops, DynamicImage, GenericImageView, ImageDecoder, ImageReader};
use std::io::Cursor;

// Constants matching the TypeScript script
const BLUR_RADIUS: f32 = 12.0;
const BRIGHTNESS_VALUE: f32 = -0.2; // Maps to 0.8 multiplier
const CONTRAST_VALUE: f32 = -5.0;
const MAIN_IMAGE_RATIO: f32 = 1.0 / 2.3;

/// Larger images are downsampled first, for speed.
const MAX_INPUT_DIMENSION: u32 = 1600;

/// The background is blurred at this share of the output size (lower = faster).
const BLUR_SCALE_FACTOR: f32 = 0.4;

/// Loads an image from a local path, an HTTPS address or a data URL (an image the user cropped).
/// The format comes from the content, whatever the extension says, and the picture is turned the
/// way its EXIF orientation asks: phones save every photo sideways.
pub fn load_image(source: &str) -> Result<DynamicImage> {
    let bytes = if source.starts_with("data:") {
        let (_, data) = source.split_once(',').context("Invalid data URL format")?;
        general_purpose::STANDARD.decode(data.trim()).context("Failed to decode the data URL")?
    } else if source.starts_with("http://") || source.starts_with("https://") {
        download_image_safely(source)?
    } else {
        std::fs::read(source).with_context(|| format!("Failed to read image: {source}"))?
    };
    decode(bytes).context("Failed to parse image")
}

fn decode(bytes: Vec<u8>) -> Result<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// Draws the frame of a video. `main` and `background` are sources for [`load_image`].
pub fn render_frame(
    main: Option<&str>,
    background: Option<&str>,
    style: ImageStyle,
    fit_mode: FitMode,
    width: u32,
    height: u32,
) -> Result<DynamicImage> {
    let main = || load_image(main.context("No image provided")?);
    let background = || load_image(background.context("This image style needs a background")?);
    match style {
        ImageStyle::Automatic => create_illustube_style(&main()?, width, height),
        ImageStyle::Fit16x9 => create_fit_16x9(&main()?, width, height, fit_mode),
        ImageStyle::CustomBackground => create_custom_background(&main()?, &background()?, width, height),
        ImageStyle::BackgroundOnly => {
            create_background_canvas(&background()?, width, height).map(DynamicImage::ImageRgba8)
        }
    }
}

/// Fit 16:9: contain (letterbox) or cover (center crop).
fn create_fit_16x9(
    img: &DynamicImage,
    canvas_width: u32,
    canvas_height: u32,
    fit: FitMode,
) -> Result<DynamicImage> {
    let working = downsample_if_needed(img);
    let (w, h) = working.dimensions();
    let target_ratio = canvas_width as f32 / canvas_height as f32;
    let img_ratio = w as f32 / h as f32;

    match fit {
        FitMode::Contain => {
            let (tw, th) = if img_ratio > target_ratio {
                (canvas_width, (canvas_width as f32 / img_ratio) as u32)
            } else {
                ((canvas_height as f32 * img_ratio) as u32, canvas_height)
            };
            let scaled = fast_nearest_resize(&working, tw, th);
            let mut out = image::RgbaImage::new(canvas_width, canvas_height);
            let ox = (canvas_width.saturating_sub(tw)) / 2;
            let oy = (canvas_height.saturating_sub(th)) / 2;
            imageops::overlay(&mut out, &scaled, ox as i64, oy as i64);
            Ok(DynamicImage::ImageRgba8(out))
        }
        FitMode::Cover => {
            let scale = (canvas_width as f32 / w as f32).max(canvas_height as f32 / h as f32);
            let sw = (w as f32 * scale) as u32;
            let sh = (h as f32 * scale) as u32;
            let scaled = fast_nearest_resize(&working, sw, sh);
            let left = (sw.saturating_sub(canvas_width)) / 2;
            let top = (sh.saturating_sub(canvas_height)) / 2;
            let cropped =
                imageops::crop_imm(&scaled, left, top, canvas_width, canvas_height).to_image();
            Ok(DynamicImage::ImageRgba8(cropped))
        }
    }
}

/// Custom background: bg covers canvas, main image centered at MAIN_IMAGE_RATIO.
fn create_custom_background(
    main_img: &DynamicImage,
    bg_img: &DynamicImage,
    canvas_width: u32,
    canvas_height: u32,
) -> Result<DynamicImage> {
    // Reuse the same background placement as background-only variant.
    let mut result = create_background_canvas(bg_img, canvas_width, canvas_height)?;

    // Then overlay the centered main image.
    let working_main = downsample_if_needed(main_img);
    let square_crop = crop_to_square(&working_main)?;
    let main_size = (canvas_width as f32 * MAIN_IMAGE_RATIO) as u32;
    let main_image = fast_nearest_resize(&square_crop, main_size, main_size);
    let mx = (canvas_width - main_size) / 2;
    let my = (canvas_height - main_size) / 2;
    imageops::overlay(&mut result, &main_image, mx as i64, my as i64);
    Ok(DynamicImage::ImageRgba8(result))
}

/// Helper: scale/crop background to cover canvas.
fn create_background_canvas(
    bg_img: &DynamicImage,
    canvas_width: u32,
    canvas_height: u32,
) -> Result<image::RgbaImage> {
    let (bw, bh) = bg_img.dimensions();
    let scale = (canvas_width as f32 / bw as f32).max(canvas_height as f32 / bh as f32);
    let sw = (bw as f32 * scale) as u32;
    let sh = (bh as f32 * scale) as u32;
    let resized_bg = fast_nearest_resize(bg_img, sw, sh);
    let left = (sw.saturating_sub(canvas_width)) / 2;
    let top = (sh.saturating_sub(canvas_height)) / 2;
    let result =
        imageops::crop_imm(&resized_bg, left, top, canvas_width, canvas_height).to_image();
    Ok(result)
}

/// Resizes image using nearest-neighbor interpolation with parallel processing
fn fast_nearest_resize(
    img: &DynamicImage,
    target_width: u32,
    target_height: u32,
) -> DynamicImage {
    use rayon::prelude::*;

    let (src_width, src_height) = img.dimensions();
    let x_ratio = src_width as f32 / target_width as f32;
    let y_ratio = src_height as f32 / target_height as f32;

    let rgba = img.to_rgba8();

    // Process rows in parallel
    let pixels: Vec<u8> = (0..target_height)
        .into_par_iter()
        .flat_map(|y| {
            let src_y = (y as f32 * y_ratio) as u32;
            let mut row = Vec::with_capacity((target_width * 4) as usize);

            for x in 0..target_width {
                let src_x = (x as f32 * x_ratio) as u32;
                let pixel = rgba.get_pixel(src_x, src_y);
                row.extend_from_slice(&pixel.0);
            }
            row
        })
        .collect();

    let img_buf = image::RgbaImage::from_raw(target_width, target_height, pixels)
        .expect("Failed to create resized image");

    DynamicImage::ImageRgba8(img_buf)
}

/// Downsamples large images to fit within MAX_INPUT_DIMENSION
fn downsample_if_needed(img: &DynamicImage) -> DynamicImage {
    let (width, height) = img.dimensions();
    let max_dim = width.max(height);

    if max_dim <= MAX_INPUT_DIMENSION {
        return img.clone();
    }

    let scale = MAX_INPUT_DIMENSION as f32 / max_dim as f32;
    let new_width = (width as f32 * scale) as u32;
    let new_height = (height as f32 * scale) as u32;

    fast_nearest_resize(img, new_width, new_height)
}

/// Creates an Illustube-style image with blurred/darkened background and centered square crop
fn create_illustube_style(
    img: &DynamicImage,
    canvas_width: u32,
    canvas_height: u32,
) -> Result<DynamicImage> {
    // Downsample large images to working size
    let working_img = downsample_if_needed(img);

    // Create blurred/darkened background
    let background = create_background(&working_img, canvas_width, canvas_height)?;

    // Crop to square
    let square_crop = crop_to_square(&working_img)?;

    // Calculate main image size and position
    let main_image_size = (canvas_width as f32 * MAIN_IMAGE_RATIO) as u32;
    let main_image_x = (canvas_width - main_image_size) / 2;
    let main_image_y = (canvas_height - main_image_size) / 2;

    // Resize square crop to target size
    let main_image = fast_nearest_resize(&square_crop, main_image_size, main_image_size);

    // Composite main image onto background
    let mut result = background.to_rgba8();
    imageops::overlay(
        &mut result,
        &main_image,
        main_image_x as i64,
        main_image_y as i64,
    );

    Ok(DynamicImage::ImageRgba8(result))
}

/// Creates a blurred and darkened background that covers the canvas
fn create_background(
    img: &DynamicImage,
    canvas_width: u32,
    canvas_height: u32,
) -> Result<DynamicImage> {
    let (img_width, img_height) = img.dimensions();

    // Process background at reduced resolution
    let blur_width = (canvas_width as f32 * BLUR_SCALE_FACTOR) as u32;
    let blur_height = (canvas_height as f32 * BLUR_SCALE_FACTOR) as u32;

    // Calculate scale to cover the canvas
    let scale_x = blur_width as f32 / img_width as f32;
    let scale_y = blur_height as f32 / img_height as f32;
    let scale = scale_x.max(scale_y);

    let scaled_width = (img_width as f32 * scale) as u32;
    let scaled_height = (img_height as f32 * scale) as u32;

    // Resize to cover blur canvas
    let resized = fast_nearest_resize(img, scaled_width, scaled_height);

    // Center crop to blur canvas size
    let left = (scaled_width.saturating_sub(blur_width)) / 2;
    let top = (scaled_height.saturating_sub(blur_height)) / 2;

    let cropped_buffer =
        imageops::crop_imm(&resized, left, top, blur_width, blur_height).to_image();
    let cropped = DynamicImage::ImageRgba8(cropped_buffer);

    // Apply blur (radius scaled to match resolution)
    let blur_radius = BLUR_RADIUS * BLUR_SCALE_FACTOR;
    let blurred = apply_blur(&cropped, blur_radius)?;

    // Apply brightness and contrast adjustments
    let adjusted =
        apply_brightness_contrast(&blurred, BRIGHTNESS_VALUE, CONTRAST_VALUE)?;

    // Upscale to final canvas size
    let final_bg = fast_nearest_resize(&adjusted, canvas_width, canvas_height);

    Ok(final_bg)
}

/// Crops the image to a centered square
fn crop_to_square(img: &DynamicImage) -> Result<DynamicImage> {
    let (width, height) = img.dimensions();

    if width == height {
        return Ok(img.clone());
    }

    let size = width.min(height);
    let left = (width - size) / 2;
    let top = (height - size) / 2;

    let cropped_buffer = imageops::crop_imm(img, left, top, size, size).to_image();
    Ok(DynamicImage::ImageRgba8(cropped_buffer))
}

/// Applies Gaussian blur to the image
fn apply_blur(img: &DynamicImage, radius: f32) -> Result<DynamicImage> {
    if radius <= 0.0 {
        return Ok(img.clone());
    }

    Ok(img.blur(radius))
}

/// Applies brightness and contrast adjustments using parallel processing
fn apply_brightness_contrast(
    img: &DynamicImage,
    brightness: f32,
    contrast: f32,
) -> Result<DynamicImage> {
    use rayon::prelude::*;

    let brightness_mult = 1.0 + brightness;
    let contrast_mult = 1.0 + (contrast / 100.0);
    let contrast_offset = -(contrast / 2.0);
    let combined_mult = brightness_mult * contrast_mult;

    let mut result = img.to_rgba8();

    // Process rows in parallel
    result
        .enumerate_rows_mut()
        .par_bridge()
        .for_each(|(_y, row)| {
            for (_x, _y, pixel) in row {
                pixel[0] = ((pixel[0] as f32 * combined_mult + contrast_offset)
                    .clamp(0.0, 255.0)) as u8;
                pixel[1] = ((pixel[1] as f32 * combined_mult + contrast_offset)
                    .clamp(0.0, 255.0)) as u8;
                pixel[2] = ((pixel[2] as f32 * combined_mult + contrast_offset)
                    .clamp(0.0, 255.0)) as u8;
            }
        });

    Ok(DynamicImage::ImageRgba8(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgb, RgbImage};

    /// A wide picture, red on the left and blue on the right.
    fn picture(format: ImageFormat) -> Vec<u8> {
        let image = RgbImage::from_fn(64, 32, |x, _| if x < 32 { Rgb([255, 0, 0]) } else { Rgb([0, 0, 255]) });
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn a_sideways_photo_is_turned_upright() {
        let mut jpeg = picture(ImageFormat::Jpeg);
        // An EXIF segment holding one tag: orientation 6, "turn 90 degrees clockwise".
        let exif = [
            0xFF, 0xE1, 0, 34, b'E', b'x', b'i', b'f', 0, 0, b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12,
            0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0,
        ];
        jpeg.splice(2..2, exif);

        let image = decode(jpeg).unwrap();

        assert_eq!(image.dimensions(), (32, 64));
        // What was on the left is now at the top.
        assert!(image.get_pixel(16, 8).0[0] > 200);
    }

    #[test]
    fn the_content_decides_the_format_and_every_style_fills_the_frame() {
        let dir = std::env::temp_dir().join(format!("yupload-frames-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Saved by a browser under the wrong extension.
        let cover = dir.join("cover.jpg");
        std::fs::write(&cover, picture(ImageFormat::Png)).unwrap();
        let cover = cover.to_str();

        for style in
            [ImageStyle::Automatic, ImageStyle::Fit16x9, ImageStyle::CustomBackground, ImageStyle::BackgroundOnly]
        {
            let frame = render_frame(cover, cover, style, FitMode::Cover, 320, 180).unwrap();
            assert_eq!(frame.dimensions(), (320, 180), "{style:?}");
        }
        assert!(render_frame(cover, None, ImageStyle::CustomBackground, FitMode::Cover, 320, 180).is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}
