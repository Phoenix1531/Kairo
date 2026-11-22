//! Text detection: PP-OCRv5's DB model scores every pixel for "inside a text
//! line"; connected regions above a threshold become line boxes.
//!
//! PaddleOCR fits rotated rectangles to the regions. Screen text is
//! horizontal, so axis-aligned boxes are enough and much simpler.

use image::RgbImage;
use ort::session::Session;
use ort::value::Tensor;

use crate::Error;

/// Pixels scoring above this count as text (PaddleOCR's `thresh`).
const PIXEL_THRESHOLD: f32 = 0.3;
/// Regions whose mean score is below this are dropped (`box_thresh`).
const BOX_THRESHOLD: f32 = 0.6;
/// DB predicts shrunken regions; grow them back (`unclip_ratio`).
const UNCLIP_RATIO: f32 = 1.5;
const MIN_SIDE: u32 = 3;
/// Normalisation from the model's `inference.yml`, applied to B, G, R in
/// that order (PaddlePaddle decodes images as BGR).
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center_y(&self) -> f32 {
        self.y + self.h / 2.0
    }

    pub fn scaled(&self, factor: f32) -> Rect {
        Rect {
            x: self.x * factor,
            y: self.y * factor,
            w: self.w * factor,
            h: self.h * factor,
        }
    }
}

pub fn detect(session: &mut Session, image: &RgbImage) -> Result<Vec<Rect>, Error> {
    // The network downsamples by 32, so both sides must be multiples of it.
    let round32 = |v: u32| (v.div_ceil(32) * 32).max(32);
    let (w, h) = (round32(image.width()), round32(image.height()));
    // Pad instead of stretching, so text keeps its proportions.
    let (iw, ih) = (image.width() as usize, image.height() as usize);
    let (w_us, h_us) = (w as usize, h as usize);
    // Padding is the normalised value of a light background.
    let mut data = vec![0f32; 3 * w_us * h_us];
    for c in 0..3 {
        let fill = (1.0 - MEAN[c]) / STD[c];
        data[c * w_us * h_us..(c + 1) * w_us * h_us].fill(fill);
    }
    for (x, y, p) in image.enumerate_pixels() {
        let (x, y) = (x as usize, y as usize);
        // RGB in, BGR planes out.
        for (c, value) in [p.0[2], p.0[1], p.0[0]].into_iter().enumerate() {
            data[c * w_us * h_us + y * w_us + x] = (f32::from(value) / 255.0 - MEAN[c]) / STD[c];
        }
    }
    let input = Tensor::from_array(([1usize, 3, h_us, w_us], data))?;
    let outputs = session.run(ort::inputs![input])?;
    let (shape, probs) = outputs[0].try_extract_tensor::<f32>()?;
    let (out_h, out_w) = (shape[2] as usize, shape[3] as usize);

    let boxes = regions(probs, out_w, out_h)
        .into_iter()
        .filter(|r| r.score >= BOX_THRESHOLD)
        .filter_map(|r| {
            let (bw, bh) = (r.x1 - r.x0 + 1, r.y1 - r.y0 + 1);
            if bw.min(bh) < MIN_SIDE as usize {
                return None;
            }
            // DB's unclip: grow by area × ratio / perimeter.
            let (fw, fh) = (bw as f32, bh as f32);
            let d = fw * fh * UNCLIP_RATIO / (2.0 * (fw + fh));
            let x0 = (r.x0 as f32 - d).max(0.0);
            let y0 = (r.y0 as f32 - d).max(0.0);
            let x1 = (r.x1 as f32 + 1.0 + d).min(iw as f32);
            let y1 = (r.y1 as f32 + 1.0 + d).min(ih as f32);
            (x1 > x0 && y1 > y0).then_some(Rect {
                x: x0,
                y: y0,
                w: x1 - x0,
                h: y1 - y0,
            })
        })
        .collect();
    Ok(boxes)
}

struct Region {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    score: f32,
}

/// 4-connected regions of pixels above [`PIXEL_THRESHOLD`], with their
/// bounding boxes and mean score.
fn regions(probs: &[f32], w: usize, h: usize) -> Vec<Region> {
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if seen[start] || probs[start] <= PIXEL_THRESHOLD {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        let (mut sum, mut count) = (0f32, 0usize);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            sum += probs[i];
            count += 1;
            let mut visit = |j: usize| {
                if !seen[j] && probs[j] > PIXEL_THRESHOLD {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        out.push(Region {
            x0,
            y0,
            x1,
            y1,
            score: sum / count as f32,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_separate_regions() {
        #[rustfmt::skip]
        let probs = [
            0.9, 0.9, 0.0, 0.0, 0.0,
            0.9, 0.9, 0.0, 0.7, 0.7,
            0.0, 0.0, 0.0, 0.7, 0.1,
        ];
        let found = regions(&probs, 5, 3);
        assert_eq!(found.len(), 2);
        assert_eq!(
            (found[0].x0, found[0].y0, found[0].x1, found[0].y1),
            (0, 0, 1, 1)
        );
        assert!((found[0].score - 0.9).abs() < 1e-6);
        assert_eq!(
            (found[1].x0, found[1].y0, found[1].x1, found[1].y1),
            (3, 1, 4, 2)
        );
    }
}
