/**
 * BLE Nordic UART → ULTI-LIGHT (same UUIDs / lines as desktop + ESP firmware).
 * Needs react-native-ble-plx in a real Android/iOS build (not Expo Go).
 */

import { PermissionsAndroid, Platform } from 'react-native';
import { NUS } from '@/constants/ulti';
import { utf8ToBase64 } from '@/services/base64';

export type BlePhase =
  | 'idle'
  | 'scanning'
  | 'connecting'
  | 'connected'
  | 'failed'
  | 'unavailable';

type Listener = (phase: BlePhase, detail?: string) => void;

let BleManagerCtor: any = null;
let manager: any = null;
let connectedId: string | null = null;
let deviceRef: any = null;
let phase: BlePhase = 'idle';
const listeners = new Set<Listener>();

function emit(p: BlePhase, detail?: string) {
  phase = p;
  listeners.forEach((l) => l(p, detail));
}

export function getBlePhase(): BlePhase {
  return phase;
}

export function onBlePhase(cb: Listener): () => void {
  listeners.add(cb);
  cb(phase);
  return () => listeners.delete(cb);
}

function loadBle(): boolean {
  if (manager) return true;
  try {
    BleManagerCtor = require('react-native-ble-plx').BleManager;
    manager = new BleManagerCtor();
    return true;
  } catch {
    emit(
      'unavailable',
      'react-native-ble-plx yok — native Android build gerekir'
    );
    return false;
  }
}

export function isBleConnected(): boolean {
  return phase === 'connected' && !!connectedId;
}

async function ensureBlePermissions(): Promise<void> {
  if (Platform.OS !== 'android') return;
  const api = typeof Platform.Version === 'number' ? Platform.Version : 0;
  if (api >= 31) {
    const res = await PermissionsAndroid.requestMultiple([
      PermissionsAndroid.PERMISSIONS.BLUETOOTH_SCAN,
      PermissionsAndroid.PERMISSIONS.BLUETOOTH_CONNECT,
      PermissionsAndroid.PERMISSIONS.ACCESS_FINE_LOCATION,
    ]);
    const scan = res['android.permission.BLUETOOTH_SCAN'];
    const conn = res['android.permission.BLUETOOTH_CONNECT'];
    if (
      scan !== PermissionsAndroid.RESULTS.GRANTED ||
      conn !== PermissionsAndroid.RESULTS.GRANTED
    ) {
      throw new Error('Bluetooth izni reddedildi (SCAN/CONNECT).');
    }
  } else {
    const loc = await PermissionsAndroid.request(
      PermissionsAndroid.PERMISSIONS.ACCESS_FINE_LOCATION
    );
    if (loc !== PermissionsAndroid.RESULTS.GRANTED) {
      throw new Error('Konum izni BLE tarama için gerekli (Android <12).');
    }
  }
}

function isUltiName(name: string | null | undefined): boolean {
  if (!name) return false;
  const u = name.toUpperCase().replace(/\s+/g, '');
  return u.includes('ULTI-LIGHT') || u === 'ULTILIGHT';
}

/** Scan + connect first ULTI-LIGHT (desktop connect_bluetooth ile aynı rol). */
export async function connectBluetooth(): Promise<void> {
  if (!loadBle()) {
    throw new Error(
      'Bluetooth native modül yok. Android release/debug APK build edin (ble-plx).'
    );
  }
  await ensureBlePermissions();

  // Power on
  try {
    const state = await manager.state();
    if (state !== 'PoweredOn') {
      emit('failed', 'Bluetooth kapalı');
      throw new Error('Bluetooth kapalı — ayarlardan açın.');
    }
  } catch (e: any) {
    if (String(e?.message || e).includes('kapalı')) throw e;
  }

  // Drop previous link
  if (connectedId) {
    try {
      await manager.cancelDeviceConnection(connectedId);
    } catch {}
    connectedId = null;
    deviceRef = null;
  }

  emit('scanning');

  await new Promise<void>((resolve, reject) => {
    let settled = false;
    const finish = (err?: any) => {
      if (settled) return;
      settled = true;
      try {
        manager.stopDeviceScan();
      } catch {}
      if (err) reject(err);
      else resolve();
    };

    const timeout = setTimeout(() => {
      emit('failed', 'not_found');
      finish(new Error('No Ulti Light on Bluetooth. Press Scan to try again.'));
    }, 20000);

    manager.startDeviceScan(
      null,
      { allowDuplicates: false },
      async (error: any, device: any) => {
        if (error) {
          clearTimeout(timeout);
          emit('failed', String(error?.message || error));
          finish(error);
          return;
        }
        if (!device) return;
        const name = device.name || device.localName || '';
        if (!isUltiName(name)) return;

        clearTimeout(timeout);
        try {
          manager.stopDeviceScan();
        } catch {}

        emit('connecting', name);
        try {
          let d = await device.connect({ autoConnect: false, timeout: 15000 });
          d = await d.discoverAllServicesAndCharacteristics();
          // Optional MTU for longer WPASS lines
          try {
            await d.requestMTU(185);
          } catch {}

          connectedId = d.id;
          deviceRef = d;
          d.onDisconnected(() => {
            connectedId = null;
            deviceRef = null;
            emit('idle', 'disconnected');
          });
          emit('connected', name);
          finish();
        } catch (e: any) {
          connectedId = null;
          deviceRef = null;
          emit('failed', String(e?.message || e));
          finish(e);
        }
      }
    );
  });
}

/**
 * Write one text line + \\n to NUS RX (ESP host protocol).
 * Uses writeWithResponse first; falls back to withoutResponse.
 */
export async function sendLine(line: string): Promise<void> {
  if (!loadBle() || !connectedId) {
    throw new Error('No Bluetooth device linked.');
  }
  const payload = line.endsWith('\n') ? line : `${line}\n`;
  const b64 = utf8ToBase64(payload);

  const tryWrite = async (withResponse: boolean) => {
    if (withResponse) {
      await manager.writeCharacteristicWithResponseForDevice(
        connectedId,
        NUS.service,
        NUS.rx,
        b64
      );
    } else {
      await manager.writeCharacteristicWithoutResponseForDevice(
        connectedId,
        NUS.service,
        NUS.rx,
        b64
      );
    }
  };

  try {
    await tryWrite(true);
  } catch {
    await tryWrite(false);
  }
}

export async function sendLines(lines: string[]): Promise<void> {
  // Pace lines so ESP line parser never merges WSSID/WPASS/WAPPLY.
  for (let i = 0; i < lines.length; i++) {
    await sendLine(lines[i]);
    // Longer gap after each line; extra settle after WAPPLY for hard_disconnect.
    const gap = lines[i].toUpperCase().startsWith('WAPPLY') ? 250 : 150;
    await new Promise((r) => setTimeout(r, gap));
  }
}

export async function disconnectBle(): Promise<void> {
  if (manager && connectedId) {
    try {
      await manager.cancelDeviceConnection(connectedId);
    } catch {}
  }
  connectedId = null;
  deviceRef = null;
  emit('idle');
}
