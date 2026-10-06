/**
 * Phone audio energy → ESP over WiFi UDP (identical 10-byte frames to desktop).
 */

import { encodeBinaryFrame, levelToBands, silenceBands } from '@/services/musicFrame';
import { sendRaw, startUdpDiscovery } from '@/services/udpLink';

let seq = 0;
let timer: ReturnType<typeof setInterval> | null = null;
let running = false;
let lastLevel = 0;

export function isPhoneMusicRunning(): boolean {
  return running;
}

/** 0..1 from metering / analyzer */
export function pushMusicLevel(level01: number) {
  const v = Math.max(0, Math.min(1, level01));
  // attack fast, so peaks hit LEDs
  lastLevel = v > lastLevel ? v : lastLevel * 0.6 + v * 0.4;
}

function tick() {
  seq = (seq + 1) & 0xffff;
  const bands = lastLevel < 0.025 ? silenceBands() : levelToBands(lastLevel);
  sendRaw(encodeBinaryFrame(bands, seq));
  lastLevel *= 0.88;
}

export async function startPhoneMusicUdp(): Promise<void> {
  await startUdpDiscovery();
  if (running) return;
  running = true;
  timer = setInterval(tick, 50);
}

export function stopPhoneMusicUdp() {
  running = false;
  if (timer) {
    clearInterval(timer);
    timer = null;
  }
  for (let i = 0; i < 4; i++) {
    seq = (seq + 1) & 0xffff;
    sendRaw(encodeBinaryFrame(silenceBands(), seq));
  }
  lastLevel = 0;
}
