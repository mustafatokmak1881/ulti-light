const { invoke } = window.__TAURI__.core;
const { getCurrentWebviewWindow } = window.__TAURI__.webviewWindow;
const { listen } = window.__TAURI__.event;

import {
  initLedMirror,
  playMirrorEvent,
  setGunshotColorHex,
  setGunshotRandom,
  setMusicThemeId,
} from "./led_mirror.js";

const setupPanel = document.getElementById("setup-panel");
const runningPanel = document.getElementById("running-panel");
const subtitle = document.getElementById("subtitle");
const autostart = document.getElementById("autostart");
const autostartRunning = document.getElementById("autostart-running");
const startBtn = document.getElementById("start-btn");
const hideBtn = document.getElementById("hide-btn");
const errorEl = document.getElementById("error");
const deviceBanner = document.getElementById("device-banner");
const usbBanner = deviceBanner;
const bleConnectionState = document.getElementById("ble-connection-state");
const bleConnectBtn = document.getElementById("ble-connect-btn");
const wifiConnectionState = document.getElementById("wifi-connection-state");
const wifiNetworkSelect = document.getElementById("wifi-network");
const wifiNetworkScanBtn = document.getElementById("wifi-network-scan-btn");
const wifiPassInput = document.getElementById("wifi-pass");
/** Last provisioned credentials (restored from app DB). */
let lastWifiSsid = "";
let lastWifiPassword = "";
const wifiProvisionBtn = document.getElementById("wifi-provision-btn");
const wifiProvisionMsg = document.getElementById("wifi-provision-msg");
const wifiRescanBtn = document.getElementById("wifi-rescan-btn");
const wifiDeviceList = document.getElementById("wifi-device-list");
const wifiDeviceItems = document.getElementById("wifi-device-items");
const statusDot = document.getElementById("status-dot");
const themeSelect = document.getElementById("theme-select");
const themeSwatch = document.getElementById("theme-swatch");
const ledModeSelect = document.getElementById("led-mode-select");
const cs2GunshotColor = document.getElementById("cs2-gunshot-color");
const cs2GunshotRandom = document.getElementById("cs2-gunshot-random");
const cs2GunshotRandomVivid = document.getElementById("cs2-gunshot-random-vivid");
const cs2GunshotRandomVividLabel = document.querySelector(".cs2-random-vivid-check");
const diagLogEl = document.getElementById("diag-log");
const diagChipsEl = document.getElementById("diag-chips");
const diagClearBtn = document.getElementById("diag-clear-btn");
const diagExportBtn = document.getElementById("diag-export-btn");
const diagExportMsg = document.getElementById("diag-export-msg");

let selectedTheme = 0;
let idleBrightness = 30;
let fxBrightness = 100;
let musicBrightness = 17;
/** Canonical defaults — Idle 30 / Game 100 / Music 17 */
const BRIGHTNESS_DEFAULTS = Object.freeze({ idle: 30, fx: 100, music: 17 });
/** Clears slider debounce so Default is not overwritten by a pending drag. */
let clearBrightnessPending = () => {};
let cs2GunshotColorHex = "#FFB43C";
let cs2GunshotRandomEnabled = true;
let cs2GunshotRandomVividEnabled = true;
let setupDone = false;
let themes = [];
let selectedLedMode = "auto";
let serialEverConnected = false;
let lastTransport = "none";
let diagBootstrapped = false;

const DEVICE_MSG_WAITING =
  "Wait for WiFi (same network), or Scan Bluetooth to push WiFi credentials.";
const DEVICE_MSG_DISCONNECTED =
  "Device disconnected — check WiFi/TCP (same network as this PC).";
const BLE_MSG = {
  scanning: "Scanning Bluetooth — looking for Ulti Light devices…",
  connecting: "Ulti Light found — establishing Bluetooth connection…",
  not_found: "No Ulti Light on Bluetooth. Press Connect to try again.",
  failed: "Bluetooth connection failed. Press Connect to try again.",
  unavailable: "Bluetooth is off or no adapter — turn on Bluetooth in Windows Settings.",
  idle: "Bluetooth idle — press Connect to scan and link.",
};
const TRANSPORT_LABEL = {
  usb: "WiFi",
  ble: "Bluetooth (setup)",
  wifi: "WiFi",
  both: "WiFi",
  none: "none",
};

function showError(msg) {
  errorEl.textContent = String(msg).replace(/^Error:\s*/i, "").trim();
  errorEl.classList.remove("hidden");
}

function setDeviceBanner(text, tone = "warn") {
  if (!deviceBanner) return;
  deviceBanner.textContent = text;
  deviceBanner.classList.remove("hidden", "is-info", "is-warn", "is-ok");
  if (tone === "info") deviceBanner.classList.add("is-info");
  else if (tone === "ok") deviceBanner.classList.add("is-ok");
  else deviceBanner.classList.add("is-warn");
}

function hideDeviceBanner() {
  if (!deviceBanner) return;
  deviceBanner.classList.add("hidden");
  deviceBanner.classList.remove("is-info", "is-warn", "is-ok");
}

