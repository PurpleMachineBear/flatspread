//! The per-pixel loops, with NEON on arm64. Callers split the rows between cores.
//! Multiply and add are rounded separately, so every processor gives the same picture.

/// Box-filters sw*sh RGB down to w*h; `dst` receives the rows from y0 on.
pub fn shrink(src: &[u8], sw: usize, sh: usize, dst: &mut [u8], w: usize, h: usize, y0: usize) {
    let y1 = y0 + dst.len() / (w * 3);
    let mut sum = vec![0u16; sw * 3];
    let cut: Vec<usize> = (0..=w).map(|x| x * sw / w).collect();
    for y in y0..y1 {
        let (a, b) = (y * sh / h, (y + 1) * sh / h);
        // 257 rows of 255 fill a u16; the scale never comes near that.
        for (s, &p) in sum.iter_mut().zip(&src[a * sw * 3..(a + 1) * sw * 3]) {
            *s = p as u16;
        }
        for yy in a + 1..b {
            for (s, &p) in sum.iter_mut().zip(&src[yy * sw * 3..(yy + 1) * sw * 3]) {
                *s += p as u16;
            }
        }
        let row = &mut dst[(y - y0) * w * 3..(y - y0 + 1) * w * 3];
        for (x, d) in row.chunks_exact_mut(3).enumerate() {
            let (x0, x1) = (cut[x], cut[x + 1]);
            let (mut r, mut g, mut bl) = (0u32, 0u32, 0u32);
            for p in sum[x0 * 3..x1 * 3].chunks_exact(3) {
                r += p[0] as u32;
                g += p[1] as u32;
                bl += p[2] as u32;
            }
            let n = ((x1 - x0) * (b - a)) as u32;
            d[0] = (r / n) as u8;
            d[1] = (g / n) as u8;
            d[2] = (bl / n) as u8;
        }
    }
}

pub const STEP: usize = 16;

/// Resamples a w-wide page; `dst` receives the rows from y0 on. gx, gy hold source coordinates every STEP pixels.
pub fn render(src: &[u8], sw: usize, sh: usize, dst: &mut [u8], w: usize, y0: usize, gx: &[f32], gy: &[f32], gw: usize) {
    let y1 = y0 + dst.len() / (w * 3);
    let (mx, my) = ((sw - 1) as f32 - 0.001, (sh - 1) as f32 - 0.001);
    for y in y0..y1 {
        let row = &mut dst[(y - y0) * w * 3..(y - y0 + 1) * w * 3];
        let (j, fy) = (y / STEP, (y % STEP) as f32 / STEP as f32);
        for (i, cell) in row.chunks_mut(STEP * 3).enumerate() {
            let g = j * gw + i;
            let mix = |v: &[f32], k: usize| v[k] + (v[k + gw] - v[k]) * fy;
            let (mut px, x1) = (mix(gx, g), mix(gx, g + 1));
            let (mut py, y1) = (mix(gy, g), mix(gy, g + 1));
            let (dx, dy) = ((x1 - px) / STEP as f32, (y1 - py) / STEP as f32);
            #[cfg(target_arch = "aarch64")]
            if cell.len() == STEP * 3 && render16(src, sw, cell, (px, py), (dx, dy), (mx, my)) {
                continue;
            }
            for d in cell.chunks_exact_mut(3) {
                let (sx, sy) = (px.min(mx).max(0.0), py.min(my).max(0.0));
                let (ix, iy) = (sx as usize, sy as usize);
                let (wx, wy) = (((sx - ix as f32) * 256.0) as u32, ((sy - iy as f32) * 256.0) as u32);
                let p = (iy * sw + ix) * 3;
                sample(src, p, p + sw * 3, wx, wy, d);
                px += dx;
                py += dy;
            }
        }
    }
}

