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

function showError(msg) {
  errorEl.textContent = msg;
  errorEl.classList.remove("hidden");
}

function showRunning(autostartEnabled) {
  setupPanel.classList.add("hidden");
  runningPanel.classList.remove("hidden");
  subtitle.textContent = "Arka planda çalışıyor";
  autostartRunning.checked = autostartEnabled;
}

async function refresh() {
  try {
    const status = await invoke("get_setup_status");
    if (status.setup_done) {
      showRunning(status.autostart_enabled);
    }
  } catch (e) {
    showError(String(e));
  }
}

startBtn.addEventListener("click", async () => {
  startBtn.disabled = true;
  errorEl.classList.add("hidden");
  try {
    await invoke("complete_setup", { autostart: autostart.checked });
    showRunning(autostart.checked);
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
