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
  // Order required by ESP: WSSID, WPASS, then WAPPLY (flash + reconnect)
  return [`WSSID:${ssid}`, `WPASS:${password}`, 'WAPPLY'];
}
