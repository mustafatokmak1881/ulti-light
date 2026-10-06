# Ulti Light Mobile (Android)

Tauri masaüstü paneli ile **oyun hariç** aynı kontrol yüzeyi:

| Özellik | Nasıl |
|--------|--------|
| BLE Scan | `ULTI-LIGHT` NUS — `6e400001-…` / RX write |
| WiFi provision | `WSSID:` → `WPASS:` → `WAPPLY` (BLE üzerinden) |
| Tema | `i0`…`i15` |
| Parlaklık | `Bi` (idle), `Bm` (music) |
| WiFi keşif | UDP **42425** `ULTI-HERE` |
| Müzik | UDP **42424** 10 bayt `[0x02,0x4D,seq,6×nibble]` |

## Build (Expo Go yetmez)

Native BLE + UDP gerekir:

```bash
cd ultilightmobile
npm install
npx expo prebuild --platform android
npx expo run:android
# veya android/ klasöründe: ./gradlew assembleDebug
```

## Doğru kullanım sırası

1. Telefonda Bluetooth aç, ESP’ye USB güç ver.
2. **Scan** → BT Connected.
3. SSID + şifre → **Push WiFi to devices (BT)**.
4. ESP aynı ağa girince listede IP görünür.
5. **Start phone music → UDP** (mikrofon/metering; hoparlörle çalan müzik).

USB / LoL / CS2 sadece masaüstü Tauri’de kalır.
