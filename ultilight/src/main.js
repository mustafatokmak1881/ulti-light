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
const usbBanner = document.getElementById("usb-banner");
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

const USB_MSG_WAITING = "USB bağlı değil — Ulti Light cihazını bilgisayara takın.";
const USB_MSG_DISCONNECTED = "Cihaz ayrıldı — Ulti Light'ı bilgisayara tekrar takın.";

const ERROR_TR = {
  "invalid color hex": "Geçersiz renk kodu.",
  "failed to enqueue theme on serial port": "Tema ESP32'ye gönderilemedi. USB bağlantısını kontrol edin.",
  "failed to enqueue brightness on serial port": "Parlaklık ESP32'ye gönderilemedi. USB bağlantısını kontrol edin.",
  "failed to enqueue idle brightness on serial port": "Bekleme parlaklığı gönderilemedi. USB bağlantısını kontrol edin.",
  "failed to enqueue effects brightness on serial port": "Oyun parlaklığı gönderilemedi. USB bağlantısını kontrol edin.",
  "failed to enqueue CS2 gunshot color on serial port": "CS2 ateş rengi gönderilemedi. USB bağlantısını kontrol edin.",
  "failed to enqueue CS2 gunshot random on serial port": "CS2 rastgele ateş ayarı gönderilemedi. USB bağlantısını kontrol edin.",
  "failed to enqueue CS2 gunshot vivid random on serial port": "CS2 canlı rastgele ayarı gönderilemedi. USB bağlantısını kontrol edin.",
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

function syncUsbUi(connected) {
  if (connected) {
    serialEverConnected = true;
  }

  if (usbBanner) {
    if (connected) {
      usbBanner.classList.add("hidden");
    } else {
      usbBanner.textContent = serialEverConnected ? USB_MSG_DISCONNECTED : USB_MSG_WAITING;
      usbBanner.classList.remove("hidden");
    }
  }

  if (statusDot && setupDone) {
    statusDot.textContent = connected ? "● Çalışıyor" : "● Cihaz bağlı değil";
    statusDot.classList.toggle("is-disconnected", !connected);
  }

  if (subtitle && setupDone) {
    subtitle.textContent = connected ? "Arka planda" : "USB bekleniyor";
  }
}

async function refreshSerialStatus() {
  try {
    const status = await invoke("get_serial_status");
    syncUsbUi(Boolean(status.connected));
  } catch {
    syncUsbUi(false);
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

function bindWifiPanel() {
  const ssidEl = document.getElementById("wifi-ssid");
  const passEl = document.getElementById("wifi-pass");
  const btn = document.getElementById("wifi-connect-btn");
  const statusEl = document.getElementById("wifi-status");
  const linkEl = document.getElementById("wifi-panel-link");
  if (!btn || !ssidEl || !passEl) return;

  btn.addEventListener("click", async () => {
    errorEl.classList.add("hidden");
    statusEl.textContent = "Bağlanma deneniyor — SSID/parola USB ile gönderiliyor…";
    statusEl.classList.remove("muted");
    try {
      const result = await invoke("provision_wifi", {
        ssid: ssidEl.value,
        password: passEl.value,
      });
      statusEl.textContent = result.message;
      if (linkEl && result.panel_url) {
        linkEl.href = result.panel_url;
        linkEl.textContent = `Ayar paneli → ${result.panel_url}`;
        linkEl.classList.remove("hidden");
      }
    } catch (e) {
      statusEl.textContent = "Wi‑Fi provision başarısız.";
      showError(String(e));
    }
  });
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
  subtitle.textContent = "Arka planda";
  autostartRunning.checked = autostartEnabled;
  syncThemeSelection(themeId);
  syncBrightnessUi();
  syncCs2GunshotUi();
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
bindWifiPanel();
bindThemeSelect();
bindCs2GunshotControls();
listen("settings-opened", () => refresh());
refresh();
setInterval(refreshSerialStatus, 800);
