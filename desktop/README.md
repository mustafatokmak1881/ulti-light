# ulti-light (desktop)

Sends LoL Live Client data to the ESP over USB-serial; **only when R (ultimate) is cast** a single byte is sent.

## Serial cable (ultimate)

Lines end with `\n`.

| Value | Meaning |
|-------|--------|
| `0x01` | Ultimate used (`abilities.R` `cooldownRawValue` edge + MP / event hints) |

## ESP acknowledgment (firmware → desktop)

`0x80 \| 0x01` i.e. **`0x81`**, followed by `\n`.

## Other lines

- **Handshake:** `ULTI-LIGHT:PROBE\r\n` → `ULTI-LIGHT:OK`
- **Compatibility:** text `ULTI` → same as R; ack `0x81` + `\n`
- **Summary:** `STAT:…` → firmware `[LOL] …`

Ultimate byte constant: `WIRE_BIT_R` (`desktop/src/serial_link.rs`). ESP behavior: `hardwareside/src/main.rs` (firmware may still understand other flags; desktop no longer sends them).
