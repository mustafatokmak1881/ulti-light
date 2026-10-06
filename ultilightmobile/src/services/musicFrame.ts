/** Binary music frame — desktop music_react.rs encode_binary_frame */

const LED_BANDS = 12;

export function pack4bit(levels: number[]): Uint8Array {
  const out = new Uint8Array(6);
  for (let i = 0; i < 6; i++) {
    const hi = (levels[i * 2] ?? 0) & 0x0f;
    const lo = (levels[i * 2 + 1] ?? 0) & 0x0f;
    out[i] = (hi << 4) | lo;
  }
  return out;
}

export function encodeBinaryFrame(levels4: number[], seq: number): Uint8Array {
  const packed = pack4bit(levels4);
  const frame = new Uint8Array(10);
  frame[0] = 0x02;
  frame[1] = 0x4d;
  frame[2] = (seq >> 8) & 0xff;
  frame[3] = seq & 0xff;
  frame.set(packed, 4);
  return frame;
}

export function levelToBands(level01: number): number[] {
  const vu = Math.max(0, Math.min(15, Math.round(level01 * 15)));
  if (vu === 0) return Array(LED_BANDS).fill(0);
  const bands: number[] = [];
  for (let i = 0; i < LED_BANDS; i++) {
    const shape = 0.35 + 0.65 * (0.55 + 0.45 * Math.sin(i * 0.7 + level01 * 4));
    let v = Math.round(vu * shape);
    if (v === 0 && vu > 0) v = 1;
    bands.push(Math.min(15, v));
  }
  if (Math.max(...bands) < vu) bands[Math.floor(LED_BANDS / 2)] = vu;
  return bands;
}

export function silenceBands(): number[] {
  return Array(LED_BANDS).fill(0);
}
