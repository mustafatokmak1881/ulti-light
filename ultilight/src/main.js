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
const themeGridSetup = document.getElementById("theme-grid-setup");
const themeGridRunning = document.getElementById("theme-grid-running");
const cs2GunshotColor = document.getElementById("cs2-gunshot-color");
const cs2GunshotHex = document.getElementById("cs2-gunshot-hex");
const cs2GunshotRandom = document.getElementById("cs2-gunshot-random");
const cs2GunshotRandomVivid = document.getElementById("cs2-gunshot-random-vivid");
const cs2GunshotRandomVividLabel = document.querySelector(".cs2-random-vivid-check");

let selectedTheme = 0;
let idleBrightness = 50;
let fxBrightness = 100;
let cs2GunshotColorHex = "#FFB43C";
let cs2GunshotRandomEnabled = false;
let cs2GunshotRandomVividEnabled = false;
let setupDone = false;
let themes = [];

function showError(msg) {
  errorEl.textContent = msg;
  errorEl.classList.remove("hidden");
}

function levelToPercent(level) {
  return `${level}%`;
}

function renderThemeGrid(container, selected, onPick) {
  container.innerHTML = "";
  for (const t of themes) {
    const label = document.createElement("label");
    label.className = "theme-option" + (t.id === selected ? " selected" : "");
    label.innerHTML = `
      <input type="radio" name="idle-theme" value="${t.id}" ${t.id === selected ? "checked" : ""} />
      <span class="swatch" style="background:${t.preview_hex}"></span>
      <span>${t.name}</span>
    `;
    label.addEventListener("click", () => onPick(t.id));
    container.appendChild(label);
  }
}

function syncThemeSelection(id) {
  selectedTheme = id;
  for (const grid of [themeGridSetup, themeGridRunning]) {
    for (const el of grid.querySelectorAll(".theme-option")) {
      const input = el.querySelector("input");
      const match = Number(input.value) === id;
      el.classList.toggle("selected", match);
      input.checked = match;
    }
  }
}

function syncBrightnessUi() {
  for (const slider of document.querySelectorAll(".brightness-slider")) {
    const kind = slider.dataset.kind;
    const level = kind === "idle" ? idleBrightness : fxBrightness;
    slider.value = String(level);
    const valueEl = slider.parentElement.querySelector(`.slider-value[data-kind="${kind}"]`);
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

function syncCs2GunshotUi() {
  if (!cs2GunshotColor || !cs2GunshotHex) return;
  cs2GunshotColor.value = cs2GunshotColorHex;
  cs2GunshotColor.disabled = cs2GunshotRandomEnabled;
  cs2GunshotHex.textContent = cs2GunshotColorHex.toUpperCase();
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
}

function showRunning(autostartEnabled, themeId) {
  setupPanel.classList.add("hidden");
  runningPanel.classList.remove("hidden");
  subtitle.textContent = "Running in background";
  autostartRunning.checked = autostartEnabled;
  syncThemeSelection(themeId);
  syncBrightnessUi();
  syncCs2GunshotUi();
  renderThemeGrid(themeGridRunning, themeId, (id) => applyTheme(id, true));
}

async function refresh() {
  try {
    themes = await invoke("list_idle_themes");
    const status = await invoke("get_setup_status");
    setupDone = status.setup_done;
    selectedTheme = status.idle_theme ?? 0;
    idleBrightness = status.idle_brightness ?? 50;
    fxBrightness = status.fx_brightness ?? 100;
    cs2GunshotColorHex = status.cs2_gunshot_color ?? "#FFB43C";
    cs2GunshotRandomEnabled = status.cs2_gunshot_random ?? false;
    cs2GunshotRandomVividEnabled = status.cs2_gunshot_random_vivid ?? false;
    syncBrightnessUi();
    syncCs2GunshotUi();
    renderThemeGrid(themeGridSetup, selectedTheme, (id) => applyTheme(id, setupDone));
    renderThemeGrid(themeGridRunning, selectedTheme, (id) => applyTheme(id, true));
    if (setupDone) {
      showRunning(status.autostart_enabled, selectedTheme);
    }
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
bindCs2GunshotControls();
listen("settings-opened", () => refresh());
refresh();
