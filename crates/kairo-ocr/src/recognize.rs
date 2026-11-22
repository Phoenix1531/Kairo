//! Text recognition: PP-OCRv5's recogniser reads a 48 px tall strip left to
//! right and outputs, for each narrow slice, a probability per character
//! (plus "blank"). Greedy CTC decoding collapses that into text.

use image::{RgbImage, imageops};
use ort::session::Session;
use ort::value::Tensor;

use crate::detect::Rect;
use crate::{Error, Line, prep};

const HEIGHT: u32 = 48;
/// The model's dynamic-shape limit, from its `inference.yml`.
const MAX_WIDTH: u32 = 3200;
/// Lines per inference call, at most.
const BATCH: usize = 8;
/// A batch is padded to its widest line, so only lines within this ratio of
/// the narrowest share one; otherwise a short line costs as much as a long one.
const MAX_WIDTH_RATIO: f32 = 1.3;

pub fn recognize(
    session: &mut Session,
    dict: &[String],
    image: &RgbImage,
    boxes: &[Rect],
) -> Result<Vec<Line>, Error> {
    let strips: Vec<(Rect, RgbImage)> = boxes
        .iter()
        .filter_map(|rect| strip(image, rect).map(|s| (*rect, s)))
        .collect();
    let mut order: Vec<usize> = (0..strips.len()).collect();
    order.sort_by_key(|&i| strips[i].1.width());

    let mut batches: Vec<Vec<usize>> = Vec::new();
    for i in order {
        let width = strips[i].1.width() as f32;
        match batches.last_mut() {
            Some(batch)
                if batch.len() < BATCH
                    && width <= strips[batch[0]].1.width() as f32 * MAX_WIDTH_RATIO =>
            {
                batch.push(i)
            }
            _ => batches.push(vec![i]),
        }
    }

    let mut lines: Vec<Option<Line>> = vec![None; strips.len()];
    for chunk in &batches {
        let width = chunk
            .iter()
            .map(|&i| strips[i].1.width())
            .max()
            .unwrap_or(HEIGHT);
        let (n, w, h) = (chunk.len(), width as usize, HEIGHT as usize);
        // Padding is 0 after normalisation: mid grey, as PaddleOCR pads.
        let mut data = vec![0f32; n * 3 * h * w];
        for (b, &i) in chunk.iter().enumerate() {
            for (x, y, p) in strips[i].1.enumerate_pixels() {
                let (x, y) = (x as usize, y as usize);
                for (c, value) in [p.0[2], p.0[1], p.0[0]].into_iter().enumerate() {
                    data[((b * 3 + c) * h + y) * w + x] = f32::from(value) / 127.5 - 1.0;
                }
            }
        }
        let input = Tensor::from_array(([n, 3, h, w], data))?;
        let outputs = session.run(ort::inputs![input])?;
        let (shape, probs) = outputs[0].try_extract_tensor::<f32>()?;
        let (steps, classes) = (shape[1] as usize, shape[2] as usize);
        for (b, &i) in chunk.iter().enumerate() {
            let rows = &probs[b * steps * classes..(b + 1) * steps * classes];
            let (text, confidence) = decode(rows, classes, dict);
            lines[i] = Some(Line {
                text,
                rect: strips[i].0,
                confidence,
            });
        }
    }
    Ok(lines.into_iter().flatten().collect())
}

/// The line under `rect`, dark text on light, scaled to the model's height.
fn strip(image: &RgbImage, rect: &Rect) -> Option<RgbImage> {
    let x = rect.x.floor().max(0.0) as u32;
    let y = rect.y.floor().max(0.0) as u32;
    let w = (rect.right().ceil() as u32)
        .min(image.width())
        .saturating_sub(x);
    let h = (rect.bottom().ceil() as u32)
        .min(image.height())
        .saturating_sub(y);
    if w < 2 || h < 2 {
        return None;
    }
    let mut crop = imageops::crop_imm(image, x, y, w, h).to_image();
    // A light-on-dark line inside an otherwise light region (a dark code
    // block on a web page, a selected row) still needs inverting.
    if prep::is_dark(&crop) {
        imageops::invert(&mut crop);
    }
    let width = ((w as f32 * HEIGHT as f32 / h as f32).ceil() as u32).clamp(HEIGHT / 4, MAX_WIDTH);
    Some(imageops::resize(
        &crop,
        width,
        HEIGHT,
        imageops::FilterType::CatmullRom,
    ))
}

/// Greedy CTC: take the likeliest class per step, merge repeats, drop
/// blanks. Class 0 is blank, `1..=dict.len()` the dictionary, and the one
/// after that a space.
fn decode(rows: &[f32], classes: usize, dict: &[String]) -> (String, f32) {
    let mut text = String::new();
    let (mut sum, mut count) = (0f32, 0usize);
    let mut previous = 0;
    for row in rows.chunks_exact(classes) {
        let (best, p) = row
            .iter()
            .copied()
            .enumerate()
            .fold(
                (0, f32::MIN),
                |acc, (i, p)| if p > acc.1 { (i, p) } else { acc },
            );
        if best != 0 && best != previous {
            match dict.get(best - 1) {
                Some(ch) => text.push_str(ch),
                None => text.push(' '),
            }
            sum += p;
            count += 1;
        }
        previous = best;
    }
    let confidence = if count == 0 { 0.0 } else { sum / count as f32 };
    (text.trim().to_owned(), confidence)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctc_merges_repeats_and_drops_blanks() {
        let dict: Vec<String> = ["h", "e", "l", "o"].map(str::to_owned).to_vec();
        // Classes: 0 blank, 1 h, 2 e, 3 l, 4 o, 5 space.
        let steps = [1, 1, 2, 3, 0, 3, 4, 5, 0];
        let classes = 6;
        let mut rows = vec![0f32; steps.len() * classes];
        for (t, &c) in steps.iter().enumerate() {
            rows[t * classes + c] = 1.0;
        }
        let (text, confidence) = decode(&rows, classes, &dict);
        assert_eq!(text, "hello");
        assert_eq!(confidence, 1.0);
    }
}
