use std::path::Path;

use image::GenericImageView;

const SIZE: u32 = 1024;
const LED_COUNT: u32 = 24;

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    [
        lerp(a[0] as f32, b[0] as f32, t) as u8,
        lerp(a[1] as f32, b[1] as f32, t) as u8,
        lerp(a[2] as f32, b[2] as f32, t) as u8,
    ]
}

fn rounded_rect_sdf(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
     let px = x - w * 0.5;
    let py = y - h * 0.5;
    let hx = w * 0.5 - r;
    let hy = h * 0.5 - r;
    let dx = px.abs() - hx;
    let dy = py.abs() - hy;
    let ax = dx.max(0.0);
    let ay = dy.max(0.0);
    (ax * ax + ay * ay).sqrt() + dx.max(dy).min(0.0) - r
}

fn circle_sdf(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> f32 {
    let dx = x - cx;
    let dy = y - cy;
    (dx * dx + dy * dy).sqrt() - r
}

fn blend(dst: &mut [u8], src: [u8; 4]) {
    let a = src[3] as f32 / 255.0;
    if a <= 0.0 {
        return;
    }
    let inv = 1.0 - a;
    for i in 0..3 {
        dst[i] = (src[i] as f32 * a + dst[i] as f32 * inv) as u8;
    }
    dst[3] = (255.0 * (a + inv * dst[3] as f32 / 255.0)) as u8;
}

fn put_pixel(buf: &mut [u8], x: i32, y: i32, color: [u8; 4]) {
    if x < 0 || y < 0 || x >= SIZE as i32 || y >= SIZE as i32 {
        return;
    }
    let idx = (y as u32 * SIZE + x as u32) as usize * 4;
    blend(&mut buf[idx..idx + 4], color);
}

fn fill_circle(buf: &mut [u8], cx: f32, cy: f32, radius: f32, color: [u8; 4]) {
    let min_x = (cx - radius - 1.0).floor() as i32;
    let max_x = (cx + radius + 1.0).ceil() as i32;
    let min_y = (cy - radius - 1.0).floor() as i32;
    let max_y = (cy + radius + 1.0).ceil() as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let d = circle_sdf(x as f32 + 0.5, y as f32 + 0.5, cx, cy, radius);
            if d <= 0.0 {
                let edge = (-d).min(1.0);
                let mut c = color;
                c[3] = (color[3] as f32 * edge.max(0.65)) as u8;
                put_pixel(buf, x, y, c);
            }
        }
    }
}

fn fill_rotated_square(buf: &mut [u8], cx: f32, cy: f32, half: f32, angle: f32, color: [u8; 4]) {
    let cos = angle.cos();
    let sin = angle.sin();
    let extent = (half * 1.6).ceil() as i32;
    for dy in -extent..=extent {
        for dx in -extent..=extent {
            let lx = dx as f32;
            let ly = dy as f32;
            let rx = lx * cos - ly * sin;
            let ry = lx * sin + ly * cos;
            if rx.abs() <= half && ry.abs() <= half {
                let wx = cx + rx;
                let wy = cy + ry;
                put_pixel(buf, wx as i32, wy as i32, color);
            }
        }
    }
}

fn led_color(i: u32) -> [u8; 4] {
    let t = i as f32 / LED_COUNT as f32;
    let rgb = lerp_rgb([139, 108, 255], [47, 212, 255], t);
    [rgb[0], rgb[1], rgb[2], 255]
}

