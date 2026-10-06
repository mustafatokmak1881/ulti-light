/**
 * WiFi UDP — ports match desktop wifi_link.rs + ESP wifi_udp.rs
 *   Announce listen: 42425  ("ULTI-HERE idle|music|game")
 *   Command/music:   42424
 */

export const ULTI_PORT = 42424;
export const ANNOUNCE_PORT = 42425;

export type WifiDevice = {
  ip: string;
  port: number;
  activity: string;
  lastSeen: number;
};

type DeviceListener = (devices: WifiDevice[]) => void;

let UdpMod: any = null;
let txSocket: any = null;
let rxSocket: any = null;
const devices = new Map<string, WifiDevice>();
const listeners = new Set<DeviceListener>();
let started = false;
let pruneTimer: ReturnType<typeof setInterval> | null = null;

function emit() {
  const list = [...devices.values()].sort((a, b) => a.ip.localeCompare(b.ip));
  listeners.forEach((l) => l(list));
}

export function onWifiDevices(cb: DeviceListener): () => void {
  listeners.add(cb);
  cb([...devices.values()]);
  return () => listeners.delete(cb);
}

export function getWifiDevices(): WifiDevice[] {
  return [...devices.values()];
}

function loadUdp(): boolean {
  if (UdpMod) return true;
  try {
    UdpMod = require('react-native-udp');
    return true;
  } catch {
    console.warn('[udp] react-native-udp not linked');
    return false;
  }
}

function toByteArray(data: Uint8Array): number[] {
  const arr: number[] = new Array(data.length);
  for (let i = 0; i < data.length; i++) arr[i] = data[i];
  return arr;
}

function prune() {
  const now = Date.now();
  let changed = false;
  for (const [ip, d] of devices) {
    if (now - d.lastSeen > 12000) {
      devices.delete(ip);
      changed = true;
    }
  }
  if (changed) emit();
}

function handleAnnounce(msg: any, rinfo: { address: string }) {
  let text = '';
  if (typeof msg === 'string') text = msg;
  else if (msg?.data) text = String.fromCharCode.apply(null, msg.data as number[]);
  else if (Array.isArray(msg)) text = String.fromCharCode.apply(null, msg);
  else if (msg instanceof Uint8Array) text = new TextDecoder().decode(msg);
  else {
    try {
      text = new TextDecoder().decode(Uint8Array.from(msg));
    } catch {
      return;
    }
  }
  if (!text.startsWith('ULTI-HERE')) return;
  const parts = text.trim().split(/\s+/);
  const activity = (parts[1] || 'idle').toLowerCase();
  const ip = rinfo.address;
  if (!ip || ip === '0.0.0.0') return;
  devices.set(ip, {
    ip,
    port: ULTI_PORT,
    activity,
    lastSeen: Date.now(),
  });
  emit();
}

export async function startUdpDiscovery(): Promise<void> {
  if (started) return;
  if (!loadUdp()) return;
  started = true;

  const create = UdpMod.createSocket
    ? UdpMod.createSocket.bind(UdpMod)
    : UdpMod.default?.createSocket?.bind(UdpMod.default);

  txSocket = create({ type: 'udp4', debug: false });
  rxSocket = create({ type: 'udp4', debug: false });

  await new Promise<void>((resolve) => {
    txSocket.once('listening', () => resolve());
    txSocket.bind(0);
  });
  try {
    txSocket.setBroadcast(true);
  } catch (e) {
    console.warn('[udp] setBroadcast', e);
  }

  rxSocket.on('message', (msg: any, rinfo: any) => {
    handleAnnounce(msg, rinfo || { address: '' });
  });
  rxSocket.on('error', (e: any) => console.warn('[udp] rx', e));

  await new Promise<void>((resolve, reject) => {
    rxSocket.once('listening', () => resolve());
    rxSocket.once('error', reject);
    try {
      rxSocket.bind(ANNOUNCE_PORT);
    } catch (e) {
      reject(e);
    }
  }).catch((e) => {
    console.warn('[udp] bind 42425 failed (another app?)', e);
  });

  pruneTimer = setInterval(prune, 3000);
}

export function sendRaw(data: Uint8Array): boolean {
  if (!txSocket || !loadUdp()) return false;
  const bytes = toByteArray(data);
  let ok = false;

  const sendTo = (host: string) => {
    try {
      // react-native-udp: send(data, offset, length, port, address, cb?)
      txSocket.send(bytes, 0, bytes.length, ULTI_PORT, host, (err: any) => {
        if (err) console.warn('[udp] send', host, err);
      });
      ok = true;
    } catch (e) {
      console.warn('[udp] send throw', host, e);
    }
  };

  // Same as desktop: broadcast music/commands, then unicast known ESPs
  sendTo('255.255.255.255');
  for (const d of devices.values()) {
    sendTo(d.ip);
  }
  return ok;
}

export function sendLine(line: string): boolean {
  const payload = line.endsWith('\n') ? line : `${line}\r\n`;
  // Prefer \r\n like desktop wifi_link
  const normalized = payload.endsWith('\r\n')
    ? payload
    : payload.endsWith('\n')
      ? payload.replace(/\n$/, '\r\n')
      : `${payload}\r\n`;
  return sendRaw(new TextEncoder().encode(normalized));
}

export function stopUdpDiscovery() {
  if (pruneTimer) clearInterval(pruneTimer);
  pruneTimer = null;
  try {
    rxSocket?.close();
  } catch {}
  try {
    txSocket?.close();
  } catch {}
  rxSocket = null;
  txSocket = null;
  started = false;
}
