//! Minimal replacement for the `cv::Mat` subset libcimbar uses: 8-bit, row-major, interleaved channels.
//!
//! Channel order is whatever the caller says it is. The C++ code keeps images in RGB order
//! after `cvtColor(BGR2RGB)`, and so does this port.

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Mat {
    pub cols: usize,
    pub rows: usize,
    pub channels: usize,
    pub data: Vec<u8>,
}

impl Mat {
    /// Zero-filled image.
    pub fn new(cols: usize, rows: usize, channels: usize) -> Self {
        Self { cols, rows, channels, data: vec![0; cols * rows * channels] }
    }

    pub fn from_raw(cols: usize, rows: usize, channels: usize, data: Vec<u8>) -> Self {
        assert_eq!(data.len(), cols * rows * channels, "Mat::from_raw: buffer size mismatch");
        Self { cols, rows, channels, data }
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    fn offset(&self, x: usize, y: usize) -> usize {
        debug_assert!(x < self.cols && y < self.rows);
        (y * self.cols + x) * self.channels
    }

    /// Pixel at column `x`, row `y`.
    pub fn at(&self, x: usize, y: usize) -> &[u8] {
        let o = self.offset(x, y);
        &self.data[o..o + self.channels]
    }

    pub fn at_mut(&mut self, x: usize, y: usize) -> &mut [u8] {
        let o = self.offset(x, y);
        let c = self.channels;
        &mut self.data[o..o + c]
    }

    pub fn row(&self, y: usize) -> &[u8] {
        let n = self.cols * self.channels;
        &self.data[y * n..(y + 1) * n]
    }

    pub fn row_mut(&mut self, y: usize) -> &mut [u8] {
        let n = self.cols * self.channels;
        &mut self.data[y * n..(y + 1) * n]
    }

    /// Copy of the `w` x `h` region at (`x`, `y`). The region must lie inside the image.
    pub fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Mat {
        assert!(x + w <= self.cols && y + h <= self.rows, "Mat::crop out of bounds");
        let mut out = Mat::new(w, h, self.channels);
        let n = w * self.channels;
        for r in 0..h {
            let src = self.offset(x, y + r);
            out.data[r * n..(r + 1) * n].copy_from_slice(&self.data[src..src + n]);
        }
        out
    }

    /// Paste `src` with its top-left corner at (`x`, `y`). Same channel count; `src` must fit.
    pub fn paste(&mut self, src: &Mat, x: usize, y: usize) {
        assert_eq!(self.channels, src.channels);
        assert!(x + src.cols <= self.cols && y + src.rows <= self.rows, "Mat::paste out of bounds");
        let n = src.cols * src.channels;
        for r in 0..src.rows {
            let dst = self.offset(x, y + r);
            self.data[dst..dst + n].copy_from_slice(&src.data[r * n..(r + 1) * n]);
        }
    }
}