function deviceBannerMessage(status) {
  const {
    connected = false,
    wifi_connected: wifiConnected = false,
    ble_phase: blePhase = "idle",
  } = status ?? {};

  if (connected) {
    return null;
  }
  if (blePhase === "scanning") {
    return { text: "Scanning Bluetooth — will push WiFi credentials after link…", tone: "info" };
  }
  if (blePhase === "connecting") {
    return { text: "Bluetooth linking — ready to push WiFi credentials…", tone: "info" };
  }
  if (blePhase === "failed") {
    return { text: "Bluetooth scan failed. Retry Scan.", tone: "warn" };
  }
  if (blePhase === "unavailable") {
    return { text: "Bluetooth off — turn on to provision WiFi credentials.", tone: "warn" };
  }
  if (blePhase === "not_found") {
    return { text: "No Ulti Light on Bluetooth. Power the device and Scan again.", tone: "warn" };
  }
  if (wifiConnected) {
    return null;
  }
  return {
    text: serialEverConnected
      ? "Device disconnected — check WiFi/TCP (same network)."
      : "Scan Bluetooth to push WiFi credentials, then wait for WiFi.",
    tone: "warn",
  };
}

function statusDotLabel(status) {
  const { connected = false, transport = "none", ble_phase: blePhase = "idle" } = status ?? {};
  if (connected) {
    const via = TRANSPORT_LABEL[transport] ?? transport;
    return via ? `● Running (${via})` : "● Running";
  }
  if (blePhase === "scanning") return "● Scanning Bluetooth";
  if (blePhase === "connecting") return "● Connecting Bluetooth";
  if (blePhase === "failed") return "● Bluetooth error";
  if (blePhase === "unavailable") return "● Bluetooth off";
  if (blePhase === "not_found") return "● Device not found";
  return "● Device not connected";
}

function subtitleLabel(status) {
  const {
    connected = false,
    transport = "none",
    wifi_connected: wifiConnected = false,
    ble_phase: blePhase = "idle",
  } = status ?? {};
  if (!setupDone) return "Setup";
  if (connected) return "Connected over WiFi";
  if (blePhase === "scanning") return "Scanning Bluetooth (WiFi setup)";
  if (blePhase === "connecting") return "Linking Bluetooth (WiFi setup)";
  if (wifiConnected) return "WiFi devices online";
  return "Waiting for WiFi";
}



function activityBadge(activity) {
  const a = String(activity || "idle").toLowerCase();
  const label =
    a === "music" ? "Music" : a === "game" ? "Game" : "Idle";
  const cls =
    a === "music" ? "act-music" : a === "game" ? "act-game" : "act-idle";
  return `<span class="activity-badge ${cls}">${label}</span>`;
}

function renderWifiDevices(status) {
  const infos = status?.wifi_device_infos ?? [];
  const legacy = status?.wifi_devices ?? [];
  const tcpCount = status?.wifi_tcp_count ?? 0;
  if (!wifiDeviceList || !wifiDeviceItems) return;

  const devices =
    infos.length > 0
      ? infos
      : legacy.map((entry) => {
          const ip = String(entry).split(":")[0];
          const port = String(entry).includes(":")
            ? String(entry).split(":")[1]
            : "42424";
          return {
            ip,
            port: Number(port) || 42424,
            activity: "idle",
            http_url: `http://${ip}/`,
            tcp_connected: false,
          };
        });

  if (!devices.length) {
    wifiDeviceList.hidden = true;
    wifiDeviceItems.innerHTML = "";
    return;
  }
  wifiDeviceList.hidden = false;
  const countLabel =
    devices.length === 1 ? "1 UltiLight" : `${devices.length} UltiLight`;
  const tcpLabel =
    tcpCount > 0
      ? ` · ${tcpCount} TCP control`
      : " · TCP connecting…";
  wifiDeviceItems.innerHTML =
    `<li class="wifi-count-row"><strong>${countLabel}</strong> discovered${tcpLabel}</li>` +
    devices
      .map((d) => {
        const ip = d.ip || "?";
        const port = d.port || 42424;
        const href = d.http_url || `http://${ip}/`;
        const act = d.activity || "idle";
        const tcpOk = d.tcp_connected === true;
        const tcpBadge = tcpOk
          ? `<span class="port-tag" style="color:#4ade80">TCP :42426</span>`
          : `<span class="port-tag" style="opacity:.7">TCP…</span>`;
        return `<li class="wifi-device-row">
          <a href="${href}" target="_blank" rel="noopener">${ip}</a>
          ${activityBadge(act)}
          ${tcpBadge}
          <span class="port-tag">UDP music :${port} · HTTP :80</span>
        </li>`;
      })
      .join("");
}

