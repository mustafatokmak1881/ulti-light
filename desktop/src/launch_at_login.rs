//! Launch at login (`auto-launch`): behavior similar to Electron `auto-launch`.

use auto_launch::{AutoLaunch, AutoLaunchBuilder};

const APP_NAME: &str = "Ulti Light";

fn build_auto_launch() -> Result<AutoLaunch, auto_launch::Error> {
    let exe = std::env::current_exe()?;
    let exe = std::fs::canonicalize(&exe)?;
    let path = exe.to_str().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "executable path is not valid UTF-8",
        )
    })?;
    AutoLaunchBuilder::new()
        .set_app_name(APP_NAME)
        .set_app_path(path)
        .set_use_launch_agent(true)
        .build()
}

/// `None` → normal app flow. `Some(code)` → `main` should exit with this code.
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
            eprintln!("ulti-light: unknown option '{a}'");
            eprintln!("For help: ulti-light --help");
            return Ok(Some(2));
        }
    }

    if !AutoLaunch::is_support() {
        eprintln!("Launch at login is not supported on this operating system.");
        return Ok(Some(1));
    }

    let auto = build_auto_launch()?;

    for arg in &args {
        match arg.as_str() {
            "--launch-at-login" => {
                auto.enable()?;
                println!("Launch at login enabled.");
                return Ok(Some(0));
            }
            "--disable-launch-at-login" => {
                auto.disable()?;
                println!("Launch at login disabled.");
                return Ok(Some(0));
            }
            "--launch-at-login-status" => {
                let on = auto.is_enabled()?;
                println!(
                    "{}",
                    if on {
                        "Launch at login: on"
                    } else {
                        "Launch at login: off"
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
    println!("ulti-light — LoL → serial/LED bridge\n");
    println!("Usage: ulti-light [option]\n");
    println!("Options:");
    println!("  --launch-at-login          Run this executable at login");
    println!("  --disable-launch-at-login  Disable launch at login");
    println!("  --launch-at-login-status   Print current launch-at-login setting");
    println!("  -h, --help                 Show this help text");
    println!();
    println!("For a custom Dock icon on macOS: build a .app bundle with scripts/build_macos_app.sh.");
}
