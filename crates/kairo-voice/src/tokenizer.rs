//! Turns Moonshine's token ids back into text. Only decoding is needed,
//! so this reads just the vocabulary from `tokenizer.json` (a LLaMA-style
//! SentencePiece BPE: `▁` is a space, `<0xNN>` a raw byte).

use std::collections::HashMap;

pub struct Tokenizer {
    pieces: Vec<String>,
}

impl Tokenizer {
    pub fn from_json(json: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(json).ok()?;
        let vocab: HashMap<String, usize> = serde_json::from_value(value.get("model")?.get("vocab")?.clone()).ok()?;
        let mut pieces = vec![String::new(); vocab.values().max()? + 1];
        for (piece, id) in vocab {
            pieces[id] = piece;
        }
        Some(Self { pieces })
    }

    pub fn decode(&self, ids: &[i64]) -> String {
        let mut bytes = Vec::new();
        for &id in ids {
            // <unk>, <s>, </s> and the added special tokens past the vocabulary.
            let Some(piece) = usize::try_from(id).ok().filter(|&i| i > 2).and_then(|i| self.pieces.get(i)) else {
                continue;
            };
            match piece.strip_prefix("<0x").and_then(|p| p.strip_suffix('>')).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(byte) => bytes.push(byte),
                None => bytes.extend(piece.replace('▁', " ").into_bytes()),
            }
        }
        let text = String::from_utf8_lossy(&bytes);
        text.strip_prefix(' ').unwrap_or(&text).to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_pieces_bytes_and_skips_specials() {
        let json = r#"{"model":{"vocab":{"<unk>":0,"<s>":1,"</s>":2,"<0xC3>":3,"<0xA9>":4,"▁Hello":5,",":6,"▁caf":7,"▁world":8}}}"#;
        let t = Tokenizer::from_json(json).unwrap();
        assert_eq!(t.decode(&[1, 5, 6, 8, 2]), "Hello, world");
        assert_eq!(t.decode(&[7, 3, 4, 32_005]), "café");
    }
}