function wifiConnectionLabel(status) {
  const {
    wifi_connected: wifiConnected = false,
    wifi_count: wifiCount = 0,
    wifi_tcp_count: wifiTcpCount = 0,
    transport = "none",
  } = status ?? {};
  if (wifiConnected && wifiCount > 0) {
    const n = wifiCount === 1 ? "1 UltiLight" : `${wifiCount} UltiLight`;
    if (wifiTcpCount > 0) {
      return { text: `Online · ${n} · TCP control`, tone: "ok" };
    }
    return { text: `Discovered · ${n} · TCP connecting…`, tone: "info" };
  }
  if (transport === "wifi") {
    return { text: "Connected", tone: "ok" };
  }
  return { text: "Waiting for ULTI-HERE…", tone: "idle" };
}

function bleConnectionLabel(status) {
  const { ble_count: bleCount = 0, ble_phase: blePhase = "idle" } = status ?? {};

  if (blePhase === "connected" || bleCount > 0) {
    const n = bleCount === 1 ? "1 unit" : `${bleCount} units`;
    return { text: `Linked — ${n} (WiFi setup only)`, tone: "ok" };
  }
  if (blePhase === "scanning") {
    return { text: "Scanning…", tone: "scan" };
  }
  if (blePhase === "connecting") {
    return { text: "Connecting…", tone: "scan" };
  }
  if (blePhase === "failed") {
    return { text: "Scan error — retry", tone: "warn" };
  }
  if (blePhase === "unavailable") {
    return { text: "Bluetooth off", tone: "warn" };
  }
  if (blePhase === "not_found") {
    return { text: "No device found", tone: "warn" };
  }
  return { text: "Idle — Scan to provision WiFi", tone: "idle" };
}


function applyConnectionState(el, { text, tone }) {
  if (!el) return;
  el.textContent = text;
  el.classList.remove("is-ok", "is-info", "is-warn", "is-scan", "is-idle");
  if (tone === "ok") el.classList.add("is-ok");
  else if (tone === "info") el.classList.add("is-info");
  else if (tone === "warn") el.classList.add("is-warn");
  else if (tone === "scan") el.classList.add("is-scan");
  else el.classList.add("is-idle");
}

function syncConnectionPanel(status) {
  applyConnectionState(wifiConnectionState, wifiConnectionLabel(status));
  applyConnectionState(bleConnectionState, bleConnectionLabel(status));
  renderWifiDevices(status);
}

function syncDeviceUi(status) {
  const connected = Boolean(status?.connected);
  const transport = status?.transport ?? "none";

  if (connected) {
    serialEverConnected = true;
    lastTransport = transport;
  }

  const banner = deviceBannerMessage(status);
  if (banner) {
    setDeviceBanner(banner.text, banner.tone);
  } else {
    hideDeviceBanner();
  }

  if (statusDot) {
    statusDot.textContent = statusDotLabel(status);
    statusDot.classList.toggle("is-disconnected", !connected);
    statusDot.classList.toggle("is-scanning", status?.ble_phase === "scanning" || status?.ble_phase === "connecting");
  }

  if (subtitle) {
    subtitle.textContent = subtitleLabel(status);
  }

  syncConnectionPanel(status);

  if (bleConnectBtn) {
    const phase = status?.ble_phase ?? "idle";
    const busy = phase === "scanning" || phase === "connecting";
    const linked = Boolean(status?.ble_count > 0) || phase === "connected";
    bleConnectBtn.disabled = busy;
    if (busy) bleConnectBtn.textContent = "Scanning…";
    else if (linked) bleConnectBtn.textContent = "Rescan";
    else bleConnectBtn.textContent = "Scan";
  }
}


async function connectBluetooth() {
  if (bleConnectBtn) {
    bleConnectBtn.disabled = true;
    bleConnectBtn.textContent = "Scanning…";
  }
  try {
    await invoke("connect_bluetooth");
  } catch (e) {
    showError(e);
  }
  setTimeout(() => {
    refreshSerialStatus().finally(() => {
      if (!bleConnectBtn) return;
    });
  }, 400);
}

async function rescanWifi() {
  if (wifiRescanBtn) {
    wifiRescanBtn.disabled = true;
    wifiRescanBtn.textContent = "Scanning…";
  }
  if (wifiConnectionState) {
    wifiConnectionState.textContent = "Rescanning…";
  }
  try {
    const msg = await invoke("rescan_wifi");
    if (wifiProvisionMsg && typeof msg === "string") {
      // brief feedback without overwriting provision errors permanently
    }
  } catch (e) {
    showError(e);
  }
  // Poll until ULTI-HERE / TCP comes back (or timeout)
  let n = 0;
  const tick = () => {
    refreshSerialStatus().finally(() => {
      n += 1;
      if (n < 12) {
        setTimeout(tick, 500);
      } else if (wifiRescanBtn) {
        wifiRescanBtn.disabled = false;
        wifiRescanBtn.textContent = "Rescan";
      }
    });
  };
  setTimeout(tick, 300);
}

function formatSsidOption(net) {
  const name = net.ssid || "";
  const sig = typeof net.signal === "number" ? `${net.signal}%` : "";
  const lock = net.secured === false ? "open" : "";
  const bits = [sig, lock].filter(Boolean).join(" · ");
  return bits ? `${name}  (${bits})` : name;
}


