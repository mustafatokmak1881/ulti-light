const { invoke } = window.__TAURI__.core;
const { getCurrentWebviewWindow } = window.__TAURI__.webviewWindow;
const { listen } = window.__TAURI__.event;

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
const usbConnectionState = document.getElementById("usb-connection-state");
const bleConnectionState = document.getElementById("ble-connection-state");
const statusDot = document.getElementById("status-dot");
const themeSelect = document.getElementById("theme-select");
const themeSwatch = document.getElementById("theme-swatch");
const cs2GunshotColor = document.getElementById("cs2-gunshot-color");
const cs2GunshotRandom = document.getElementById("cs2-gunshot-random");
const cs2GunshotRandomVivid = document.getElementById("cs2-gunshot-random-vivid");
const cs2GunshotRandomVividLabel = document.querySelector(".cs2-random-vivid-check");

let selectedTheme = 0;
let idleBrightness = 50;
let fxBrightness = 100;
let cs2GunshotColorHex = "#FFB43C";
let cs2GunshotRandomEnabled = true;
let cs2GunshotRandomVividEnabled = true;
let setupDone = false;
let themes = [];
let serialEverConnected = false;
let lastTransport = "none";

const DEVICE_MSG_WAITING =
  "Ulti Light aranıyor — önce Bluetooth, USB yedek olarak kullanılır.";
const DEVICE_MSG_DISCONNECTED =
  "Cihaz ayrıldı — Bluetooth yeniden bağlanıyor veya USB yedeğini kontrol edin.";
const BLE_MSG = {
  scanning: "Bluetooth taranıyor — Ulti Light cihazı aranıyor…",
  connecting: "Ulti Light bulundu — Bluetooth bağlantısı kuruluyor…",
  not_found: "Bluetooth taraması bitti — Ulti Light bulunamadı. USB yedek olarak kullanılabilir.",
  failed: "Bluetooth taraması veya bağlantısı başarısız — yeniden deneniyor…",
  unavailable: "Bluetooth kapalı veya adaptör yok — Windows Ayarlar'dan Bluetooth'u açın.",
  idle: "Bluetooth taraması hazırlanıyor…",
};
const USB_MSG = {
  fallback: "USB yedek — Bluetooth bulunamazsa kullanılır.",
};

const TRANSPORT_LABEL = {
  usb: "USB",
  ble: "Bluetooth",
  none: "",
};

const ERROR_TR = {
  "invalid color hex": "Geçersiz renk kodu.",
  "failed to enqueue theme on serial port": "Tema ESP32'ye gönderilemedi. Bağlantıyı kontrol edin.",
  "failed to enqueue brightness on serial port": "Parlaklık ESP32'ye gönderilemedi. Bağlantıyı kontrol edin.",
  "failed to enqueue idle brightness on serial port": "Bekleme parlaklığı gönderilemedi. Bağlantıyı kontrol edin.",
  "failed to enqueue effects brightness on serial port": "Oyun parlaklığı gönderilemedi. Bağlantıyı kontrol edin.",
  "failed to enqueue CS2 gunshot color on serial port": "CS2 ateş rengi gönderilemedi. Bağlantıyı kontrol edin.",
  "failed to enqueue CS2 gunshot random on serial port": "CS2 rastgele ateş ayarı gönderilemedi. Bağlantıyı kontrol edin.",
  "failed to enqueue CS2 gunshot vivid random on serial port": "CS2 canlı rastgele ayarı gönderilemedi. Bağlantıyı kontrol edin.",
  "database lock poisoned": "Veritabanı kilidi bozuldu.",
};

function translateError(msg) {
  const raw = String(msg).replace(/^Error:\s*/i, "").trim();
  return ERROR_TR[raw] ?? raw;
}

