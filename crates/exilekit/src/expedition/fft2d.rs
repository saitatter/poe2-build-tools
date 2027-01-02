// SPDX-License-Identifier: AGPL-3.0-only
//! Fast 2D FFT helpers using rustfft, shared by Expedition icon matching, wall reading and map tracking.
use rustfft::{FftDirection, FftPlanner, num_complex::Complex};
use std::cell::RefCell;

/// Smallest smooth length >= n (product of 2, 3, 5) for fast FFT.
pub fn fast_len(n: usize) -> usize {
    let mut best = n.next_power_of_two();
    let mut p5 = 1usize;
    while p5 < best {
        let mut p3 = p5;
        while p3 < best {
            let mut v = p3;
            while v < n {
                v *= 2;
            }
            if v < best {
                best = v;
            }
            p3 *= 3;
        }
        p5 *= 5;
    }
    best
}

pub fn rfft2(data: &[f32], src_h: usize, src_w: usize, pad_h: usize, pad_w: usize) -> Vec<Complex<f32>> {
    fft2_of(src_h, src_w, pad_h, pad_w, |at| Complex::new(data[at], 0.0))
}

/// The spectrum of a picture of src_h rows, of which `value` gives the points.
pub fn fft2_of(src_h: usize, src_w: usize, pad_h: usize, pad_w: usize, value: impl Fn(usize) -> Complex<f32>) -> Vec<Complex<f32>> {
    let mut buf = vec![Complex::new(0.0f32, 0.0f32); pad_h * pad_w];
    for y in 0..src_h.min(pad_h) {
        let dst_row = &mut buf[y * pad_w..y * pad_w + src_w.min(pad_w)];
        for (x, d) in dst_row.iter_mut().enumerate() {
            *d = value(y * src_w + x);
        }
    }
    fft2_in_place(&mut buf, pad_h, pad_w, false);
    buf
}

pub fn irfft2_roll(spec: &[Complex<f32>], pad_h: usize, pad_w: usize, roll_y: usize, roll_x: usize, out_h: usize, out_w: usize) -> Vec<f32> {
    irfft2_pair(spec.to_vec(), pad_h, pad_w, (roll_y, roll_x), (out_h, out_w)).0
}

/// The same for the spectrum of a + ib, whose two real pictures a and b cost no more than one.
pub fn irfft2_pair(mut buf: Vec<Complex<f32>>, pad_h: usize, pad_w: usize, roll: (usize, usize), (out_h, out_w): (usize, usize)) -> (Vec<f32>, Vec<f32>) {
    fft2_in_place(&mut buf, pad_h, pad_w, true);
    let scale = 1.0 / (pad_h * pad_w) as f32;
    let (mut real, mut imaginary) = (Vec::with_capacity(out_h * out_w), Vec::with_capacity(out_h * out_w));
    for y in 0..out_h {
        let sy = (y + pad_h - (roll.0 % pad_h)) % pad_h;
        for x in 0..out_w {
            let sx = (x + pad_w - (roll.1 % pad_w)) % pad_w;
            let value = buf[sy * pad_w + sx];
            real.push(value.re * scale);
            imaginary.push(value.im * scale);
        }
    }
    (real, imaginary)
}

/// Columns that are transformed together: one by one, every point of a column would be fetched from the memory anew.
const TOGETHER: usize = 16;

thread_local! {
    static PLANNER: RefCell<FftPlanner<f32>> = RefCell::new(FftPlanner::new());
}

fn fft2_in_place(buf: &mut [Complex<f32>], h: usize, w: usize, inverse: bool) {
    let direction = if inverse { FftDirection::Inverse } else { FftDirection::Forward };
    let (row_fft, col_fft) = PLANNER.with_borrow_mut(|planner| (planner.plan_fft(w, direction), planner.plan_fft(h, direction)));
    let zero = Complex::new(0.0, 0.0);
    let mut scratch = vec![zero; row_fft.get_inplace_scratch_len().max(col_fft.get_inplace_scratch_len())];
    row_fft.process_with_scratch(buf, &mut scratch);
    let mut columns = vec![zero; h * TOGETHER];
    for left in (0..w).step_by(TOGETHER) {
        let many = TOGETHER.min(w - left);
        for (y, row) in buf.chunks_exact(w).enumerate() {
            for (n, value) in row[left..left + many].iter().enumerate() {
                columns[n * h + y] = *value;
            }
        }
        col_fft.process_with_scratch(&mut columns[..many * h], &mut scratch);
        for (y, row) in buf.chunks_exact_mut(w).enumerate() {
            for (n, value) in row[left..left + many].iter_mut().enumerate() {
                *value = columns[n * h + y];
            }
        }
    }
}

/// Reduce an RGB image by factor 2 using 2x2 box averaging (matching PIL's reduce(2)).
pub fn reduce2_rgb(img: &image::RgbImage) -> (usize, usize, Vec<[f32; 3]>) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let mut out = vec![[0.0f32; 3]; nw * nh];
    for y in 0..nh {
        for x in 0..nw {
            let (mut r, mut g, mut b, mut c) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for dy in 0..2 {
                let sy = y * 2 + dy;
                if sy >= h {
                    continue;
                }
                for dx in 0..2 {
                    let sx = x * 2 + dx;
                    if sx >= w {
                        continue;
                    }
                    let p = img.get_pixel(sx as u32, sy as u32).0;
                    r += p[0] as f32;
                    g += p[1] as f32;
                    b += p[2] as f32;
                    c += 1.0;
                }
            }
            out[y * nw + x] = [r / c, g / c, b / c];
        }
    }
    (nh, nw, out)
}

pub fn reduce2_rgb_image(img: &image::RgbImage) -> image::RgbImage {
    let (nh, nw, data) = reduce2_rgb(img);
    let mut out = image::RgbImage::new(nw as u32, nh as u32);
    for y in 0..nh {
        for x in 0..nw {
            let p = data[y * nw + x];
            out.put_pixel(x as u32, y as u32, image::Rgb([p[0].round() as u8, p[1].round() as u8, p[2].round() as u8]));
        }
    }
    out
}