function applySavedWifiCredentials() {
  if (wifiPassInput && lastWifiPassword !== undefined && lastWifiPassword !== null) {
    wifiPassInput.value = lastWifiPassword;
  }
  if (!wifiNetworkSelect || !lastWifiSsid) return;
  const exists = Array.from(wifiNetworkSelect.options).some((o) => o.value === lastWifiSsid);
  if (!exists) {
    const opt = document.createElement("option");
    opt.value = lastWifiSsid;
    opt.textContent = `${lastWifiSsid}  (last used)`;
    // Insert after placeholder if present
    if (wifiNetworkSelect.options.length > 0) {
      wifiNetworkSelect.add(opt, 1);
    } else {
      wifiNetworkSelect.appendChild(opt);
    }
  }
  wifiNetworkSelect.value = lastWifiSsid;
}

async function scanWifiSsids() {
  if (!wifiNetworkSelect) return;
  if (wifiNetworkScanBtn) {
    wifiNetworkScanBtn.disabled = true;
    wifiNetworkScanBtn.textContent = "Scanning…";
  }
  if (wifiProvisionMsg) wifiProvisionMsg.textContent = "Scanning nearby WiFi…";
  const prev = (wifiNetworkSelect.value || "").trim();
  try {
    const list = await invoke("scan_wifi_networks");
    wifiNetworkSelect.innerHTML = "";
    if (!Array.isArray(list) || list.length === 0) {
      const opt = document.createElement("option");
      opt.value = "";
      opt.textContent = "No networks found";
      wifiNetworkSelect.appendChild(opt);
      if (wifiProvisionMsg) wifiProvisionMsg.textContent = "No WiFi networks found.";
      return;
    }
    const placeholder = document.createElement("option");
    placeholder.value = "";
    placeholder.textContent = `Select network (${list.length})…`;
    wifiNetworkSelect.appendChild(placeholder);
    let restored = false;
    const prefer = prev || lastWifiSsid || "";
    for (const net of list) {
      if (!net?.ssid) continue;
      const opt = document.createElement("option");
      opt.value = net.ssid;
      opt.textContent = formatSsidOption(net);
      if (prefer && net.ssid === prefer) {
        opt.selected = true;
        restored = true;
      }
      wifiNetworkSelect.appendChild(opt);
    }
    if (!restored && lastWifiSsid) {
      const opt = document.createElement("option");
      opt.value = lastWifiSsid;
      opt.textContent = `${lastWifiSsid}  (last used)`;
      wifiNetworkSelect.appendChild(opt);
      wifiNetworkSelect.value = lastWifiSsid;
      restored = true;
    }
    if (!restored) wifiNetworkSelect.value = "";
    if (wifiProvisionMsg) {
      wifiProvisionMsg.textContent = `${list.length} network(s) — pick one, enter password, push.`;
    }
  } catch (e) {
    const t = typeof e === "string" ? e : e?.message || String(e);
    if (wifiProvisionMsg) wifiProvisionMsg.textContent = t;
    showError(t);
  } finally {
    if (wifiNetworkScanBtn) {
      wifiNetworkScanBtn.disabled = false;
      wifiNetworkScanBtn.textContent = "Scan";
    }
  }
}

async function provisionWifi() {
  const ssid = (wifiNetworkSelect?.value || "").trim();
  const password = wifiPassInput?.value || "";
  if (!ssid) {
    if (wifiProvisionMsg) wifiProvisionMsg.textContent = "Select a WiFi network (Scan first).";
    return;
  }
  // Empty = open network. Non-empty must be ≥8 (WPA); 1–7 freezes some ESP units on cyan.
  if (password.length > 0 && password.length < 8) {
    if (wifiProvisionMsg) {
      wifiProvisionMsg.textContent =
        "Open WiFi: leave password empty. WPA: at least 8 characters.";
    }
    return;
  }
  if (wifiProvisionBtn) wifiProvisionBtn.disabled = true;
  if (wifiProvisionMsg) wifiProvisionMsg.textContent = "Sending over Bluetooth…";
  try {
    const msg = await invoke("provision_wifi", { ssid, password });
    lastWifiSsid = ssid;
    lastWifiPassword = password;
    if (wifiProvisionMsg) {
      wifiProvisionMsg.textContent =
        msg + " — ESP rejoining WiFi; rescanning BLE/WiFi…";
    }
    // ESP drops links on WAPPLY; poll status while it comes back.
    try {
      await invoke("rescan_wifi");
    } catch (_) {}
    try {
      await invoke("connect_bluetooth");
    } catch (_) {}
    let n = 0;
    const tick = () => {
      refreshSerialStatus().finally(() => {
        n += 1;
        if (n < 16) setTimeout(tick, 500);
      });
    };
    setTimeout(tick, 400);
  } catch (e) {
    const t = typeof e === "string" ? e : e?.message || String(e);
    if (wifiProvisionMsg) wifiProvisionMsg.textContent = t;
    showError(t);
  } finally {
    if (wifiProvisionBtn) wifiProvisionBtn.disabled = false;
  }
}

