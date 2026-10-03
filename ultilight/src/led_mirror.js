/** 12-LED strip mirror — replays ESP32 NeoPixel effects for diagnostics. */

export const LED_COUNT = 12;

const stripEl = () => document.getElementById("led-strip");
const statusEl = () => document.getElementById("led-mirror-status");
const logEl = () => document.getElementById("led-mirror-log");

let cancelToken = 0;
let gunshotColor = { r: 255, g: 180, b: 60 };
let gunshotRandom = true;
let gunshotRandomVivid = true;
let rngState = 0xa5a51234 >>> 0;

const RANDOM_PALETTE = [
  [255, 200, 80],
  [255, 220, 120],
  [80, 255, 160],
  [60, 220, 255],
  [160, 120, 255],
  [255, 140, 220],
  [120, 255, 220],
  [255, 180, 60],
  [200, 255, 100],
  [100, 200, 255],
];

const RANDOM_VIVID_PALETTE = [
  [255, 0, 0],
  [0, 0, 255],
  [0, 255, 0],
  [255, 255, 0],
  [0, 255, 255],
  [255, 0, 255],
  [255, 128, 0],
  [128, 0, 255],
  [0, 200, 80],
  [255, 255, 255],
];


/** Theme palette stops for music spectrum mirror (theme id from last known / default 0). */
let musicThemeId = 0;
export function setMusicThemeId(id) {
  musicThemeId = Math.max(0, Math.min(9, id | 0));
}

const THEME_STOPS = [
  [[18, 32, 72], [58, 118, 130], [120, 200, 230]],
  [[42, 20, 4], [130, 62, 14], [255, 160, 40]],
  [[52, 12, 8], [145, 48, 20], [255, 100, 40]],
  [[48, 36, 8], [155, 120, 28], [255, 220, 80]],
  [[14, 32, 12], [48, 105, 40], [100, 220, 80]],
  [[38, 14, 48], [100, 48, 120], [220, 120, 255]],
  [[48, 14, 24], [125, 48, 70], [255, 100, 140]],
  [[20, 38, 52], [78, 118, 138], [140, 220, 255]],
  [[30, 24, 58], [92, 75, 130], [180, 150, 255]],
  [[52, 20, 16], [140, 72, 52], [255, 150, 100]],
];

function lerpByte(a, b, t) {
  return Math.round(a + (b - a) * t);
}

function bandColor(ledI, level) {
  const stops = THEME_STOPS[musicThemeId] || THEME_STOPS[0];
  const t = ledI / Math.max(1, LED_COUNT - 1);
  let r, g, b;
  if (t < 0.5) {
    const u = t * 2;
    r = lerpByte(stops[0][0], stops[1][0], u);
    g = lerpByte(stops[0][1], stops[1][1], u);
    b = lerpByte(stops[0][2], stops[1][2], u);
  } else {
    const u = (t - 0.5) * 2;
    r = lerpByte(stops[1][0], stops[2][0], u);
    g = lerpByte(stops[1][1], stops[2][1], u);
    b = lerpByte(stops[1][2], stops[2][2], u);
  }
  const br = Math.max(level / 2, (level * level) / 255) / 255;
  return [
    Math.min(255, Math.round(r * br * 1.15)),
    Math.min(255, Math.round(g * br * 1.15)),
    Math.min(255, Math.round(b * br * 1.15)),
  ];
}

function parseSpectrumLine(line) {
  if (!line || (line[0] !== "M" && line[0] !== "m")) return null;
  const hex = line.slice(1);
  if (hex.length !== 24 || !/^[0-9a-fA-F]+$/.test(hex)) return null;
  const levels = [];
  for (let i = 0; i < LED_COUNT; i++) {
    levels.push(parseInt(hex.slice(i * 2, i * 2 + 2), 16));
  }
  return levels;
}

function paintSpectrum(levels) {
  const frame = levels.map((lv, i) => bandColor(i, lv));
  setFrame(frame, 255);
}

export function setGunshotColorHex(hex) {
  const h = hex.replace("#", "");
  if (h.length !== 6) return;
  gunshotColor = {
    r: parseInt(h.slice(0, 2), 16),
    g: parseInt(h.slice(2, 4), 16),
    b: parseInt(h.slice(4, 6), 16),
  };
}

export function setGunshotRandom(random, vivid) {
  gunshotRandom = Boolean(random);
  gunshotRandomVivid = Boolean(vivid);
}

function nextRandomIndex(paletteLen) {
  let x = rngState >>> 0;
  x ^= x << 13;
  x ^= x >>> 17;
  x ^= x << 5;
  rngState = x >>> 0;
  return x % paletteLen;
}