function showError(msg) {
  errorEl.textContent = translateError(msg);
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
    usb_connected: usbConnected = false,
    ble_phase: blePhase = "idle",
  } = status ?? {};

  if (connected) {
    return null;
  }

  if (blePhase === "scanning") {
    return { text: BLE_MSG.scanning, tone: "info" };
  }
  if (blePhase === "connecting") {
    return { text: BLE_MSG.connecting, tone: "info" };
  }
  if (blePhase === "failed") {
    return { text: BLE_MSG.failed, tone: "warn" };
  }
  if (blePhase === "unavailable") {
    return { text: BLE_MSG.unavailable, tone: "warn" };
  }
  if (blePhase === "not_found") {
    if (usbConnected) {
      return { text: `${BLE_MSG.not_found} USB bağlı — yedek olarak kullanılıyor.`, tone: "info" };
    }
    return { text: BLE_MSG.not_found, tone: "warn" };
  }
  if (blePhase === "idle") {
    if (serialEverConnected) {
      return { text: DEVICE_MSG_DISCONNECTED, tone: "warn" };
    }
    if (usbConnected) {
      return { text: `${BLE_MSG.idle} ${USB_MSG.fallback}`, tone: "info" };
    }
    return { text: `${BLE_MSG.idle} ${DEVICE_MSG_WAITING}`, tone: "warn" };
  }

  return {
    text: serialEverConnected ? DEVICE_MSG_DISCONNECTED : DEVICE_MSG_WAITING,
    tone: "warn",
  };
}

function statusDotLabel(status) {
  const { connected = false, transport = "none", ble_phase: blePhase = "idle" } = status ?? {};
  if (connected) {
    const via = TRANSPORT_LABEL[transport] ?? transport;
    return via ? `● Çalışıyor (${via})` : "● Çalışıyor";
  }
  if (blePhase === "scanning") return "● Bluetooth taranıyor";
  if (blePhase === "connecting") return "● Bluetooth bağlanıyor";
  if (blePhase === "failed") return "● Bluetooth hatası";
  if (blePhase === "unavailable") return "● Bluetooth kapalı";
  if (blePhase === "not_found") return "● Cihaz bulunamadı";
  return "● Cihaz bağlı değil";
}

function subtitleLabel(status) {
  const { connected = false, usb_connected: usbConnected = false, ble_phase: blePhase = "idle", transport = "none" } =
    status ?? {};
  if (!setupDone) return "Kurulum";
  if (connected && transport === "ble") return "Bluetooth üzerinden";
  if (connected) return "Arka planda";
  if (blePhase === "scanning") return "Bluetooth taranıyor";
  if (blePhase === "connecting") return "Bluetooth bağlanıyor";
  if (blePhase === "failed") return "Bluetooth yeniden deneniyor";
  if (blePhase === "unavailable") return "Bluetooth kapalı";
  if (blePhase === "not_found" && usbConnected) return "USB yedek bağlantı";
  if (blePhase === "not_found") return "Cihaz aranıyor";
  if (usbConnected) return "Bluetooth bekleniyor";
  return "Bluetooth veya USB bekleniyor";
}

function usbConnectionLabel(status) {
  const {
    connected = false,
    transport = "none",
    usb_connected: usbConnected = false,
  } = status ?? {};

  if (usbConnected && transport === "usb" && connected) {
    return { text: "Bağlı (yedek)", tone: "ok" };
  }
  if (usbConnected && transport === "ble") {
    return { text: "Bağlı — kullanılmıyor", tone: "idle" };
  }
  if (usbConnected) {
    return { text: "Bağlı — Bluetooth bekleniyor", tone: "info" };
  }
  return { text: "Yedek — takılı değil", tone: "idle" };
}