let _statusRefreshInFlight = false;

async function refreshSerialStatus() {
  // Skip overlapping polls — prevents IPC queue pile-up when a call is slow.
  if (_statusRefreshInFlight) return;
  _statusRefreshInFlight = true;
  try {
    const status = await invoke("get_device_status");
    syncDeviceUi(status);
  } catch {
    try {
      const status = await invoke("get_serial_status");
      syncDeviceUi(status);
    } catch {
      syncDeviceUi({ connected: false, transport: "none", usb_connected: false, ble_phase: "idle" });
    }
  } finally {
    _statusRefreshInFlight = false;
  }
}

function levelToPercent(level) {
  return `${level}%`;
}

function themeById(id) {
  return themes.find((t) => t.id === id);
}

function populateThemeSelect() {
  if (!themeSelect) return;
  themeSelect.innerHTML = "";
  for (const t of themes) {
    const opt = document.createElement("option");
    opt.value = String(t.id);
    opt.textContent = t.name;
    themeSelect.appendChild(opt);
  }
}

function syncThemeSelection(id) {
  selectedTheme = id;
  if (themeSelect) {
    themeSelect.value = String(id);
  }
  const meta = themeById(id);
  if (themeSwatch && meta) {
    themeSwatch.style.background = meta.preview_hex;
  }
}

function syncBrightnessUi() {
  for (const slider of document.querySelectorAll(".brightness-slider")) {
    const kind = slider.dataset.kind;
    const level =
      kind === "idle" ? idleBrightness : kind === "music" ? musicBrightness : fxBrightness;
    slider.value = String(level);
    const label = document.querySelector(`.slider-value[data-kind="${kind}"]`);
    if (label) label.textContent = `%${level}`;
  }
}

function syncLedModeUi(mode) {
  selectedLedMode = mode === "off" ? "idle" : (mode || "auto");
  if (ledModeSelect) {
    ledModeSelect.value = selectedLedMode;
  }
}

async function applyLedMode(mode, persist) {
  const next = mode || "auto";
  try {
    const applied = await invoke("set_led_mode_cmd", { mode: next });
    selectedLedMode = applied;
    syncLedModeUi(applied);
  } catch (e) {
    showError(String(e));
    syncLedModeUi(selectedLedMode);
  }
}

function bindLedModeSelect() {
  if (!ledModeSelect) return;
  ledModeSelect.addEventListener("change", () => {
    applyLedMode(ledModeSelect.value, true);
  });
}

async function applyTheme(id, persist) {
  syncThemeSelection(id);
  if (!persist) return;
  try {
    const applied = await invoke("set_idle_theme", { theme: id });
    syncThemeSelection(applied);
  } catch (e) {
    showError(String(e));
  }
}

async function applyIdleBrightness(level, persist) {
  idleBrightness = level;
  syncBrightnessUi();
  if (!persist) return;
  try {
    idleBrightness = await invoke("set_idle_brightness", { level });
    syncBrightnessUi();
  } catch (e) {
    showError(String(e));
  }
}

async function applyFxBrightness(level, persist) {
  fxBrightness = level;
  syncBrightnessUi();
  if (!persist) return;
  try {
    fxBrightness = await invoke("set_fx_brightness", { level });
    syncBrightnessUi();
  } catch (e) {
    showError(String(e));
  }
}

function bindBrightnessSliders() {
  // Debounce WiFi writes while dragging — UI updates instantly, device gets final value.
  const timers = { idle: null, fx: null, music: null };
  const pending = { idle: null, fx: null, music: null };
  const DEBOUNCE_MS = 80;
  clearBrightnessPending = () => {
    for (const k of Object.keys(timers)) {
      if (timers[k]) clearTimeout(timers[k]);
      timers[k] = null;
      pending[k] = null;
    }
  };

  function flush(kind) {
    const level = pending[kind];
    if (level == null) return;
    pending[kind] = null;
    const persist = setupDone;
    if (kind === "idle") applyIdleBrightness(level, persist);
    else if (kind === "music") applyMusicBrightness(level, persist);
    else applyFxBrightness(level, persist);
  }

  for (const slider of document.querySelectorAll(".brightness-slider")) {
    const kind = slider.dataset.kind;
    if (!kind) continue;

    // Live UI only while dragging
    slider.addEventListener("input", () => {
      const level = Number(slider.value);
      if (kind === "idle") {
        idleBrightness = level;
      } else if (kind === "music") {
        musicBrightness = level;
      } else {
        fxBrightness = level;
      }
      syncBrightnessUi();
      pending[kind] = level;
      if (timers[kind]) clearTimeout(timers[kind]);
      timers[kind] = setTimeout(() => flush(kind), DEBOUNCE_MS);
    });

    // Always commit on release (change) so final value is never skipped
    slider.addEventListener("change", () => {
      if (timers[kind]) {
        clearTimeout(timers[kind]);
        timers[kind] = null;
      }
      pending[kind] = Number(slider.value);
      flush(kind);
    });
  }
}