/// Sixteen pixels at once, exactly as the loop in `render` makes them one by one. Returns false,
/// with nothing done, where that would read beyond the picture.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn render16(src: &[u8], sw: usize, d: &mut [u8], (mut px, mut py): (f32, f32), (dx, dy): (f32, f32), (mx, my): (f32, f32)) -> bool {
    use std::arch::aarch64::*;
    assert!(d.len() == 48);
    let (mut xs, mut ys) = ([0f32; 16], [0f32; 16]);
    for (x, y) in xs.iter_mut().zip(&mut ys) {
        (*x, *y) = (px, py);
        px += dx;
        py += dy;
    }
    // Four pixels are kept as rrrr gggg bbbb. These find them among two times eight bytes.
    static LEFT: [u8; 16] = [0, 8, 16, 24, 1, 9, 17, 25, 2, 10, 18, 26, 255, 255, 255, 255];
    static RIGHT: [u8; 16] = [3, 11, 19, 27, 4, 12, 20, 28, 5, 13, 21, 29, 255, 255, 255, 255];
    static WOVEN: [u8; 16] = [0, 4, 8, 1, 5, 9, 2, 6, 10, 3, 7, 11, 255, 255, 255, 255];
    // SAFETY: every place read is checked against the length of src first, and 48 bytes are written.
    unsafe {
        let (zero, mx, my) = (vdupq_n_f32(0.0), vdupq_n_f32(mx), vdupq_n_f32(my));
        let mut at = [0u32; 16];
        let (mut kx, mut ky) = ([vdupq_n_u32(0); 4], [vdup_n_u16(0); 4]);
        let mut most = vdupq_n_u32(0);
        for i in 0..4 {
            let sx = vmaxq_f32(vminq_f32(vld1q_f32(xs.as_ptr().add(i * 4)), mx), zero);
            let sy = vmaxq_f32(vminq_f32(vld1q_f32(ys.as_ptr().add(i * 4)), my), zero);
            let (ix, iy) = (vcvtq_u32_f32(sx), vcvtq_u32_f32(sy));
            kx[i] = vcvtq_u32_f32(vmulq_n_f32(vsubq_f32(sx, vcvtq_f32_u32(ix)), 256.0));
            ky[i] = vmovn_u32(vcvtq_u32_f32(vmulq_n_f32(vsubq_f32(sy, vcvtq_f32_u32(iy)), 256.0)));
            let p = vmulq_n_u32(vmlaq_n_u32(ix, iy, sw as u32), 3);
            most = vmaxq_u32(most, p);
            vst1q_u32(at.as_mut_ptr().add(i * 4), p);
        }
        if vmaxvq_u32(most) as usize + sw * 3 + 8 > src.len() {
            return false;
        }
        let kx = vcombine_u8(vmovn_u16(vcombine_u16(vmovn_u32(kx[0]), vmovn_u32(kx[1]))), vmovn_u16(vcombine_u16(vmovn_u32(kx[2]), vmovn_u32(kx[3]))));
        let kx: [u32; 4] = std::mem::transmute(kx);
        let (left, right, woven) = (vld1q_u8(LEFT.as_ptr()), vld1q_u8(RIGHT.as_ptr()), vld1q_u8(WOVEN.as_ptr()));
        let from = src.as_ptr();
        for i in 0..4 {
            let k = vreinterpretq_u8_u32(vdupq_n_u32(kx[i]));
            let line = |from: *const u8| {
                let two = |a: usize| vcombine_u8(vld1_u8(from.add(at[a] as usize)), vld1_u8(from.add(at[a + 1] as usize)));
                let four = uint8x16x2_t(two(i * 4), two(i * 4 + 2));
                let (a, b) = (vqtbl2q_u8(four, left), vqtbl2q_u8(four, right));
                let low = vmlsl_u8(vmlal_u8(vshll_n_u8::<8>(vget_low_u8(a)), vget_low_u8(b), vget_low_u8(k)), vget_low_u8(a), vget_low_u8(k));
                let high = vmlsl_high_u8(vmlal_high_u8(vshll_high_n_u8::<8>(a), b, k), a, k);
                (low, high)
            };
            let ((t, tb), (u, ub)) = (line(from), line(from.add(sw * 3)));
            let (v, w) = (ky[i], vsub_u16(vdup_n_u16(256), ky[i]));
            let mix = |t: uint16x4_t, u: uint16x4_t| vrshrn_n_u32::<16>(vmlal_u16(vmull_u16(t, w), u, v));
            let rg = vcombine_u16(mix(vget_low_u16(t), vget_low_u16(u)), mix(vget_high_u16(t), vget_high_u16(u)));
            let b = mix(vget_low_u16(tb), vget_low_u16(ub));
            let o = vqtbl1q_u8(vcombine_u8(vmovn_u16(rg), vmovn_u16(vcombine_u16(b, b))), woven);
            let to = d.as_mut_ptr().add(i * 12);
            vst1_u8(to, vget_low_u8(o));
            vst1q_lane_u32::<2>(to.add(8) as *mut u32, vreinterpretq_u32_u8(o));
        }
    }
    true
}

