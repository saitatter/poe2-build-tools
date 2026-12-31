// SPDX-License-Identifier: AGPL-3.0-only
//! Fast 2D FFT helpers using rustfft, shared by Expedition icon matching, wall reading and map tracking.
use rustfft::{FftPlanner, num_complex::Complex};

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
    let mut buf = vec![Complex::new(0.0f32, 0.0f32); pad_h * pad_w];
    for y in 0..src_h.min(pad_h) {
        let dst_row = &mut buf[y * pad_w..y * pad_w + src_w.min(pad_w)];
        let src_row = &data[y * src_w..y * src_w + src_w.min(pad_w)];
        for (d, &s) in dst_row.iter_mut().zip(src_row) {
            d.re = s;
        }
    }
    fft2_in_place(&mut buf, pad_h, pad_w, false);
    buf
}

pub fn irfft2_roll(spec: &[Complex<f32>], pad_h: usize, pad_w: usize, roll_y: usize, roll_x: usize, out_h: usize, out_w: usize) -> Vec<f32> {
    let mut buf = spec.to_vec();
    fft2_in_place(&mut buf, pad_h, pad_w, true);
    let scale = 1.0 / (pad_h * pad_w) as f32;
    let mut out = vec![0.0f32; out_h * out_w];
    for y in 0..out_h {
        let sy = (y + pad_h - (roll_y % pad_h)) % pad_h;
        for x in 0..out_w {
            let sx = (x + pad_w - (roll_x % pad_w)) % pad_w;
            out[y * out_w + x] = buf[sy * pad_w + sx].re * scale;
        }
    }
    out
}

fn fft2_in_place(buf: &mut [Complex<f32>], h: usize, w: usize, inverse: bool) {
    let mut planner = FftPlanner::<f32>::new();
    let row_fft = if inverse { planner.plan_fft_inverse(w) } else { planner.plan_fft_forward(w) };
    let col_fft = if inverse { planner.plan_fft_inverse(h) } else { planner.plan_fft_forward(h) };
    let mut scratch = vec![Complex::new(0.0, 0.0); row_fft.get_inplace_scratch_len().max(col_fft.get_inplace_scratch_len())];
    for row in buf.chunks_exact_mut(w) {
        row_fft.process_with_scratch(row, &mut scratch);
    }
    let mut col = vec![Complex::new(0.0, 0.0); h];
    for x in 0..w {
        for y in 0..h {
            col[y] = buf[y * w + x];
        }
        col_fft.process_with_scratch(&mut col, &mut scratch);
        for y in 0..h {
            buf[y * w + x] = col[y];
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
