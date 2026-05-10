//! Oturum açılışında çalıştırma (`auto-launch`): Electron `auto-launch` benzeri davranış.

use auto_launch::{AutoLaunch, AutoLaunchBuilder};

const APP_NAME: &str = "Ulti Light";

fn build_auto_launch() -> Result<AutoLaunch, auto_launch::Error> {
    let exe = std::env::current_exe()?;
    let exe = std::fs::canonicalize(&exe)?;
    let path = exe.to_str().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "yürütülebilir yol UTF-8 değil",
        )
    })?;
    AutoLaunchBuilder::new()
        .set_app_name(APP_NAME)
        .set_app_path(path)
        .set_use_launch_agent(true)
        .build()
}

/// `None` → normal uygulama akışı. `Some(code)` → `main` bu kodla çıkmalı.
pub fn maybe_cli_exit() -> Result<Option<i32>, Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return Ok(None);
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return Ok(Some(0));
    }

    for a in &args {
        if !matches!(
            a.as_str(),
            "--launch-at-login" | "--disable-launch-at-login" | "--launch-at-login-status"
        ) {
            eprintln!("ulti-light: bilinmeyen seçenek '{a}'");
            eprintln!("Yardım için: ulti-light --help");
            return Ok(Some(2));
        }
    }

    if !AutoLaunch::is_support() {
        eprintln!("Oturum açılışında çalıştırma bu işletim sisteminde desteklenmiyor.");
        return Ok(Some(1));
    }

    let auto = build_auto_launch()?;

    for arg in &args {
        match arg.as_str() {
            "--launch-at-login" => {
                auto.enable()?;
                println!("Oturum açılışında çalıştırma etkinleştirildi.");
                return Ok(Some(0));
            }
            "--disable-launch-at-login" => {
                auto.disable()?;
                println!("Oturum açılışında çalıştırma kapatıldı.");
                return Ok(Some(0));
            }
            "--launch-at-login-status" => {
                let on = auto.is_enabled()?;
                println!(
                    "{}",
                    if on {
                        "Oturum açılışında çalıştırma: açık"
                    } else {
                        "Oturum açılışında çalıştırma: kapalı"
                    }
                );
                return Ok(Some(0));
            }
            _ => {}
        }
    }

    Ok(None)
}

fn print_help() {
    println!("ulti-light — LoL → seri/LED köprüsü\n");
    println!("Kullanım: ulti-light [seçenek]\n");
    println!("Seçenekler:");
    println!("  --launch-at-login          Oturum açılışında bu yürütülebilir dosyayı çalıştır");
    println!("  --disable-launch-at-login  Oturum açılışında çalıştırmayı kapat");
    println!("  --launch-at-login-status   Şu anki oturum açılışı ayarını yazdır");
    println!("  -h, --help                 Bu metni göster");
    println!();
    println!("macOS’ta özel Dock simgesi için: scripts/build_macos_app.sh ile .app paketi oluşturun.");
}