async function applyMusicBrightness(level, persist) {
  try {
    musicBrightness = await invoke("set_music_brightness", { level });
    syncBrightnessUi();
  } catch (e) {
    showError(String(e));
  }
}


async function resetBrightnessDefaults() {
  errorEl.classList.add("hidden");
  // Cancel slider debounce so a pending drag cannot overwrite defaults.
  clearBrightnessPending();

  // Always show product defaults immediately (do not trust backend response).
  idleBrightness = BRIGHTNESS_DEFAULTS.idle;   // 30
  fxBrightness = BRIGHTNESS_DEFAULTS.fx;       // 100
  musicBrightness = BRIGHTNESS_DEFAULTS.music; // 17
  syncBrightnessUi();

  if (!setupDone) return;

  try {
    // Legacy reset command (may still write 50/100/100 on old binaries).
    try {
      await invoke("reset_brightness_defaults");
    } catch (_) {}

    // Force SQLite + ESP to the real product defaults every time.
    idleBrightness = await invoke("set_idle_brightness", {
      level: BRIGHTNESS_DEFAULTS.idle,
    });
    fxBrightness = await invoke("set_fx_brightness", {
      level: BRIGHTNESS_DEFAULTS.fx,
    });
    musicBrightness = await invoke("set_music_brightness", {
      level: BRIGHTNESS_DEFAULTS.music,
    });

    // Final lock — never leave UI on stale 50/100/100.
    idleBrightness = BRIGHTNESS_DEFAULTS.idle;
    fxBrightness = BRIGHTNESS_DEFAULTS.fx;
    musicBrightness = BRIGHTNESS_DEFAULTS.music;
    syncBrightnessUi();
  } catch (e) {
    showError(String(e));
    idleBrightness = BRIGHTNESS_DEFAULTS.idle;
    fxBrightness = BRIGHTNESS_DEFAULTS.fx;
    musicBrightness = BRIGHTNESS_DEFAULTS.music;
    syncBrightnessUi();
  }
}

function bindBrightnessDefaultButtons() {
  for (const btn of document.querySelectorAll("[data-reset-brightness]")) {
    btn.addEventListener("click", () => resetBrightnessDefaults());
  }
}

function bindThemeSelect() {
  if (!themeSelect) return;
  themeSelect.addEventListener("change", () => {
    applyTheme(Number(themeSelect.value), setupDone);
  });
}

function syncCs2GunshotUi() {
  if (!cs2GunshotColor) return;
  cs2GunshotColor.value = cs2GunshotColorHex;
  setGunshotColorHex(cs2GunshotColorHex);
  setGunshotRandom(cs2GunshotRandomEnabled, cs2GunshotRandomVividEnabled);
  cs2GunshotColor.disabled = cs2GunshotRandomEnabled;
  if (cs2GunshotRandom) {
    cs2GunshotRandom.checked = cs2GunshotRandomEnabled;
  }
  if (cs2GunshotRandomVivid) {
    cs2GunshotRandomVivid.checked = cs2GunshotRandomVividEnabled;
    cs2GunshotRandomVivid.disabled = !cs2GunshotRandomEnabled;
  }
  if (cs2GunshotRandomVividLabel) {
    cs2GunshotRandomVividLabel.classList.toggle("is-disabled", !cs2GunshotRandomEnabled);
  }
}

async function applyCs2GunshotColor(hex, persist) {
  cs2GunshotColorHex = hex;
  syncCs2GunshotUi();
  if (!persist) return;
  try {
    cs2GunshotColorHex = await invoke("set_cs2_gunshot_color", { colorHex: hex });
    syncCs2GunshotUi();
  } catch (e) {
    showError(String(e));
  }
}

async function applyCs2GunshotRandom(enabled, persist) {
  cs2GunshotRandomEnabled = enabled;
  if (!enabled) {
    cs2GunshotRandomVividEnabled = false;
  }
  syncCs2GunshotUi();
  if (!persist) return;
  try {
    cs2GunshotRandomEnabled = await invoke("set_cs2_gunshot_random", { random: enabled });
    if (!enabled && cs2GunshotRandomVivid) {
      cs2GunshotRandomVividEnabled = await invoke("set_cs2_gunshot_random_vivid", { vivid: false });
    }
    syncCs2GunshotUi();
  } catch (e) {
    showError(String(e));
  }
}

async function applyCs2GunshotRandomVivid(enabled, persist) {
  if (!cs2GunshotRandomEnabled) return;
  cs2GunshotRandomVividEnabled = enabled;
  syncCs2GunshotUi();
  if (!persist) return;
  try {
    cs2GunshotRandomVividEnabled = await invoke("set_cs2_gunshot_random_vivid", { vivid: enabled });
    syncCs2GunshotUi();
  } catch (e) {
    showError(String(e));
  }
}