function bleConnectionLabel(status) {
  const { connected = false, transport = "none", ble_phase: blePhase = "idle" } = status ?? {};

  if (transport === "ble" && connected) {
    return { text: "Bağlı — aktif", tone: "ok" };
  }
  if (blePhase === "connected") {
    return { text: "Bağlı — aktif", tone: "ok" };
  }
  if (blePhase === "scanning") {
    return { text: "Taranıyor…", tone: "scan" };
  }
  if (blePhase === "connecting") {
    return { text: "Bağlanıyor…", tone: "scan" };
  }
  if (blePhase === "failed") {
    return { text: "Tarama/bağlantı hatası — yeniden deneniyor", tone: "warn" };
  }
  if (blePhase === "unavailable") {
    return { text: "Bluetooth kapalı veya adaptör yok", tone: "warn" };
  }
  if (blePhase === "not_found") {
    return { text: "Tarama bitti — cihaz bulunamadı", tone: "warn" };
  }
  return { text: "Hazırlanıyor…", tone: "idle" };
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
  applyConnectionState(bleConnectionState, bleConnectionLabel(status));
  applyConnectionState(usbConnectionState, usbConnectionLabel(status));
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
}

async function refreshSerialStatus() {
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
    const level = kind === "idle" ? idleBrightness : fxBrightness;
    slider.value = String(level);
    const row = slider.closest(".slider-row");
    const valueEl = row?.querySelector(`.slider-value[data-kind="${kind}"]`);
    if (valueEl) valueEl.textContent = levelToPercent(level);
  }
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
  for (const slider of document.querySelectorAll(".brightness-slider")) {
    slider.addEventListener("input", () => {
      const level = Number(slider.value);
      const persist = setupDone;
      if (slider.dataset.kind === "idle") {
        applyIdleBrightness(level, persist);
      } else {
        applyFxBrightness(level, persist);
      }
    });
  }
}

async function resetBrightnessDefaults() {
  errorEl.classList.add("hidden");
  try {
    if (setupDone) {
      const status = await invoke("reset_brightness_defaults");
      idleBrightness = status.idle;
      fxBrightness = status.fx;
    } else {
      idleBrightness = 50;
      fxBrightness = 100;
    }
    syncBrightnessUi();
  } catch (e) {
    showError(String(e));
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
  refreshSerialStatus();
}

async function refresh() {
  try {
    themes = await invoke("list_idle_themes");
    populateThemeSelect();
    const status = await invoke("get_setup_status");
    setupDone = status.setup_done;
    selectedTheme = status.idle_theme ?? 0;
    idleBrightness = status.idle_brightness ?? 50;
    fxBrightness = status.fx_brightness ?? 100;
    cs2GunshotColorHex = status.cs2_gunshot_color ?? "#FFB43C";
    cs2GunshotRandomEnabled = status.cs2_gunshot_random ?? true;
    cs2GunshotRandomVividEnabled = status.cs2_gunshot_random_vivid ?? true;
    syncThemeSelection(selectedTheme);
    syncBrightnessUi();
    syncCs2GunshotUi();
    if (setupDone) {
      showRunning(status.autostart_enabled, selectedTheme);
    } else {
      setupPanel.classList.remove("hidden");
      runningPanel.classList.add("hidden");
      subtitle.textContent = "Kurulum";
    }
    await refreshSerialStatus();
  } catch (e) {
    showError(String(e));
  }
}

startBtn.addEventListener("click", async () => {
  startBtn.disabled = true;
  errorEl.classList.add("hidden");
  try {
    await invoke("complete_setup", {
      autostart: autostart.checked,
      idleTheme: selectedTheme,
      idleBrightness,
      fxBrightness,
    });
    setupDone = true;
    showRunning(autostart.checked, selectedTheme);
  } catch (e) {
    showError(String(e));
    startBtn.disabled = false;
  }
});

autostartRunning.addEventListener("change", async () => {
  try {
    await invoke("set_autostart", { enabled: autostartRunning.checked });
  } catch (e) {
    showError(String(e));
    autostartRunning.checked = !autostartRunning.checked;
  }
});

hideBtn.addEventListener("click", async () => {
  await getCurrentWebviewWindow().hide();
});

bindBrightnessSliders();
bindBrightnessDefaultButtons();
bindThemeSelect();
bindCs2GunshotControls();
listen("settings-opened", () => refresh());
refresh();
setInterval(refreshSerialStatus, 800);
