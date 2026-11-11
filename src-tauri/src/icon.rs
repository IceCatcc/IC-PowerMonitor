//! 托盘图标光栅化。
//!
//! 托盘图标在 Windows 上是 16/20/24/32 像素，直接画会糊。这里先用 4 倍超采样
//! 绘制，再 box-filter 降采样，得到干净边缘，且不引入任何图形库依赖。

use crate::settings::TrayStyle;

const SIZE: usize = 32;
const SS: usize = 4;
const W: usize = SIZE * SS;

pub struct IconSpec {
    pub level: Option<u8>,
    pub charging: bool,
    pub style: TrayStyle,
    pub show_percent: bool,
}

pub fn render(spec: &IconSpec) -> tauri::image::Image<'static> {
    let mut buf = vec![0u8; W * W * 4];
    let color = level_color(spec.level, spec.charging);

    match spec.level {
        None => {
            // 未知电量：空心环 + 中心点
            draw_ring(&mut buf, 13.6, 3.2, [110, 122, 140, 255], 0.0, 360.0);
            draw_dot(&mut buf, SIZE as f32 / 2.0, SIZE as f32 / 2.0, 2.4, [110, 122, 140, 255]);
        }
        Some(level) => {
            let pct = level.min(100) as f32;
            match spec.style {
                TrayStyle::Ring => {
                    draw_ring(&mut buf, 13.6, 3.2, [58, 66, 80, 255], 0.0, 360.0);
                    if spec.charging {
                        draw_ring(&mut buf, 13.6, 3.2, color, 0.0, 360.0);
                    } else {
                        draw_ring(&mut buf, 13.6, 3.2, color, 0.0, 360.0 * pct / 100.0);
                    }
                    if spec.show_percent {
                        draw_text(&mut buf, &format!("{}", level.min(99)), 12.0, color);
                    }
                }
                TrayStyle::Number => {
                    draw_text(&mut buf, &format!("{}", level.min(99)), 20.0, color);
                }
                TrayStyle::Bar => {
                    draw_battery(&mut buf, pct, color);
                }
            }
        }
    }

    let rgba = downsample(&buf);
    tauri::image::Image::new_owned(rgba, SIZE as u32, SIZE as u32)
}

fn level_color(level: Option<u8>, charging: bool) -> [u8; 4] {
    if charging {
        return [56, 189, 248, 255];
    }
    match level {
        None => [148, 163, 184, 255],
        Some(l) if l >= 60 => [74, 222, 128, 255],
        Some(l) if l >= 30 => [251, 191, 36, 255],
        Some(_) => [248, 113, 113, 255],
    }
}

/// 角度以 12 点方向为 0，顺时针递增。`radius` 是外半径（逻辑像素，画布 32）。
fn draw_ring(buf: &mut [u8], radius: f32, thickness: f32, color: [u8; 4], start: f32, sweep: f32) {
    if sweep <= 0.0 {
        return;
    }
    let center = SIZE as f32 / 2.0 * SS as f32;
    let r_out = radius * SS as f32;
    let r_in = (radius - thickness).max(0.5) * SS as f32;
    let r_mid = (r_out + r_in) / 2.0;
    let half = ((r_out - r_in) / 2.0).max(0.5);
    // 抗锯齿带宽必须小于环宽的一半，否则环会被自身过渡吃掉
    let aa = (1.2 * SS as f32).min(half * 0.55);

    let lo = (center - r_out - aa).max(0.0) as usize;
    let hi = (center + r_out + aa).min(W as f32) as usize;

    for y in lo..hi {
        for x in lo..hi {
            let dx = x as f32 + 0.5 - center;
            let dy = y as f32 + 0.5 - center;
            let d = (dx * dx + dy * dy).sqrt();

            // 到环中线的距离决定覆盖度
            let d_ring = (d - r_mid).abs();
            let mut a = smoothstep(half + aa, half - aa, d_ring);
            if a <= 0.001 {
                continue;
            }

            // 角度裁剪 + 端点软化
            let mut ang = dy.atan2(dx).to_degrees() + 90.0;
            if ang < 0.0 {
                ang += 360.0;
            }
            let delta = (ang - start).rem_euclid(360.0);
            let end_soft = 4.0;
            let ang_a = if delta <= sweep {
                let d_end = sweep - delta;
                (d_end / end_soft).min(1.0)
            } else {
                0.0
            };
            a *= ang_a;
            if a <= 0.001 {
                continue;
            }

            let idx = (y * W + x) * 4;
            buf[idx] = blend(buf[idx], color[0], a);
            buf[idx + 1] = blend(buf[idx + 1], color[1], a);
            buf[idx + 2] = blend(buf[idx + 2], color[2], a);
            let na = (buf[idx + 3] as f32 + (255.0 - buf[idx + 3] as f32) * a) as u8;
            buf[idx + 3] = na;
        }
    }
}

fn draw_dot(buf: &mut [u8], cx: f32, cy: f32, r: f32, color: [u8; 4]) {
    let cx = cx * SS as f32;
    let cy = cy * SS as f32;
    let rr = r * SS as f32;
    let aa = 1.5 * SS as f32;
    let x0 = ((cx - rr - aa).max(0.0)) as usize;
    let x1 = ((cx + rr + aa).min(W as f32)) as usize;
    let y0 = ((cy - rr - aa).max(0.0)) as usize;
    let y1 = ((cy + rr + aa).min(W as f32)) as usize;
    for y in y0..y1 {
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt();
            let a = smoothstep(rr + aa, rr - aa, d);
            if a <= 0.001 {
                continue;
            }
            put(buf, x, y, color, a);
        }
    }
}