async function resetCs2GunshotDefaults() {
  errorEl.classList.add("hidden");
  try {
    if (setupDone) {
      const status = await invoke("reset_cs2_gunshot_defaults");
      cs2GunshotColorHex = status.color;
      cs2GunshotRandomEnabled = status.random;
      cs2GunshotRandomVividEnabled = status.vivid;
    } else {
      cs2GunshotColorHex = "#FFB43C";
      cs2GunshotRandomEnabled = true;
      cs2GunshotRandomVividEnabled = true;
    }
    syncCs2GunshotUi();
  } catch (e) {
    showError(String(e));
  }
}

function bindCs2GunshotControls() {
  if (cs2GunshotColor) {
    cs2GunshotColor.addEventListener("input", () => {
      applyCs2GunshotColor(cs2GunshotColor.value, setupDone);
    });
  }
  if (cs2GunshotRandom) {
    cs2GunshotRandom.addEventListener("change", () => {
      applyCs2GunshotRandom(cs2GunshotRandom.checked, setupDone);
    });
  }
  if (cs2GunshotRandomVivid) {
    cs2GunshotRandomVivid.addEventListener("change", () => {
      applyCs2GunshotRandomVivid(cs2GunshotRandomVivid.checked, setupDone);
    });
  }
  for (const btn of document.querySelectorAll("[data-reset-cs2-gunshot]")) {
    btn.addEventListener("click", () => resetCs2GunshotDefaults());
  }
}

function showRunning(autostartEnabled, themeId) {
  setupPanel.classList.add("hidden");
  runningPanel.classList.remove("hidden");
  autostartRunning.checked = autostartEnabled;
  syncThemeSelection(themeId);
  syncBrightnessUi();
  syncCs2GunshotUi();
  initLedMirror();
  refreshSerialStatus();
  bootstrapDiagLog();
}

async function triggerLedTest(wireLine) {
  errorEl.classList.add("hidden");
  try {
    await invoke("test_led_wire_line", { wireLine });
  } catch (e) {
    showError(String(e));
  }
}

function bindLedDiagnostic() {
  initLedMirror();
  for (const btn of document.querySelectorAll(".led-test-btn[data-wire]")) {
    btn.addEventListener("click", () => {
      triggerLedTest(btn.dataset.wire);
    });
  }
  listen("led-mirror", (event) => {
    playMirrorEvent(event.payload ?? {});
  });
}

function diagLevelClass(level) {
  const l = String(level ?? "INFO").toUpperCase();
  if (l === "OK") return "is-ok";
  if (l === "WARN") return "is-warn";
  if (l === "ERR") return "is-err";
  return "";
}

function renderDiagRow(entry) {
  if (!diagLogEl || !entry) return;
  const row = document.createElement("div");
  row.className = "diag-log-row";

  const time = document.createElement("span");
  time.className = "diag-log-time";
  time.textContent = entry.time ?? "";

  const tag = document.createElement("span");
  tag.className = `diag-log-tag ${diagLevelClass(entry.level)}`;
  tag.textContent = entry.tag ?? "";

  const msg = document.createElement("span");
  msg.className = "diag-log-msg";
  msg.textContent = entry.message ?? "";

  row.append(time, tag, msg);
  diagLogEl.appendChild(row);
  while (diagLogEl.childElementCount > 120) {
    diagLogEl.removeChild(diagLogEl.firstElementChild);
  }
  diagLogEl.scrollTop = diagLogEl.scrollHeight;
}

function renderDiagChips(snapshot) {
  if (!diagChipsEl || !snapshot) return;
  const { status = {}, esp_connected: espConnected = false, esp_transport: espTransport = "none" } =
    snapshot;

  const chips = [
    {
      label: status.cs2_gsi_live ? "CS2 GSI live" : "CS2 GSI silent",
      tone: status.cs2_gsi_live ? "ok" : "warn",
    },
    {
      label: status.cs2_in_match ? "In match" : "Not in match",
      tone: status.cs2_in_match ? "ok" : "warn",
    },
    {
      label: espConnected ? `ESP connected (${espTransport})` : "ESP not connected",
      tone: espConnected ? "ok" : "err",
    },
  ];

  if (status.cs2_map) {
    chips.push({ label: `Map: ${status.cs2_map}`, tone: "ok" });
  }
  if (status.last_fire_summary) {
    chips.push({ label: `Last fire: ${status.last_fire_summary}`, tone: "ok" });
  }

  diagChipsEl.innerHTML = "";
  for (const chip of chips) {
    const el = document.createElement("span");
    el.className = `diag-chip is-${chip.tone}`;
    el.textContent = chip.label;
    diagChipsEl.appendChild(el);
  }
}

function renderDiagSnapshot(snapshot) {
  if (!snapshot || !diagLogEl) return;
  diagLogEl.innerHTML = "";
  for (const entry of snapshot.entries ?? []) {
    renderDiagRow(entry);
  }
  renderDiagChips(snapshot);
}

