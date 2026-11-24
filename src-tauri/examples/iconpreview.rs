use power_monitor_lib::icon::{render, IconSpec};
use power_monitor_lib::settings::TrayStyle;

fn save_bmp(name: &str, spec: IconSpec) {
    let img = render(&spec);
    let w = img.width() as usize;
    let h = img.height() as usize;
    let src = img.rgba().to_vec();
    let scale = 8usize;
    let (tw, th) = (w * scale, h * scale);
    let row_size = tw * 4;
    let data_size = row_size * th;
    let file_size = 54 + data_size;

    let mut out: Vec<u8> = Vec::with_capacity(file_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(tw as i32).to_le_bytes());
    out.extend_from_slice(&(th as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(data_size as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    for y in (0..th).rev() {
        for x in 0..tw {
            let i = ((y / scale) * w + (x / scale)) * 4;
            out.push(src[i + 2]);
            out.push(src[i + 1]);
            out.push(src[i]);
            out.push(src[i + 3]);
        }
    }
    let path = format!("../icon-{}.bmp", name);
    std::fs::write(&path, out).unwrap();
    println!("{}", path);
}

fn main() {
    save_bmp("ring72", IconSpec { level: Some(72), charging: false, style: TrayStyle::Ring, show_percent: true });
    save_bmp("ring28", IconSpec { level: Some(28), charging: false, style: TrayStyle::Ring, show_percent: true });
    save_bmp("number72", IconSpec { level: Some(72), charging: false, style: TrayStyle::Number, show_percent: true });
    save_bmp("bar60", IconSpec { level: Some(60), charging: false, style: TrayStyle::Bar, show_percent: true });
    save_bmp("unknown", IconSpec { level: None, charging: false, style: TrayStyle::Ring, show_percent: false });
}
