const { invoke } = window.__TAURI__.core;
const { getCurrentWebviewWindow } = window.__TAURI__.webviewWindow;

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

let selectedTheme = 0;
let idleBrightness = 5;
let fxBrightness = 5;
let setupDone = false;
let themes = [];

function showError(msg) {
  errorEl.textContent = msg;
  errorEl.classList.remove("hidden");
}

function levelToPercent(level) {
  return `${Math.round((level / 9) * 100)}%`;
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
      idleBrightness = 5;
      fxBrightness = 5;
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

function showRunning(autostartEnabled, themeId) {
  setupPanel.classList.add("hidden");
  runningPanel.classList.remove("hidden");
  subtitle.textContent = "Running in background";
  autostartRunning.checked = autostartEnabled;
  syncThemeSelection(themeId);
  syncBrightnessUi();
  renderThemeGrid(themeGridRunning, themeId, (id) => applyTheme(id, true));
}

async function refresh() {
  try {
    themes = await invoke("list_idle_themes");
    const status = await invoke("get_setup_status");
    setupDone = status.setup_done;
    selectedTheme = status.idle_theme ?? 0;
    idleBrightness = status.idle_brightness ?? 5;
    fxBrightness = status.fx_brightness ?? 5;
    syncBrightnessUi();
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
refresh();