#[inline(always)]
fn sample(src: &[u8], p: usize, q: usize, wx: u32, wy: u32, d: &mut [u8]) {
    #[cfg(target_arch = "aarch64")]
    if q + 8 <= src.len() {
        use std::arch::aarch64::*;
        // SAFETY: p < q and q+8 is within src; d is three bytes, written one by one.
        unsafe {
            let k = vdup_n_u8(wx as u8);
            let lerp = |at: usize| {
                let a = vld1_u8(src.as_ptr().add(at));
                let b = vext_u8::<3>(a, a); // the pixel to the right
                vget_low_u16(vmlsl_u8(vmlal_u8(vshll_n_u8::<8>(a), b, k), a, k))
            };
            let (t, u) = (lerp(p), lerp(q));
            let v = vmlal_n_u16(vmull_n_u16(t, (256 - wy) as u16), u, wy as u16);
            let r = vrshrn_n_u32::<16>(v);
            d[0] = vget_lane_u16::<0>(r) as u8;
            d[1] = vget_lane_u16::<1>(r) as u8;
            d[2] = vget_lane_u16::<2>(r) as u8;
        }
        return;
    }
    let (a, b) = (&src[p..p + 6], &src[q..q + 6]);
    for c in 0..3 {
        let t = a[c] as u32 * (256 - wx) + a[c + 3] as u32 * wx;
        let u = b[c] as u32 * (256 - wx) + b[c + 3] as u32 * wx;
        d[c] = ((t * (256 - wy) + u * wy + 32768) >> 16) as u8;
    }
}

/// Whitens one row. inv is 3*fw gains (one run per channel); cell and frac place each pixel
/// between them. lut has 256 entries and stands for 255 beyond them.
pub fn tone(row: &mut [u8], inv: &[f32], fw: usize, cell: &[u32], frac: &[f32], lut: &[u8; 256]) {
    let w = row.len() / 3;
    let mut x = 0;
    while x < w {
        let i = cell[x] as usize;
        // All pixels between the same two gains form one run.
        let mut e = (x + 1).min(w);
        while e < w && cell[e] == cell[x] {
            e += 1;
        }
        let i2 = (i + 1).min(fw - 1);
        let lo = [inv[i], inv[fw + i], inv[2 * fw + i]];
        let up = [inv[i2] - lo[0], inv[fw + i2] - lo[1], inv[2 * fw + i2] - lo[2]];
        #[cfg(target_arch = "aarch64")]
        while x + 16 <= e {
            tone16(&mut row[x * 3..x * 3 + 48], &frac[x..x + 16], &lo, &up, lut);
            x += 16;
        }
        while x < e {
            tone1(&mut row[x * 3..x * 3 + 3], frac[x], &lo, &up, lut);
            x += 1;
        }
    }
}