async function refreshDiagSnapshot() {
  if (!setupDone) return;
  try {
    const snapshot = await invoke("get_diag_snapshot");
    renderDiagChips(snapshot);
  } catch {
    /* ignore */
  }
}

async function bootstrapDiagLog() {
  if (!setupDone || diagBootstrapped) return;
  diagBootstrapped = true;
  try {
    const snapshot = await invoke("get_diag_snapshot");
    renderDiagSnapshot(snapshot);
  } catch {
    diagBootstrapped = false;
  }
}

function bindDiagPanel() {
  listen("diag-log", (event) => {
    renderDiagRow(event.payload ?? {});
  });

  if (diagClearBtn) {
    diagClearBtn.addEventListener("click", async () => {
      try {
        await invoke("clear_diag_log_cmd");
        if (diagLogEl) diagLogEl.innerHTML = "";
        if (diagExportMsg) diagExportMsg.classList.add("hidden");
      } catch (e) {
        showError(String(e));
      }
    });
  }

  if (diagExportBtn) {
    diagExportBtn.addEventListener("click", async () => {
      if (diagExportMsg) diagExportMsg.classList.add("hidden");
      try {
        const path = await invoke("export_diag_log_cmd");
        if (diagExportMsg) {
          diagExportMsg.textContent = `Saved: ${path}`;
          diagExportMsg.classList.remove("hidden");
        }
      } catch (e) {
        showError(String(e));
      }
    });
  }
}

async function refresh() {
  try {
    themes = await invoke("list_idle_themes");
    populateThemeSelect();
    const status = await invoke("get_setup_status");
    setupDone = status.setup_done;
    selectedTheme = status.idle_theme ?? 0;
    idleBrightness = status.idle_brightness ?? BRIGHTNESS_DEFAULTS.idle;
    fxBrightness = status.fx_brightness ?? BRIGHTNESS_DEFAULTS.fx;
    musicBrightness = status.music_brightness ?? BRIGHTNESS_DEFAULTS.music;
    cs2GunshotColorHex = status.cs2_gunshot_color ?? "#FFB43C";
    cs2GunshotRandomEnabled = status.cs2_gunshot_random ?? true;
    cs2GunshotRandomVividEnabled = status.cs2_gunshot_random_vivid ?? true;
    syncThemeSelection(selectedTheme);
    try { setMusicThemeId(selectedTheme); } catch (_) {}
    selectedLedMode = status.led_mode || "auto";
    syncLedModeUi(selectedLedMode);
    syncBrightnessUi();
    syncCs2GunshotUi();
    lastWifiSsid = status.wifi_ssid || "";
    lastWifiPassword = status.wifi_password || "";
    applySavedWifiCredentials();
    // Bridge starts with the app — no separate setup gate.
    setupDone = true;
    showRunning(status.autostart_enabled, selectedTheme);
    if (setupPanel) setupPanel.classList.add("hidden");
    await refreshSerialStatus();
  } catch (e) {
    showError(String(e));
  }
}

if (startBtn) {
  startBtn.addEventListener("click", async () => {
    startBtn.disabled = true;
    errorEl.classList.add("hidden");
    try {
      await invoke("complete_setup", {
        autostart: !!(autostart && autostart.checked),
        idleTheme: selectedTheme,
        idleBrightness,
        fxBrightness,
      });
      setupDone = true;
      showRunning(!!(autostart && autostart.checked), selectedTheme);
    } catch (e) {
      showError(String(e));
      startBtn.disabled = false;
    }
  });
}

if (autostartRunning) {
  autostartRunning.addEventListener("change", async () => {
    try {
      await invoke("set_autostart", { enabled: autostartRunning.checked });
    } catch (e) {
      showError(String(e));
      autostartRunning.checked = !autostartRunning.checked;
    }
  });
}

if (hideBtn) {
  hideBtn.addEventListener("click", async () => {
    await getCurrentWebviewWindow().hide();
  });
}

bindBrightnessSliders();
bindBrightnessDefaultButtons();
bindThemeSelect();
bindLedModeSelect();
// Advanced panels removed from UI — keep binds no-op safe if stubs exist
try { bindCs2GunshotControls(); } catch (_) {}
try { bindLedDiagnostic(); } catch (_) {}
try { bindDiagPanel(); } catch (_) {}
listen("settings-opened", () => refresh());
refresh();
setInterval(refreshSerialStatus, 2000);

if (bleConnectBtn) bleConnectBtn.addEventListener("click", () => { connectBluetooth(); });
if (wifiRescanBtn) wifiRescanBtn.addEventListener("click", () => { rescanWifi(); });
if (wifiNetworkScanBtn) wifiNetworkScanBtn.addEventListener("click", () => { scanWifiSsids(); });
if (wifiProvisionBtn) wifiProvisionBtn.addEventListener("click", () => { provisionWifi(); });
// Populate SSID list on startup (user only selects + enters password).
setTimeout(() => { scanWifiSsids().catch(() => {}); }, 600);