function colorForShot(ev = {}) {
  const random = ev.gunshot_random ?? gunshotRandom;
  const vivid = ev.gunshot_vivid ?? gunshotRandomVivid;
  if (random) {
    const palette = vivid ? RANDOM_VIVID_PALETTE : RANDOM_PALETTE;
    const [r, g, b] = palette[nextRandomIndex(palette.length)];
    return { r, g, b };
  }
  if (ev.gunshot_rgb) {
    const [r, g, b] = ev.gunshot_rgb;
    return { r, g, b };
  }
  return { ...gunshotColor };
}

function clamp(v) {
  return Math.max(0, Math.min(255, Math.round(v)));
}

function rgb(r, g, b, brightness = 255) {
  const scale = brightness / 255;
  return `rgb(${clamp(r * scale)}, ${clamp(g * scale)}, ${clamp(b * scale)})`;
}

function offColor() {
  return "rgb(18, 22, 32)";
}

function ensureStrip() {
  const root = stripEl();
  if (!root || root.childElementCount === LED_COUNT) return;
  root.innerHTML = "";
  for (let i = 0; i < LED_COUNT; i++) {
    const dot = document.createElement("div");
    dot.className = "led-dot";
    dot.dataset.index = String(i);
    dot.style.background = offColor();
    root.appendChild(dot);
  }
}

function setAll(r, g, b, brightness = 255) {
  ensureStrip();
  const color = rgb(r, g, b, brightness);
  for (const dot of stripEl()?.querySelectorAll(".led-dot") ?? []) {
    dot.style.background = color;
    dot.style.boxShadow = brightness > 20 ? `0 0 10px ${color}` : "none";
  }
}

function setFrame(frame, brightness = 255) {
  ensureStrip();
  const dots = stripEl()?.querySelectorAll(".led-dot") ?? [];
  for (let i = 0; i < LED_COUNT; i++) {
    const [r, g, b] = frame[i] ?? [0, 0, 0];
    const color = rgb(r, g, b, brightness);
    dots[i].style.background = color;
    dots[i].style.boxShadow = brightness > 20 ? `0 0 10px ${color}` : "none";
  }
}

function clearStrip() {
  setAll(0, 0, 0, 0);
}

function sleep(ms, token) {
  return new Promise((resolve, reject) => {
    const t = setTimeout(() => resolve(), ms);
    if (token !== cancelToken) {
      clearTimeout(t);
      reject(new Error("cancelled"));
    }
  });
}

async function solid(r, g, b, br, ms, token) {
  setAll(r, g, b, br);
  await sleep(ms, token);
}

async function blip(r, g, b, br, ms, token) {
  setAll(r, g, b, br);
  await sleep(ms, token);
  clearStrip();
}

function brighten(c, add) {
  return clamp(c + add);
}

async function playGunshot(token, ev = {}) {
  const { r, g, b } = colorForShot(ev);
  setAll(brighten(r, 20), brighten(g, 30), brighten(b, 40), 255);
  await sleep(16, token);
  setAll(r, g, b, 200);
  await sleep(10, token);
  setAll(Math.floor(r / 2), Math.floor(g / 3), Math.floor(b / 4), 80);
  await sleep(6, token);
  clearStrip();
}

async function playKill(token) {
  await solid(40, 255, 80, 255, 70, token);
  await solid(255, 220, 60, 255, 45, token);
  await blip(80, 255, 140, 255, 14, token);
  await blip(255, 200, 50, 220, 12, token);
  await solid(20, 120, 40, 140, 80, token);
  clearStrip();
}

async function playHeadshot(token) {
  for (let i = 0; i < 4; i++) {
    setAll(255, 255, 255, 255);
    await sleep(14, token);
    clearStrip();
    await sleep(10, token);
  }
  const off = [0, 0, 0];
  for (let lap = 0; lap < 2; lap++) {
    for (let pos = 0; pos < LED_COUNT; pos++) {
      const frame = Array.from({ length: LED_COUNT }, () => off);
      for (const [span, scale] of [[0, 255], [1, 190], [2, 110]]) {
        const idx = (pos + span) % LED_COUNT;
        frame[idx] = [
          clamp((40 * scale) / 255),
          clamp((220 * scale) / 255),
          clamp((255 * scale) / 255),
        ];
      }
      setFrame(frame, 255);
      await sleep(15, token);
    }
  }
  await solid(255, 0, 220, 255, 50, token);
  await solid(200, 0, 255, 230, 40, token);
  setAll(255, 255, 255, 255);
  await sleep(14, token);
  await solid(0, 140, 200, 150, 60, token);
  clearStrip();
}

