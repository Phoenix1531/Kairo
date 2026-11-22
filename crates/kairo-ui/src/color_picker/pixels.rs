//! CPU-side copy of the captured screen for exact pixel reads.

use gtk::prelude::*;
use gtk::{gdk, glib};
use kairo_color::Rgb;

pub struct Pixels {
    pub width: i32,
    pub height: i32,
    stride: usize,
    data: glib::Bytes,
}

const BYTES_PER_PIXEL: usize = 4;

impl Pixels {
    pub fn from_texture(texture: &gdk::Texture) -> Self {
        let mut downloader = gdk::TextureDownloader::new(texture);
        downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
        let (data, stride) = downloader.download_bytes();
        Self {
            width: texture.width(),
            height: texture.height(),
            stride,
            data,
        }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        (0..self.width).contains(&x) && (0..self.height).contains(&y)
    }

    pub fn get(&self, x: i32, y: i32) -> Option<Rgb> {
        if !self.contains(x, y) {
            return None;
        }
        let offset = y as usize * self.stride + x as usize * BYTES_PER_PIXEL;
        let px = self.data.get(offset..offset + 3)?;
        Some(Rgb::new(px[0], px[1], px[2]))
    }

    /// A texture of the given rectangle, for showing one monitor's part of a
    /// multi-monitor capture. The rectangle is clamped to the image.
    pub fn crop(&self, x: i32, y: i32, width: i32, height: i32) -> gdk::Texture {
        let x = x.clamp(0, self.width - 1);
        let y = y.clamp(0, self.height - 1);
        let width = width.clamp(1, self.width - x);
        let height = height.clamp(1, self.height - y);
        let row_len = width as usize * BYTES_PER_PIXEL;
        let mut out = Vec::with_capacity(row_len * height as usize);
        for row in y..y + height {
            let start = row as usize * self.stride + x as usize * BYTES_PER_PIXEL;
            out.extend_from_slice(&self.data[start..start + row_len]);
        }
        gdk::MemoryTexture::new(
            width,
            height,
            gdk::MemoryFormat::R8g8b8a8,
            &glib::Bytes::from_owned(out),
            row_len,
        )
        .upcast()
    }
}
