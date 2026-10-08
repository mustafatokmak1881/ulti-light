/** Host → ESP lines — must match desktop + firmware. */

export function themeLine(id: number): string {
  const n = Math.max(0, Math.min(15, Math.floor(id)));
  return `i${n}`;
}

export function brightnessLine(kind: 'idle' | 'fx' | 'music', level: number): string {
  const n = Math.max(0, Math.min(100, Math.floor(level)));
  if (kind === 'idle') return `Bi${n}`;
  if (kind === 'music') return `Bm${n}`;
  return `Bf${n}`;
}

export function wifiProvisionLines(ssid: string, password: string): string[] {
  // Order required by ESP: WSSID → WPASS → WAPPLY (flash + hard_disconnect + rejoin).
  // Hosts must space these (~150ms+); ESP tears down the old STA on WAPPLY immediately.
  return [`WSSID:${ssid}`, `WPASS:${password}`, 'WAPPLY'];
}
