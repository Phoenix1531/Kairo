//! Screen-specific preprocessing. Screen text is small (often 9–12 px tall),
//! anti-aliased and frequently light on dark; the models expect larger, dark
//! on light text.

use image::{RgbImage, imageops};

/// Longest side the detector sees. Larger costs time without helping.
const MAX_SIDE: f32 = 2560.0;
/// Enlarge small regions up to this factor.
const MAX_UPSCALE: f32 = 2.0;

pub struct Prepared {
    pub image: RgbImage,
    /// `image` pixels per input pixel.
    pub scale: f32,
}

pub fn for_detection(input: &RgbImage) -> Prepared {
    let long = input.width().max(input.height()).max(1) as f32;
    let scale = (MAX_SIDE / long).clamp(1.0, MAX_UPSCALE);
    let mut image = if scale > 1.0 {
        imageops::resize(
            input,
            (input.width() as f32 * scale).round() as u32,
            (input.height() as f32 * scale).round() as u32,
            imageops::FilterType::CatmullRom,
        )
    } else {
        input.clone()
    };
    if is_dark(&image) {
        imageops::invert(&mut image);
    }
    Prepared { image, scale }
}

/// Whether the background is dark: the median luminance is low. Text covers
/// far fewer pixels than background, so the median is the background.
pub fn is_dark(image: &RgbImage) -> bool {
    median_luma(image) < 110
}

fn median_luma(image: &RgbImage) -> u8 {
    let mut histogram = [0u32; 256];
    for p in image.pixels() {
        histogram[luma(p.0) as usize] += 1;
    }
    let half = image.pixels().len() as u32 / 2;
    let mut seen = 0;
    for (value, count) in histogram.iter().enumerate() {
        seen += count;
        if seen > half {
            return value as u8;
        }
    }
    255
}

pub fn luma([r, g, b]: [u8; 3]) -> u8 {
    ((u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverts_dark_backgrounds_and_enlarges_small_regions() {
        let dark = RgbImage::from_pixel(100, 20, image::Rgb([20, 24, 30]));
        let prepared = for_detection(&dark);
        assert_eq!(prepared.scale, 2.0);
        assert_eq!(prepared.image.dimensions(), (200, 40));
        assert!(prepared.image.get_pixel(0, 0).0[0] > 200);

        let light = RgbImage::from_pixel(3000, 100, image::Rgb([250, 250, 250]));
        let prepared = for_detection(&light);
        assert_eq!(prepared.scale, 1.0);
        assert_eq!(prepared.image.get_pixel(0, 0).0, [250, 250, 250]);
    }
}