async function playDeath(token) {
  await solid(255, 0, 0, 255, 50, token);
  const cycles = [
    [255, 0, 0, 250, 42],
    [255, 0, 0, 230, 40],
    [255, 0, 0, 210, 38],
    [255, 0, 0, 185, 36],
    [255, 0, 0, 150, 34],
    [255, 0, 0, 100, 32],
  ];
  for (const [r, g, b, br, ms] of cycles) {
    await solid(r, g, b, br, ms + 18 + 36 + 20 + 39, token);
  }
  clearStrip();
}

async function playHurt(token) {
  await blip(255, 255, 240, 255, 10, token);
  await sleep(22, token);
  await blip(255, 175, 50, 220, 12, token);
  await sleep(28, token);
  await blip(220, 130, 30, 150, 8, token);
}

async function playHit(token) {
  await blip(255, 230, 80, 220, 7, token);
}

async function playAssist(token) {
  await blip(80, 160, 255, 200, 10, token);
}

async function playRoundLive(token) {
  await blip(220, 220, 255, 200, 8, token);
}

async function playRoundWon(token) {
  await solid(40, 200, 90, 220, 70, token);
  await blip(80, 255, 140, 255, 12, token);
}

async function playRoundLost(token) {
  await solid(120, 20, 20, 160, 60, token);
  clearStrip();
}

async function playBombDefused(token) {
  await solid(40, 255, 120, 230, 55, token);
  await blip(80, 255, 180, 255, 14, token);
  await blip(60, 220, 255, 240, 12, token);
  await solid(30, 160, 90, 160, 70, token);
  clearStrip();
}

async function playSmokeThrown(token) {
  await solid(140, 140, 160, 140, 45, token);
  await solid(100, 105, 130, 180, 70, token);
  await solid(70, 75, 95, 120, 90, token);
  await solid(50, 52, 70, 80, 60, token);
  clearStrip();
}

async function playHeThrown(token) {
  await solid(255, 160, 40, 220, 35, token);
  await blip(255, 80, 20, 255, 10, token);
  await sleep(30, token);
  await solid(255, 50, 10, 255, 40, token);
  await blip(255, 120, 30, 200, 12, token);
  await solid(120, 30, 5, 100, 50, token);
  clearStrip();
}

async function playSmokedOverlay(level, token) {
  const l = level / 255;
  await solid(90 * l, 95 * l, 110 * l, 80 + 120 * l, 120, token);
  clearStrip();
}

async function playFlashedOverlay(level, token) {
  const l = level / 255;
  await solid(255 * l, 255 * l, 240 * l, 80 + 175 * l, 80, token);
  clearStrip();
}

async function playLolMilestone(digit, token) {
  switch (digit) {
    case "0":
      await solid(20, 60, 150, 100, 180, token);
      await solid(40, 110, 200, 180, 200, token);
      await solid(70, 170, 240, 240, 220, token);
      await solid(90, 200, 255, 250, 280, token);
      break;
    case "1":
      await solid(255, 140, 30, 220, 280, token);
      await solid(90, 50, 12, 110, 260, token);
      await solid(255, 140, 30, 220, 280, token);
      break;
    case "2":
      for (let i = 0; i < 3; i++) {
        await blip(175, 70, 230, 240, 70, token);
        await sleep(55, token);
      }
      await solid(110, 50, 190, 170, 280, token);
      break;
    case "3":
      await blip(255, 235, 80, 255, 130, token);
      await blip(255, 210, 60, 240, 75, token);
      await solid(255, 195, 50, 235, 520, token);
      break;
    case "4":
      await solid(80, 220, 230, 220, 220, token);
      await solid(40, 140, 160, 140, 220, token);
      await solid(15, 70, 85, 70, 220, token);
      break;
    case "5":
      await blip(255, 255, 255, 255, 85, token);
      await blip(255, 225, 65, 255, 95, token);
      await blip(60, 255, 110, 240, 75, token);
      await solid(255, 200, 55, 235, 500, token);
      break;
    case "6":
      await solid(200, 30, 35, 235, 260, token);
      await solid(8, 3, 4, 20, 140, token);
      await solid(110, 30, 90, 180, 340, token);
      await solid(30, 15, 50, 70, 380, token);
      break;
    default:
      break;
  }
  clearStrip();
}

