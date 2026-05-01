# ulti-light (masaüstü)

LoL Live Client verisinden ESP’ye USB-serial ile gider; **yalnızca R (ulti)** atılınca tek bayt gönderilir.

## Seri kablo (ulti)

Satır sonu `\n` ile biter.

| Değer | Anlam |
|-------|--------|
| `0x01` | Ulti kullanıldı (`abilities.R` `cooldownRawValue` kenarı + MP / olay ipuçları) |

## ESP onayı (firmware → masaüstü)

`0x80 \| 0x01` yani **`0x81`**, ardından `\n`.

## Diğer satırlar

- **El sıkışma:** `ULTI-LIGHT:PROBE\r\n` → `ULTI-LIGHT:OK`
- **Uyumluluk:** metin `ULTI` → R gibi; onay `0x81` + `\n`
- **Özet:** `STAT:…` → firmware `[LOL] …`

Ulti baytı sabiti: `WIRE_BIT_R` (`desktop/src/serial_link.rs`). ESP davranışı: `hardwareside/src/main.rs` (firmware hâlâ diğer bayrakları da anlayabilir; masaüstü artık göndermez).
