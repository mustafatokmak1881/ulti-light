const { invoke } = window.__TAURI__.core;

const el = (id) => document.getElementById(id);

async function refreshPorts() {
  try {
    const ports = await invoke("list_ports");
    const sel = el("port-select");
    const prev = sel.value;
    sel.innerHTML = "";
    const auto = document.createElement("option");
    auto.value = "";
    auto.textContent = "Otomatik (Espressif)";
    sel.appendChild(auto);
    for (const p of ports) {
      const opt = document.createElement("option");
      opt.value = p.name;
      const tag = p.score >= 90 ? "★ " : "";
      opt.textContent = `${tag}${p.name} (${p.port_type})`;
      sel.appendChild(opt);
    }
    // restore previous selection if still present
    if ([...sel.options].some((o) => o.value === prev)) {
      sel.value = prev;
    }
  } catch (e) {
    el("error-line").textContent = String(e);
  }
}

async function startBridge() {
  el("error-line").textContent = "";
  const port = el("port-select").value; // "" = auto
  try {
    await invoke("start_bridge", { port });
    el("btn-start").disabled = true;
    el("btn-stop").disabled = false;
  } catch (e) {
    el("error-line").textContent = String(e);
  }
}

async function stopBridge() {
  try {
    await invoke("stop_bridge");
  } catch (e) {
    el("error-line").textContent = String(e);
  }
  el("btn-start").disabled = false;
  el("btn-stop").disabled = true;
}

function setBar(id, valId, value) {
  const pct = Math.round((value / 255) * 100);
  el(id).style.width = pct + "%";
  el(valId).textContent = value;
}

async function pollStatus() {
  try {
    const s = await invoke("get_status");
    setBar("bar-bass", "val-bass", s.bass);
    setBar("bar-mid", "val-mid", s.mid);
    setBar("bar-treble", "val-treble", s.treble);
    el("status-line").textContent = s.status || (s.enabled ? "…" : "Kapalı");
    if (s.error) el("error-line").textContent = s.error;

    if (s.enabled) {
      el("btn-start").disabled = true;
      el("btn-stop").disabled = false;
    } else {
      el("btn-start").disabled = false;
      el("btn-stop").disabled = true;
    }
  } catch (_) {}
}

window.addEventListener("DOMContentLoaded", () => {
  el("btn-refresh").addEventListener("click", refreshPorts);
  el("btn-start").addEventListener("click", startBridge);
  el("btn-stop").addEventListener("click", stopBridge);
  refreshPorts();
  setInterval(pollStatus, 120);
  // Keep port list reasonably fresh while idle
  setInterval(() => {
    if (!el("btn-start").disabled) refreshPorts();
  }, 3000);
});
