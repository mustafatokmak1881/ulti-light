fn ensure_windows_icon() {
    let png_path = std::path::Path::new("icons/icon.png");
    let ico_path = std::path::Path::new("icons/icon.ico");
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
    let icon = ico::IconImage::from_rgba_data(w, h, img.into_raw());
    let entry = match ico::IconDirEntry::encode(&icon) {
        Ok(e) => e,
        Err(e) => {
            println!("cargo:warning=failed to encode icon.ico: {e}");
            return;
        }
    };
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    dir.add_entry(entry);
    if let Ok(file) = std::fs::File::create(ico_path) {
        let _ = dir.write(file);
    }
}

fn main() {
    ensure_windows_icon();
    tauri_build::build();
}
