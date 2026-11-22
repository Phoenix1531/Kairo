//! Turning recognised lines into text: rows in reading order, boxes on a row
//! joined left to right, indentation kept (for code), and a blank line where
//! the vertical gap shows a paragraph break.

use crate::Line;

/// Joins `lines` into text.
pub fn to_text(lines: &[Line]) -> String {
    let rows = rows(lines);
    if rows.is_empty() {
        return String::new();
    }
    let left = left_margin(&rows);
    let char_width = char_width(lines);
    let pitch = row_pitch(&rows);

    let mut out = String::new();
    let mut previous_top: Option<f32> = None;
    for row in &rows {
        let top = row.iter().map(|l| l.rect.y).fold(f32::INFINITY, f32::min);
        if let Some(previous) = previous_top {
            out.push('\n');
            if let Some(pitch) = pitch
                && top - previous > pitch * 1.6
            {
                out.push('\n');
            }
        }
        previous_top = Some(top);

        // Indentation in character cells, measured from the leftmost row.
        let indent = ((row[0].rect.x - left).max(0.0) / char_width).round() as usize;
        if indent >= 2 {
            out.push_str(&" ".repeat(indent));
        }
        for (i, line) in row.iter().enumerate() {
            if i > 0 {
                let gap = line.rect.x - row[i - 1].rect.right();
                // A wide gap is a column break, not a word space.
                out.push_str(if gap > char_width * 4.0 { "\t" } else { " " });
            }
            out.push_str(line.text.trim());
        }
    }
    out
}

/// Groups lines whose boxes overlap vertically into rows, top to bottom,
/// each sorted left to right.
fn rows(lines: &[Line]) -> Vec<Vec<&Line>> {
    let mut sorted: Vec<&Line> = lines.iter().collect();
    sorted.sort_by(|a, b| a.rect.center_y().total_cmp(&b.rect.center_y()));
    let mut rows: Vec<Vec<&Line>> = Vec::new();
    for line in sorted {
        let joins = rows.last().is_some_and(|row| {
            let (top, bottom) = row.iter().fold((f32::INFINITY, f32::MIN), |(t, b), l| {
                (t.min(l.rect.y), b.max(l.rect.bottom()))
            });
            let overlap = bottom.min(line.rect.bottom()) - top.max(line.rect.y);
            overlap > 0.5 * line.rect.h.min(bottom - top)
        });
        match rows.last_mut() {
            Some(row) if joins => row.push(line),
            _ => rows.push(vec![line]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
    }
    rows
}

/// The left edge rows are indented from. Boxes around one or two characters
/// sit a few pixels off (detection pads small regions differently), so they
/// only count when nothing wider exists.
fn left_margin(rows: &[Vec<&Line>]) -> f32 {
    let lefts = |min_chars: usize| {
        rows.iter()
            .filter(|r| r[0].text.trim().chars().count() >= min_chars)
            .map(|r| r[0].rect.x)
            .fold(f32::INFINITY, f32::min)
    };
    let wide = lefts(3);
    if wide.is_finite() { wide } else { lefts(0) }
}

/// Median width of one character, from box widths and text lengths.
fn char_width(lines: &[Line]) -> f32 {
    let mut widths: Vec<f32> = lines
        .iter()
        .filter_map(|l| {
            let n = l.text.trim().chars().count();
            (n >= 3).then(|| l.rect.w / n as f32)
        })
        .collect();
    median(&mut widths).unwrap_or(8.0).max(1.0)
}

/// Typical distance between the tops of consecutive rows: the lower median,
/// so with few rows a paragraph gap doesn't count as normal spacing.
fn row_pitch(rows: &[Vec<&Line>]) -> Option<f32> {
    let tops: Vec<f32> = rows
        .iter()
        .map(|r| r.iter().map(|l| l.rect.y).fold(f32::INFINITY, f32::min))
        .collect();
    let mut gaps: Vec<f32> = tops.windows(2).map(|w| w[1] - w[0]).collect();
    median(&mut gaps)
}

fn median(values: &mut [f32]) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f32::total_cmp);
    Some(values[(values.len() - 1) / 2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rect;

    fn line(text: &str, x: f32, y: f32) -> Line {
        Line {
            text: text.to_owned(),
            rect: Rect {
                x,
                y,
                w: text.len() as f32 * 10.0,
                h: 20.0,
            },
            confidence: 1.0,
        }
    }

    #[test]
    fn keeps_order_indentation_and_paragraphs() {
        let lines = [
            line("fn main() {", 0.0, 0.0),
            line("}", 0.0, 50.0),
            line("println!(\"hi\");", 40.0, 25.0),
            line("next paragraph", 0.0, 110.0),
        ];
        assert_eq!(
            to_text(&lines),
            "fn main() {\n    println!(\"hi\");\n}\n\nnext paragraph"
        );
    }

    #[test]
    fn joins_boxes_on_one_row() {
        let lines = [line("world", 70.0, 2.0), line("hello", 0.0, 0.0)];
        assert_eq!(to_text(&lines), "hello world");
        let columns = [line("Name", 0.0, 0.0), line("Size", 200.0, 0.0)];
        assert_eq!(to_text(&columns), "Name\tSize");
    }
}
