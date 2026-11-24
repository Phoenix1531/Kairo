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
    // (line, strip, space before it): a line too long for the model is read
    // in pieces and joined.
    let strips: Vec<(usize, RgbImage, bool)> = boxes
        .iter()
        .enumerate()
        .flat_map(|(line, rect)| {
            strips(image, rect)
                .into_iter()
                .map(move |(strip, space)| (line, strip, space))
        })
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

    let mut read: Vec<(String, f32)> = vec![(String::new(), 0.0); strips.len()];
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
            read[i] = decode(rows, classes, dict);
        }
    }

    let mut lines: Vec<Option<Line>> = vec![None; boxes.len()];
    let mut pieces = vec![0usize; boxes.len()];
    for ((line, _, space), (text, confidence)) in strips.iter().zip(read) {
        let entry = lines[*line].get_or_insert_with(|| Line {
            text: String::new(),
            rect: boxes[*line],
            confidence: 0.0,
        });
        if *space && !entry.text.is_empty() && !text.is_empty() {
            entry.text.push(' ');
        }
        entry.text.push_str(&text);
        entry.confidence += confidence;
        pieces[*line] += 1;
    }
    for (line, n) in lines.iter_mut().zip(pieces) {
        if let Some(line) = line {
            line.confidence /= n.max(1) as f32;
        }
    }
    Ok(lines.into_iter().flatten().collect())
}

/// The line under `rect`, dark text on light, scaled to the model's height:
/// one strip, or several for a line wider than the model reads (its width
/// limit would otherwise squash the line into garbage). Each comes with
/// whether a space separates it from the piece before.
fn strips(image: &RgbImage, rect: &Rect) -> Vec<(RgbImage, bool)> {
    let x = rect.x.floor().max(0.0) as u32;
    let y = rect.y.floor().max(0.0) as u32;
    let w = (rect.right().ceil() as u32)
        .min(image.width())
        .saturating_sub(x);
    let h = (rect.bottom().ceil() as u32)
        .min(image.height())
        .saturating_sub(y);
    if w < 2 || h < 2 {
        return Vec::new();
    }
    let mut crop = imageops::crop_imm(image, x, y, w, h).to_image();
    // A light-on-dark line inside an otherwise light region (a dark code
    // block on a web page, a selected row) still needs inverting.
    if prep::is_dark(&crop) {
        imageops::invert(&mut crop);
    }
    let scale = HEIGHT as f32 / h as f32;
    let widest = ((MAX_WIDTH as f32 / scale).floor() as u32).max(2);
    pieces(&crop, widest)
        .into_iter()
        .map(|(start, end, space)| {
            let piece = imageops::crop_imm(&crop, start, 0, end - start, h).to_image();
            let width = (((end - start) as f32 * scale).ceil() as u32).clamp(HEIGHT / 4, MAX_WIDTH);
            let strip = imageops::resize(&piece, width, HEIGHT, imageops::FilterType::CatmullRom);
            (strip, space)
        })
        .collect()
}

/// Splits a dark-on-light line into column ranges at most `widest` wide,
/// cutting in the widest gap of each range's last quarter (between words,
/// else between characters). Each range says whether the gap
/// before it is wide enough to be a space.
fn pieces(crop: &RgbImage, widest: u32) -> Vec<(u32, u32, bool)> {
    let (w, h) = crop.dimensions();
    // A column's ink: its darkest pixel.
    let ink: Vec<u8> = (0..w)
        .map(|x| {
            (0..h)
                .map(|y| {
                    let [r, g, b] = crop.get_pixel(x, y).0;
                    255 - ((u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000) as u8
                })
                .max()
                .unwrap_or(0)
        })
        .collect();
    // Gaps between letters vs. between words: a gap clearly wider than the
    // line's typical one is a space.
    const BLANK: u8 = 48;
    let mut gaps = Vec::new();
    let mut run = 0;
    for (x, &i) in ink.iter().enumerate() {
        if i <= BLANK {
            run += 1;
        } else {
            if run > 0 && run < x {
                gaps.push(run);
            }
            run = 0;
        }
    }
    gaps.sort_unstable();
    let typical = gaps.get(gaps.len() / 2).copied().unwrap_or(1);

    let mut out = Vec::new();
    let (mut start, mut space) = (0, false);
    while w - start > widest {
        let end = start + widest;
        let blank = |x: u32| ink[x as usize] <= BLANK;
        let run = |x: u32| {
            let left = (start..x).rev().take_while(|&x| blank(x)).count();
            let right = (x..w).take_while(|&x| blank(x)).count();
            left + right
        };
        // The widest gap (between words, ideally), else the lightest column.
        let cut = (start + widest * 3 / 4..end)
            .max_by_key(|&x| (run(x), u8::MAX - ink[x as usize]))
            .unwrap_or(end);
        let gap = run(cut);
        out.push((start, cut, space));
        space = gap >= (typical * 2).max(3);
        start = cut;
    }
    out.push((start, w, space));
    out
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

    #[test]
    fn long_lines_are_cut_in_gaps() {
        // 20 px tall "words" of 50 px with 4 px letter gaps inside and 12 px
        // gaps between them.
        let (w, h) = (1000u32, 20u32);
        let mut line = RgbImage::from_pixel(w, h, image::Rgb([255, 255, 255]));
        for x in 0..w {
            let in_word = x % 62 < 50;
            let in_letter = (x % 62) % 10 < 6;
            if in_word && in_letter {
                for y in 4..16 {
                    line.put_pixel(x, y, image::Rgb([20, 20, 20]));
                }
            }
        }
        let pieces = pieces(&line, 300);
        assert!(pieces.len() >= 4);
        // Cuts land between the words here (the widest gaps).
        assert!(pieces[1..].iter().all(|p| p.2), "{pieces:?}");
        assert_eq!(pieces[0].0, 0);
        assert_eq!(pieces.last().unwrap().1, w);
        for pair in pieces.windows(2) {
            assert_eq!(pair[0].1, pair[1].0, "pieces are contiguous");
        }
        for &(start, end, _) in &pieces {
            assert!(end - start <= 300);
            if start > 0 {
                assert_eq!(line.get_pixel(start, 10).0, [255, 255, 255], "cut at {start} is in ink");
            }
        }
        // A short line stays whole.
        assert_eq!(super::pieces(&line, 2000), [(0, w, false)]);
    }
}
