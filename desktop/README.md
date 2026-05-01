# ulti-light (masaüstü)

LoL Live Client verisinden ESP’ye USB-serial ile gider; LED yetenek kullanımına tepki verir.

## Seri kablo: tek bayt yetenek bayrakları

Satır sonu `\n` ile biter. Gönderilen baytın **bit7 = 0** olmalı (alt 7 bit = bayraklar).

| Bit | Maske (hex) | Anlam (varsayılan eşleme) |
|-----|----------------|-------------------------|
| 0 | `0x01` | **R** — ulti (LoL’de `abilities.R`) |
| 1 | `0x02` | **E** — E yeteneği |
| 2 | `0x04` | **Q** — Q yeteneği |
| 3 | `0x08` | **W** — W (çoğu şampiyonda MB2 burada) |

Aynı tick’te birden fazla kenar varsa baytlar **OR** ile birleşir:

| Örnek değer | Açıklama |
|-------------|----------|
| `0x01` | Sadece R / ulti |
| `0x02` | Sadece E |
| `0x03` | R + E (`0x01 \| 0x02`) |
| `0x04` | Sadece Q |
| `0x05` | R + Q |
| `0x06` | E + Q |
| `0x07` | R + E + Q |

**LED (firmware):** Pakette **R (`0x01`) biti varsa** uzun yanıp sönme (ulti). **R yokken** E/Q/W (`0x02`…`0x0E`, R yok) için LED bir kez nabız verir, sonra **sürekli açık** kalır. R içeren paketlerde yine ulti efekti kullanılır.

**Masaüstü tespit:** `cooldown` / `cooldownRemaining` birleştirilir; `cooldownRawValue` yalnızca bu alanlar yoksa kullanılır (hazır ultide Raw büyük kalıp R’yi sürekli CD gösterebilir). `ABILITY_CD_READY` eşiği ve yükselen kenar `skill_just_cast` içinde.

## ESP onayı (firmware → masaüstü)

Yetenek baytı `flags` olarak alınırsa ESP cevap olarak **`0x80 \| flags`** gönderir, ardından `\n` (ör. sadece ulti için `0x81`).

## Diğer satırlar

- **El sıkışma:** masaüstü `ULTI-LIGHT:PROBE\r\n` gönderir; doğru firmware `ULTI-LIGHT:OK` döner.
- **Uyumluluk:** metin satırı `ULTI` hâlâ R gibi işlenir; onay yine `0x80 \| 0x01` + `\n`.
- **Özet:** `STAT:…` satırları firmware’de `[LOL] …` olarak yansıtılır.

Kodda sabitler: `desktop/src/serial_link.rs` (`WIRE_BIT_*`, `WIRE_ACK_BASE`); ESP tarafı aynı bit anlamını `hardwareside/src/main.rs` içinde uygular.
