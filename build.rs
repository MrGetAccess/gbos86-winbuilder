use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let assets_dir = Path::new("assets");
        let _ = fs::create_dir_all(assets_dir);
        let ico_path = assets_dir.join("icon.ico");

        generate_dot_matrix_ico(&ico_path).expect("Failed to generate assets/icon.ico");

        let mut res = winres::WindowsResource::new();
        res.set_icon(ico_path.to_str().unwrap());
        res.set("ProductName", "GBOS X86 Windows Builder");
        res.set("FileDescription", "GBOS X86 Windows Builder");
        res.set("CompanyName", "MR Access");
        res.compile().expect("Failed to compile Windows resources");
    }
}

fn generate_dot_matrix_ico(path: &Path) -> std::io::Result<()> {
    let sizes: [u32; 4] = [16, 32, 48, 256];
    let mut png_blobs: Vec<(u32, Vec<u8>)> = Vec::new();

    for size in sizes {
        let rgba = render_dot_matrix_rgba(size as usize);
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, size, size);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
            writer
                .write_image_data(&rgba)
                .map_err(std::io::Error::other)?;
        }
        png_blobs.push((size, png_bytes));
    }

    let count = png_blobs.len() as u16;
    let mut ico = Vec::new();

    // ICONDIR header (6 bytes)
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type: 1 = ICO
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (count as u32) * 16u32;
    for (size, blob) in &png_blobs {
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        ico.push(dim); // width
        ico.push(dim); // height
        ico.push(0); // color count
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // color planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        ico.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += blob.len() as u32;
    }

    for (_, blob) in &png_blobs {
        ico.extend_from_slice(blob);
    }

    let mut file = File::create(path)?;
    file.write_all(&ico)?;
    Ok(())
}

fn render_dot_matrix_rgba(size: usize) -> Vec<u8> {
    let mut rgba = vec![0u8; size * size * 4];
    let scale = size as f32 / 64.0;
    let center = (size as f32 - 1.0) * 0.5;
    let outer_r = 30.5 * scale;

    let grid_span = 34.0 * scale;
    let grid_min = center - grid_span * 0.5;
    let step = grid_span / 3.0;
    let dot_r = 3.8 * scale;

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32;
            let fy = y as f32;
            let dx = fx - center;
            let dy = fy - center;
            let dist = (dx * dx + dy * dy).sqrt();

            if dist <= outer_r {
                let mut r = 255u8;
                let mut g = 255u8;
                let mut b = 255u8;
                let mut a = 255u8;

                for row in 0..3 {
                    for col in 0..3 {
                        let cx = grid_min + step * (col as f32 + 0.5);
                        let cy = grid_min + step * (row as f32 + 0.5);
                        let d_dot = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();

                        if d_dot <= dot_r + 0.8 * scale {
                            let (dr, dg, db) = match (row, col) {
                                (0, 2) => (232u8, 121u8, 160u8),
                                (1, 1) => (139u8, 92u8, 246u8),
                                (2, 0) => (99u8, 102u8, 241u8),
                                (0, 1) => (206u8, 192u8, 234u8),
                                _ => (107u8, 82u8, 148u8),
                            };

                            let cov = ((dot_r + 0.8 * scale - d_dot) / scale.max(0.5)).clamp(0.0, 1.0);
                            r = (255.0 + (dr as f32 - 255.0) * cov) as u8;
                            g = (255.0 + (dg as f32 - 255.0) * cov) as u8;
                            b = (255.0 + (db as f32 - 255.0) * cov) as u8;
                        }
                    }
                }

                if dist > outer_r - 1.0 {
                    a = ((outer_r - dist).clamp(0.0, 1.0) * 255.0) as u8;
                }

                let idx = (y * size + x) * 4;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = a;
            }
        }
    }

    rgba
}
