# UltiLight Music Dongle (Tauri)

Sistem sesini yakalar, FFT ile Bass / Mid / Treble çıkarır ve USB Serial üzerinden ESP32-C3 Master Dongle’a yollar.

**Sadece müzik** içindir. Oyun efektleri ve idle temalar ana UltiLight uygulamasında kalır.

## Gereksinimler

- Rust + Node.js
- Windows: Stereo Mix (veya sanal kablo) varsayılan kayıt cihazı olmalı
- ESP32-C3 Master dongle takılı olmalı

## Geliştirme

```bash
cd pcdongle
npm install          # gerekirse
npm run tauri dev
```

veya doğrudan:

```bash
cd pcdongle/src-tauri
cargo tauri dev
```

## Kullanım

1. Master dongle’ı tak
2. Uygulamada COM portunu seç
3. **Başlat**
4. Bass / Mid / Treble barları canlanır → ESP-NOW ile LED slave’lere gider

## Paket formatı

```
PC → Master:  [0xAA][bass][mid][treble][0x55]
Master → LED: [0x55][0x4C]['M'][bass][mid][treble][seq]
```