fn generate_icon_png(path: &Path) {
    let mut buf = vec![0u8; (SIZE * SIZE * 4) as usize];

    let top = [30, 51, 84];
    let mid = [18, 26, 46];
    let bottom = [10, 15, 26];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let xf = x as f32 + 0.5;
            let yf = y as f32 + 0.5;
            let t_y = yf / SIZE as f32;
            let mut rgb = lerp_rgb(top, mid, t_y * 1.4);
            rgb = lerp_rgb(rgb, bottom, (t_y - 0.35).max(0.0) * 1.6);
            let vignette = 1.0 - ((xf - 512.0).powi(2) + (yf - 380.0).powi(2)).sqrt() / 620.0;
            let vignette = vignette.clamp(0.72, 1.0);
            for c in &mut rgb {
                *c = (*c as f32 * vignette) as u8;
            }
            let idx = (y * SIZE + x) as usize * 4;
            buf[idx..idx + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }

    for y in 0..SIZE {
        for x in 0..SIZE {
            let sdf = rounded_rect_sdf(x as f32 + 0.5, y as f32 + 0.5, SIZE as f32, SIZE as f32, 224.0);
            if sdf > 0.0 {
                let idx = (y * SIZE + x) as usize * 4;
                buf[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
            } else if sdf > -2.0 {
                put_pixel(&mut buf, x as i32, y as i32, [36, 53, 86, 140]);
            }
        }
    }

    fill_circle(&mut buf, 512.0, 512.0, 300.0, [61, 139, 255, 18]);

    let ring_r = 268.0;
    for i in 0..LED_COUNT {
        let angle = (i as f32) * std::f32::consts::TAU / LED_COUNT as f32 - std::f32::consts::FRAC_PI_2;
        let cx = 512.0 + ring_r * angle.cos();
        let cy = 512.0 + ring_r * angle.sin();
        let base = led_color(i);
        fill_circle(&mut buf, cx, cy, 20.0, [base[0], base[1], base[2], 42]);
        fill_circle(&mut buf, cx, cy, 13.0, [base[0], base[1], base[2], 110]);
        fill_rotated_square(&mut buf, cx, cy, 11.0, angle + std::f32::consts::FRAC_PI_2, base);
        fill_circle(&mut buf, cx, cy, 4.5, [240, 248, 255, 220]);
    }

    fill_circle(&mut buf, 512.0, 512.0, 118.0, [10, 18, 32, 245]);
    fill_circle(&mut buf, 512.0, 512.0, 115.0, [42, 64, 104, 180]);
    fill_circle(&mut buf, 512.0, 512.0, 72.0, [61, 139, 255, 70]);
    fill_circle(&mut buf, 512.0, 512.0, 34.0, [232, 244, 255, 230]);

    let img = image::RgbaImage::from_raw(SIZE, SIZE, buf).expect("icon buffer");
    img.save(path).expect("write icon.png");
}

fn icon_needs_regen(png_path: &Path) -> bool {
    if !png_path.exists() {
        return true;
    }
    let Ok(img) = image::open(png_path) else {
        return true;
    };
    let (w, h) = img.dimensions();
    if w != h || w != SIZE {
        return true;
    }
    let build = Path::new("build.rs");
    if build.exists() {
        if let (Ok(build_m), Ok(png_m)) = (build.metadata(), png_path.metadata()) {
            if let (Ok(build_t), Ok(png_t)) = (build_m.modified(), png_m.modified()) {
                return build_t > png_t;
            }
        }
    }
    false
}

fn ensure_icon_png() {
    let png_path = Path::new("icons/icon.png");
    if !icon_needs_regen(png_path) {
        return;
    }
    if let Some(parent) = png_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    generate_icon_png(png_path);
    println!("cargo:warning=regenerated square icon at icons/icon.png");

    let assets = Path::new("../../desktop/assets/icon.png");
    if assets.parent().is_some_and(|p| p.exists()) {
        let _ = std::fs::copy(png_path, assets);
    }
}

fn ensure_windows_icon() {
    ensure_icon_png();

    let png_path = Path::new("icons/icon.png");
    let ico_path = Path::new("icons/icon.ico");
    if !png_path.exists() {
        return;
    }
    let needs = !ico_path.exists()
        || std::fs::metadata(ico_path)
            .ok()
            .and_then(|m| png_path.metadata().ok().map(|p| p.modified().ok() > m.modified().ok()))
            .unwrap_or(true);
    if !needs {
        return;
    }

    let img = match image::open(png_path) {
        Ok(i) => i.into_rgba8(),
        Err(e) => {
            println!("cargo:warning=failed to read icon.png: {e}");
            return;
        }
    };
    let (w, h) = img.dimensions();
    if w != h {
        println!("cargo:warning=icon.png must be square (got {w}x{h})");
        return;
    }

    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [16u32, 24, 32, 48, 64, 128, 256] {
        let resized = image::imageops::resize(
            &img,
            size,
            size,
            image::imageops::FilterType::Lanczos3,
        );
        let icon = ico::IconImage::from_rgba_data(size, size, resized.into_raw());
        match ico::IconDirEntry::encode(&icon) {
            Ok(entry) => dir.add_entry(entry),
            Err(e) => println!("cargo:warning=failed to encode {size}px icon: {e}"),
        }
    }
    if let Ok(file) = std::fs::File::create(ico_path) {
        let _ = dir.write(file);
    }
}


fn sync_esp_firmware() {
    // Prefer freshly built ESP release ELF → src-tauri/firmware for autoflash.
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let candidates = [
        manifest
            .join("../../esp32c3-neopixel/target/riscv32imc-unknown-none-elf/release/esp32c3-serial"),
        manifest
            .join("../../esp32c2/target/riscv32imc-unknown-none-elf/release/esp32c3-serial"),
    ];
    let dst_dir = manifest.join("firmware");
    let dst = dst_dir.join("esp32c3-serial");
    let Some(src) = candidates.into_iter().find(|p| p.is_file()) else {
        return;
    };
    println!("cargo:rerun-if-changed={}", src.display());
    let needs = match (src.metadata(), dst.metadata()) {
        (Ok(sm), Ok(dm)) => match (sm.modified(), dm.modified()) {
            (Ok(st), Ok(dt)) => st > dt,
            _ => true,
        },
        (Ok(_), Err(_)) => true,
        _ => false,
    };
    if !needs {
        return;
    }
    let _ = std::fs::create_dir_all(&dst_dir);
    match std::fs::copy(&src, &dst) {
        Ok(n) => println!(
            "cargo:warning=synced ESP firmware → firmware/esp32c3-serial ({n} bytes from {})",
            src.display()
        ),
        Err(e) => println!("cargo:warning=ESP firmware sync failed: {e}"),
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    sync_esp_firmware();
    ensure_windows_icon();
    tauri_build::build();
}
