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
let themes = [];

function showError(msg) {
  errorEl.textContent = msg;
  errorEl.classList.remove("hidden");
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

function showRunning(autostartEnabled, themeId) {
  setupPanel.classList.add("hidden");
  runningPanel.classList.remove("hidden");
  subtitle.textContent = "Arka planda çalışıyor";
  autostartRunning.checked = autostartEnabled;
  syncThemeSelection(themeId);
  renderThemeGrid(themeGridRunning, themeId, (id) => applyTheme(id, true));
}

async function refresh() {
  try {
    themes = await invoke("list_idle_themes");
    const status = await invoke("get_setup_status");
    selectedTheme = status.idle_theme ?? 0;
    renderThemeGrid(themeGridSetup, selectedTheme, (id) => applyTheme(id, false));
    renderThemeGrid(themeGridRunning, selectedTheme, (id) => applyTheme(id, true));
    if (status.setup_done) {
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
    });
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

refresh();
