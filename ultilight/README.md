# Ulti Light (Tauri masaüstü)

LoL LED köprüsünün kurulumlu masaüstü sürümü: tek tık kurulum, sistem tepsisi, Windows açılışında otomatik başlatma.

## Gereksinimler

- [Rust](https://rustup.rs/)
- [Node.js](https://nodejs.org/) (Tauri CLI için)
- Windows: [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) (Win10/11’de genelde yüklü)

## Geliştirme

```bash
cd ultilight
npm install
npm run tauri dev
```

## Kurulum paketi (.exe / .msi)

```bash
cd ultilight
npm install
npm run tauri build
```

Çıktı: `ultilight/src-tauri/target/release/bundle/` altında NSIS kurulum dosyası.

Kullanıcı kurulumu bitirince **“Kur ve arka planda çalıştır”** der; uygulama tepsiye iner ve LED köprüsü çalışır. Sonraki Windows açılışlarında `--background` ile sessiz başlar.

## CLI (geliştirici)

Eski konsol sürümü hâlâ `desktop/` içinde:

```bash
cd desktop
cargo run
```

## Mimari

- `desktop/` — `ulti_light` kütüphanesi (LCU + Live Client + seri)
- `ultilight/` — Tauri kabuğu (kurulum UI, tray, autostart)
