/**
 * WiFi UDP — ports match desktop wifi_link.rs + ESP wifi_udp.rs
 *   Announce listen: 42425  ("ULTI-HERE idle|music|game")
 *   Command/music:   42424
 *
 * After modem / AP flaps, RN UDP sockets often go quiet. We rebind on a timer
 * and when the device list goes empty so rediscovery is automatic.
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
let rebindTimer: ReturnType<typeof setInterval> | null = null;
let rebindInFlight = false;

const STALE_MS = 12000;
const REBIND_MS = 25000;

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
    if (now - d.lastSeen > STALE_MS) {
      devices.delete(ip);
      changed = true;
    }
  }
  if (changed) {
    emit();
    if (devices.size === 0) {
      // Kick a rebind so we recover after modem reboot without killing the app.
      void rebindSockets('empty-fleet');
    }
  }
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
  const isNew = !devices.has(ip);
  devices.set(ip, {
    ip,
    port: ULTI_PORT,
    activity: activity === 'music' || activity === 'game' ? activity : 'idle',
    lastSeen: Date.now(),
  });
  if (isNew) console.log('[udp] device discovered', ip, activity);
  emit();
}

function closeSockets() {
  try {
    rxSocket?.close();
  } catch {}
  try {
    txSocket?.close();
  } catch {}
  rxSocket = null;
  txSocket = null;
}

async function openSockets(): Promise<void> {
  if (!loadUdp()) return;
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
  rxSocket.on('error', (e: any) => {
    console.warn('[udp] rx error', e);
    void rebindSockets('rx-error');
  });

  await new Promise<void>((resolve, reject) => {
    rxSocket.once('listening', () => resolve());
    rxSocket.once('error', reject);
    try {
      rxSocket.bind(ANNOUNCE_PORT);
    } catch (e) {
      reject(e);
    }
  }).catch((e) => {
    console.warn('[udp] bind 42425 failed', e);
  });
}

async function rebindSockets(reason: string): Promise<void> {
  if (!started || rebindInFlight) return;
  rebindInFlight = true;
  try {
    console.log('[udp] rebind sockets:', reason);
    closeSockets();
    await openSockets();
  } catch (e) {
    console.warn('[udp] rebind failed', e);
  } finally {
    rebindInFlight = false;
  }
}

export async function startUdpDiscovery(): Promise<void> {
  if (started) return;
  if (!loadUdp()) return;
  started = true;
  await openSockets();
  pruneTimer = setInterval(prune, 3000);
  rebindTimer = setInterval(() => {
    void rebindSockets('periodic');
  }, REBIND_MS);
}

/** Call when app returns to foreground or network may have changed. */
export async function refreshUdpDiscovery(): Promise<void> {
  if (!started) {
    await startUdpDiscovery();
    return;
  }
  await rebindSockets('refresh');
}

export function sendRaw(data: Uint8Array): boolean {
  if (!txSocket || !loadUdp()) return false;
  const bytes = toByteArray(data);
  let ok = false;

  const sendTo = (host: string) => {
    try {
      txSocket.send(bytes, 0, bytes.length, ULTI_PORT, host, (err: any) => {
        if (err) {
          console.warn('[udp] send', host, err);
          void rebindSockets('tx-error');
        }
      });
      ok = true;
    } catch (e) {
      console.warn('[udp] send throw', host, e);
      void rebindSockets('tx-throw');
    }
  };

  sendTo('255.255.255.255');
  for (const d of devices.values()) {
    sendTo(d.ip);
  }
  return ok;
}

export function sendLine(line: string): boolean {
  const payload = line.endsWith('\n') ? line : `${line}\r\n`;
  const normalized = payload.endsWith('\r\n')
    ? payload
    : payload.endsWith('\n')
      ? payload.replace(/\n$/, '\r\n')
      : `${payload}\r\n`;
  return sendRaw(new TextEncoder().encode(normalized));
}

export function stopUdpDiscovery() {
  if (pruneTimer) clearInterval(pruneTimer);
  if (rebindTimer) clearInterval(rebindTimer);
  pruneTimer = null;
  rebindTimer = null;
  closeSockets();
  started = false;
  devices.clear();
  emit();
}