fn draw_battery(buf: &mut [u8], pct: f32, color: [u8; 4]) {
    let body_w = 17.0;
    let body_h = 11.0;
    let x = (SIZE as f32 - body_w) / 2.0 - 1.0;
    let y = (SIZE as f32 - body_h) / 2.0;

    // 外壳
    stroke_rect(buf, x, y, body_w, body_h, 1.6, [120, 132, 150, 255]);
    // 正极
    let cap_x = x + body_w + 0.8;
    let cap_h = 4.0;
    fill_rect(buf, cap_x, y + (body_h - cap_h) / 2.0, 1.8, cap_h, [120, 132, 150, 255]);

    // 内部填充
    let pad = 2.2;
    let inner_w = (body_w - pad * 2.0) * (pct / 100.0);
    if inner_w > 0.5 {
        fill_rect(buf, x + pad, y + pad, inner_w, body_h - pad * 2.0, color);
    }
}

fn fill_rect(buf: &mut [u8], x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
    let x0 = (x * SS as f32).max(0.0) as usize;
    let y0 = (y * SS as f32).max(0.0) as usize;
    let x1 = (((x + w) * SS as f32).min(W as f32)) as usize;
    let y1 = (((y + h) * SS as f32).min(W as f32)) as usize;
    for yy in y0..y1 {
        for xx in x0..x1 {
            put(buf, xx, yy, color, 1.0);
        }
    }
}

fn stroke_rect(buf: &mut [u8], x: f32, y: f32, w: f32, h: f32, t: f32, color: [u8; 4]) {
    fill_rect(buf, x, y, w, t, color);
    fill_rect(buf, x, y + h - t, w, t, color);
    fill_rect(buf, x, y, t, h, color);
    fill_rect(buf, x + w - t, y, t, h, color);
}

fn put(buf: &mut [u8], x: usize, y: usize, color: [u8; 4], a: f32) {
    if x >= W || y >= W {
        return;
    }
    let idx = (y * W + x) * 4;
    buf[idx] = blend(buf[idx], color[0], a);
    buf[idx + 1] = blend(buf[idx + 1], color[1], a);
    buf[idx + 2] = blend(buf[idx + 2], color[2], a);
    buf[idx + 3] = (buf[idx + 3] as f32 + (255.0 - buf[idx + 3] as f32) * a) as u8;
}

fn blend(dst: u8, src: u8, a: f32) -> u8 {
    (dst as f32 + (src as f32 - dst as f32) * a.clamp(0.0, 1.0)) as u8
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge0 == edge1 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---- 5x7 点阵数字 ----

const GLYPHS: [[&str; 7]; 10] = [
    ["01110", "10001", "10011", "10101", "11001", "10001", "01110"], // 0
    ["00100", "01100", "00100", "00100", "00100", "00100", "01110"], // 1
    ["01110", "10001", "00001", "00010", "00100", "01000", "11111"], // 2
    ["11111", "00010", "00100", "00010", "00001", "10001", "01110"], // 3
    ["00010", "00110", "01010", "10010", "11111", "00010", "00010"], // 4
    ["11111", "10000", "11110", "00001", "00001", "10001", "01110"], // 5
    ["00110", "01000", "10000", "11110", "10001", "10001", "01110"], // 6
    ["11111", "00001", "00010", "00100", "01000", "01000", "01000"], // 7
    ["01110", "10001", "10001", "01110", "10001", "10001", "01110"], // 8
    ["01110", "10001", "10001", "01111", "00001", "00010", "01100"], // 9
];

/// 以 `height`（逻辑像素）为字高，水平垂直居中绘制数字。
fn draw_text(buf: &mut [u8], text: &str, height: f32, color: [u8; 4]) {
    let chars: Vec<usize> = text
        .chars()
        .filter_map(|c| c.to_digit(10).map(|d| d as usize))
        .collect();
    if chars.is_empty() {
        return;
    }
    // 5 列宽 + 1 列间距
    let cols = chars.len() * 6 - 1;
    let px = height / 7.0;
    let total_w = cols as f32 * px;
    let x0 = (SIZE as f32 - total_w) / 2.0;
    let y0 = (SIZE as f32 - height) / 2.0;

    for (i, d) in chars.iter().enumerate() {
        let glyph = GLYPHS[*d];
        for (row, line) in glyph.iter().enumerate() {
            for (col, ch) in line.chars().enumerate() {
                if ch == '1' {
                    let rx = x0 + (i * 6 + col) as f32 * px;
                    let ry = y0 + row as f32 * px;
                    // 列间留 1 格间隙，竖向略收，避免小尺寸粘连
                    fill_rect(buf, rx, ry, px, px * 0.94, color);
                }
            }
        }
    }
}

fn downsample(src: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut acc = [0u32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    let idx = ((y * SS + sy) * W + (x * SS + sx)) * 4;
                    for c in 0..4 {
                        acc[c] += src[idx + c] as u32;
                    }
                }
            }
            let n = (SS * SS) as u32;
            let o = (y * SIZE + x) * 4;
            for c in 0..4 {
                out[o + c] = (acc[c] / n) as u8;
            }
        }
    }
    out
}