#[inline(always)]
fn tone1(p: &mut [u8], k: f32, lo: &[f32; 3], up: &[f32; 3], lut: &[u8; 256]) {
    let mut q = [0i32; 3];
    for c in 0..3 {
        q[c] = ((p[c] as f32 * (lo[c] + up[c] * k)) as i32 >> 8).min(511);
    }
    let l = (77 * q[0] + 150 * q[1] + 29 * q[2]) >> 8;
    let d = q[0].max(q[1]).max(q[2]) - q[0].min(q[1]).min(q[2]);
    if d < 48 {
        let k = (d - 16).max(0) * 8;
        for v in &mut q {
            *v = l + (*v - l) * k / 256;
        }
    }
    for c in 0..3 {
        p[c] = lut[q[c].min(255) as usize];
    }
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn tone16(p: &mut [u8], k: &[f32], lo: &[f32; 3], up: &[f32; 3], lut: &[u8; 256]) {
    use std::arch::aarch64::*;
    assert!(p.len() == 48 && k.len() == 16);
    // SAFETY: the lengths were just checked and NEON is always present on aarch64.
    unsafe {
        let px = vld3q_u8(p.as_ptr());
        let k = [vld1q_f32(k.as_ptr()), vld1q_f32(k.as_ptr().add(4)), vld1q_f32(k.as_ptr().add(8)), vld1q_f32(k.as_ptr().add(12))];
        let scale = |v: uint8x16_t, c: usize| {
            let (a, b) = (vmovl_u8(vget_low_u8(v)), vmovl_high_u8(v));
            let one = |v: uint32x4_t, n: usize| {
                let g = vaddq_f32(vdupq_n_f32(lo[c]), vmulq_n_f32(k[n], up[c]));
                vcvtq_u32_f32(vmulq_f32(vcvtq_f32_u32(v), g))
            };
            let join = |a: uint32x4_t, b: uint32x4_t| vminq_u16(vcombine_u16(vqshrn_n_u32::<8>(a), vqshrn_n_u32::<8>(b)), vdupq_n_u16(511));
            [
                join(one(vmovl_u16(vget_low_u16(a)), 0), one(vmovl_high_u16(a), 1)),
                join(one(vmovl_u16(vget_low_u16(b)), 2), one(vmovl_high_u16(b), 3)),
            ]
        };
        let (r, g, b) = (scale(px.0, 0), scale(px.1, 1), scale(px.2, 2));
        let half = |n: usize| {
            let q = [r[n], g[n], b[n]];
            let l0 = vmlal_n_u16(vmlal_n_u16(vmull_n_u16(vget_low_u16(q[0]), 77), vget_low_u16(q[1]), 150), vget_low_u16(q[2]), 29);
            let l1 = vmlal_high_n_u16(vmlal_high_n_u16(vmull_high_n_u16(q[0], 77), q[1], 150), q[2], 29);
            let l = vcombine_u16(vshrn_n_u32::<8>(l0), vshrn_n_u32::<8>(l1));
            let d = vsubq_u16(vmaxq_u16(vmaxq_u16(q[0], q[1]), q[2]), vminq_u16(vminq_u16(q[0], q[1]), q[2]));
            let faint = vcltq_u16(d, vdupq_n_u16(48));
            let m = vreinterpretq_s16_u16(vshlq_n_u16::<3>(vqsubq_u16(d, vdupq_n_u16(16))));
            let mut o = [vdup_n_u8(0); 3];
            for c in 0..3 {
                // Where the tint is faint the product fits 16 bits; elsewhere it is not used.
                let v = vmulq_s16(vreinterpretq_s16_u16(vsubq_u16(q[c], l)), m);
                let v = vaddq_s16(v, vandq_s16(vshrq_n_s16::<15>(v), vdupq_n_s16(255))); // round toward zero
                let near = vaddq_u16(l, vreinterpretq_u16_s16(vshrq_n_s16::<8>(v)));
                o[c] = vqmovn_u16(vbslq_u16(faint, near, q[c]));
            }
            o
        };
        let (a, z) = (half(0), half(1));
        let t: [uint8x16x4_t; 4] = [vld1q_u8_x4(lut.as_ptr()), vld1q_u8_x4(lut.as_ptr().add(64)), vld1q_u8_x4(lut.as_ptr().add(128)), vld1q_u8_x4(lut.as_ptr().add(192))];
        let look = |v: uint8x16_t| {
            let s = vdupq_n_u8(64);
            let v1 = vsubq_u8(v, s);
            let v2 = vsubq_u8(v1, s);
            let v3 = vsubq_u8(v2, s);
            vorrq_u8(vorrq_u8(vqtbl4q_u8(t[0], v), vqtbl4q_u8(t[1], v1)), vorrq_u8(vqtbl4q_u8(t[2], v2), vqtbl4q_u8(t[3], v3)))
        };
        let f = |c: usize| look(vcombine_u8(a[c], z[c]));
        vst3q_u8(p.as_mut_ptr(), uint8x16x3_t(f(0), f(1), f(2)));
    }
}

/// How light two rows of pixels are, two by two, times a gain in 1/65536 for the sum of 16: green
/// counts twice.
pub fn halve(a: &[u8], b: &[u8], gain: &[u16], out: &mut [u8]) {
    let n = out.len().min(gain.len()).min(a.len() / 6).min(b.len() / 6);
    #[allow(unused_mut)]
    let mut x = 0;
    #[cfg(target_arch = "aarch64")]
    while x + 8 <= n {
        use std::arch::aarch64::*;
        let (a, b, gain, out) = (&a[x * 6..x * 6 + 48], &b[x * 6..x * 6 + 48], &gain[x..x + 8], &mut out[x..x + 8]);
        // SAFETY: the slices just taken are as long as what is read and written, and NEON is
        // always present on aarch64.
        unsafe {
            let (a, b, gain) = (vld3q_u8(a.as_ptr()), vld3q_u8(b.as_ptr()), vld1q_u16(gain.as_ptr()));
            let two = |a: uint8x16_t, b: uint8x16_t| vpadalq_u8(vpaddlq_u8(a), b);
            let sum = vaddq_u16(vaddq_u16(two(a.0, b.0), two(a.2, b.2)), vshlq_n_u16::<1>(two(a.1, b.1)));
            let lo = vshrn_n_u32::<16>(vmull_u16(vget_low_u16(sum), vget_low_u16(gain)));
            let hi = vshrn_n_u32::<16>(vmull_high_u16(sum, gain));
            vst1_u8(out.as_mut_ptr(), vqmovn_u16(vcombine_u16(lo, hi)));
        }
        x += 8;
    }
    for x in x..n {
        let sum: u32 = [a, b].iter().map(|r| &r[x * 6..x * 6 + 6]).map(|p| p[0] as u32 + p[3] as u32 + p[2] as u32 + p[5] as u32 + 2 * (p[1] as u32 + p[4] as u32)).sum();
        out[x] = (sum * gain[x] as u32 >> 16).min(255) as u8;
    }
}

/// Counts the pixels in which any channel is darker than 190.
#[inline]
pub fn marks(p: &[u8]) -> u32 {
    #[cfg(target_arch = "aarch64")]
    if p.len() == 48 {
        use std::arch::aarch64::*;
        // SAFETY: the length was just checked and NEON is always present on aarch64.
        return unsafe {
            let v = vld3q_u8(p.as_ptr());
            let dark = vcltq_u8(vminq_u8(vminq_u8(v.0, v.1), v.2), vdupq_n_u8(190));
            vaddvq_u8(vshrq_n_u8::<7>(dark)) as u32
        };
    }
    p.chunks_exact(3).map(|p| (p[0].min(p[1]).min(p[2]) < 190) as u32).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::tests::Rand;

    /// The vector loops give the same pixels as the plain ones that other processors run.
    #[test]
    fn every_processor_gives_the_same_picture() {
        let mut r = Rand(5);
        let mut some = |n: usize, faint: bool| -> Vec<u8> {
            (0..n).flat_map(|_| { let v = r.below(256); [0; 3].map(|_| if faint { (v + r.below(60)).min(255) as u8 } else { r.below(256) as u8 }) }).collect()
        };
        let lut: [u8; 256] = std::array::from_fn(|i| (i * 7 % 256) as u8);
        for faint in [false, true] {
            // One run of 16 at a time against the same pixels one by one.
            let row = some(4096, faint);
            let (inv, frac): (Vec<f32>, Vec<f32>) = ((0..6).map(|i| 230.0 + 37.0 * i as f32).collect(), (0..4096).map(|i| (i % 97) as f32 / 97.0).collect());
            let (mut a, mut b) = (row.clone(), row.clone());
            tone(&mut a, &inv, 2, &[0; 4096], &frac, &lut);
            b.chunks_exact_mut(3).zip(&frac).for_each(|(p, &k)| tone(p, &inv, 2, &[0], &[k], &lut));
            assert!(a == b, "tones differ at pixel {:?}", a.iter().zip(&b).position(|(a, b)| a != b).map(|i| i / 3));
            for p in row.chunks_exact(48) {
                assert_eq!(marks(p), p.chunks_exact(3).map(marks).sum::<u32>());
            }
        }
        let (a, b, gain) = (some(2000, false), some(2000, true), (0..1000).map(|i| (i * 65) as u16).collect::<Vec<_>>());
        let (mut all, mut each) = (vec![0; 1000], vec![0; 1000]);
        halve(&a, &b, &gain, &mut all);
        each.iter_mut().enumerate().for_each(|(i, o)| halve(&a[i * 6..], &b[i * 6..], &gain[i..], std::slice::from_mut(o)));
        assert!(all == each && all.contains(&255));
        // At the very end of a picture there is no room for a vector.
        let src = some(4, false);
        for k in 0..65536 {
            let (mut a, mut b) = ([0; 3], [0; 3]);
            let mut long = src.clone();
            long.extend([0; 2]);
            sample(&long, 0, 6, k % 256, k / 256, &mut a);
            sample(&src, 0, 6, k % 256, k / 256, &mut b);
            assert_eq!(a, b, "{src:?} {k}");
        }
    }
}