async function playLolAbilitySlot(slot, token) {
  switch (slot) {
    case "Q":
      await blip(255, 90, 40, 255, 90, token);
      await blip(255, 160, 60, 200, 50, token);
      break;
    case "W":
      await blip(80, 180, 255, 250, 100, token);
      await solid(60, 140, 220, 180, 350, token);
      break;
    case "E":
      for (let pos = 0; pos < LED_COUNT * 1.4; pos++) {
        const frame = Array.from({ length: LED_COUNT }, () => [0, 0, 0]);
        const i = Math.floor(pos) % LED_COUNT;
        frame[i] = [255, 120, 40];
        if (i > 0) frame[i - 1] = [180, 80, 20];
        setFrame(frame, 255);
        await sleep(30, token);
      }
      break;
    case "R":
      await blip(255, 40, 120, 255, 120, token);
      await solid(200, 20, 80, 230, 450, token);
      break;
    default:
      await blip(120, 160, 255, 180, 60, token);
      break;
  }
  clearStrip();
}

async function playLolDeath(token) {
  await solid(255, 0, 0, 255, 50, token);
  for (let i = 0; i < 6; i++) {
    await solid(255, 0, 0, 250 - i * 25, 155, token);
  }
  clearStrip();
}

async function playWireLine(wireLine, token, ev = {}) {
  const levels = parseSpectrumLine(wireLine);
  if (levels) {
    paintSpectrum(levels);
    return;
  }
  const line = wireLine.toUpperCase();
  if (line === "F") return playGunshot(token, ev);
  if (line === "CK") return playKill(token);
  if (line === "CH") return playHeadshot(token);
  if (line === "CI") return playHit(token);
  if (line === "CX") return playDeath(token);
  if (line === "CV") return playHurt(token);
  if (line === "CA") return playAssist(token);
  if (line === "CR") return playRoundLive(token);
  if (line === "CW") return playRoundWon(token);
  if (line === "CL") return playRoundLost(token);
  if (line === "CD") return playBombDefused(token);
  if (line === "CM") return playSmokeThrown(token);
  if (line === "CE") return playHeThrown(token);
  if (line === "A") return blip(255, 220, 100, 255, 6, token);
  if (line === "B") return blip(80, 200, 255, 255, 12, token);
  if (line === "D") return playLolDeath(token);
  if (/^[0-6]$/.test(line)) return playLolMilestone(line, token);
  if (line.endsWith("Q") || line.endsWith("W") || line.endsWith("E") || line.endsWith("R")) {
    return playLolAbilitySlot(line.at(-1), token);
  }
  if (line.startsWith("CU")) {
    const level = parseInt(line.slice(2), 10) || 0;
    return playSmokedOverlay(level, token);
  }
  if (line.startsWith("CF")) {
    const level = parseInt(line.slice(2), 10) || 0;
    return playFlashedOverlay(level, token);
  }
  if (line.startsWith("CB")) {
    await blip(255, 60, 40, 220, 40, token);
    return;
  }
  await blip(120, 160, 255, 180, 60, token);
}

function pushLog(text, sent) {
  const el = logEl();
  if (!el) return;
  const row = document.createElement("div");
  row.className = "led-log-row";
  const tag = sent ? "→ ESP" : "✗ no link";
  row.innerHTML = `<span class="led-log-tag ${sent ? "is-ok" : "is-warn"}">${tag}</span><span>${text}</span>`;
  el.prepend(row);
  while (el.childElementCount > 8) el.lastChild.remove();
}

function setMirrorStatus(text, tone = "idle") {
  const el = statusEl();
  if (!el) return;
  el.textContent = text;
  el.classList.remove("is-ok", "is-warn", "is-active");
  if (tone === "ok") el.classList.add("is-ok");
  else if (tone === "warn") el.classList.add("is-warn");
  else if (tone === "active") el.classList.add("is-active");
}

export async function playMirrorEvent(ev) {
  const label = ev.label || ev.wire_line;
  const sent = Boolean(ev.sent_to_device);
  const wire = ev.wire_line || "";

  if (!sent) {
    setMirrorStatus("Event detected — ESP32 not connected, no mirror", "warn");
    return;
  }

  // Music spectrum: continuous paint, light status, no log spam
  const levels = parseSpectrumLine(wire);
  if (levels) {
    paintSpectrum(levels);
    const peak = Math.max(...levels);
    if (peak < 4) {
      setMirrorStatus("Music — quiet", "idle");
    } else {
      setMirrorStatus(`Music spectrum (peak ${peak})`, "active");
    }
    return;
  }

  const token = ++cancelToken;
  const repeat = Math.max(1, ev.repeat ?? 1);
  setMirrorStatus(`Playing: ${label}`, "active");
  pushLog(`${label} (${wire})`, true);

  try {
    for (let i = 0; i < repeat; i++) {
      await playWireLine(wire, token, ev);
      if (repeat > 1 && i < repeat - 1) await sleep(8, token);
    }
    setMirrorStatus("Mirror + ESP32 command sent", "ok");
  } catch {
    clearStrip();
  }
}

export function initLedMirror() {
  ensureStrip();
  clearStrip();
}
