const { invoke } = window.__TAURI__.core;

const portSelect = () => document.getElementById("port-select");
const statusLine = () => document.getElementById("status-line");
const errorLine = () => document.getElementById("error-line");
const btnStart = () => document.getElementById("btn-start");
const btnStop = () => document.getElementById("btn-stop");

async function refreshPorts() {
  try {
    const ports = await invoke("list_ports");
    const sel = portSelect();
    const prev = sel.value;
    sel.innerHTML = "";
    if (!ports.length) {
      const opt = document.createElement("option");
      opt.value = "";
      opt.textContent = "Port bulunamadı";
      sel.appendChild(opt);
      return;
    }
    for (const p of ports) {
      const opt = document.createElement("option");
      opt.value = p.name;
      opt.textContent = `${p.name} (${p.port_type})`;
      sel.appendChild(opt);
    }
    if (prev) sel.value = prev;
  } catch (e) {
    errorLine().textContent = String(e);
  }
}

async function startBridge() {
  errorLine().textContent = "";
  const port = portSelect().value;
  if (!port) {
    errorLine().textContent = "Bir seri port seçin";
    return;
  }
  try {
    await invoke("start_bridge", { port });
    btnStart().disabled = true;
    btnStop().disabled = false;
    statusLine().textContent = `Çalışıyor → ${port}`;
  } catch (e) {
    errorLine().textContent = String(e);
  }
}

async function stopBridge() {
  try {
    await invoke("stop_bridge");
  } catch (e) {
    errorLine().textContent = String(e);
  }
  btnStart().disabled = false;
  btnStop().disabled = true;
  statusLine().textContent = "Durduruldu";
}

function setBar(id, valId, value) {
  const pct = Math.round((value / 255) * 100);
  document.getElementById(id).style.width = pct + "%";
  document.getElementById(valId).textContent = value;
}

async function pollStatus() {
  try {
    const s = await invoke("get_status");
    setBar("bar-bass", "val-bass", s.bass);
    setBar("bar-mid", "val-mid", s.mid);
    setBar("bar-treble", "val-treble", s.treble);
    if (s.running) {
      btnStart().disabled = true;
      btnStop().disabled = false;
      statusLine().textContent = `Çalışıyor → ${s.port}`;
    } else {
      btnStart().disabled = false;
      btnStop().disabled = true;
      if (statusLine().textContent.startsWith("Çalışıyor")) {
        statusLine().textContent = "Durdu";
      }
    }
    if (s.error) errorLine().textContent = s.error;
  } catch (_) {
    /* ignore transient */
  }
}

window.addEventListener("DOMContentLoaded", () => {
  document.getElementById("btn-refresh").addEventListener("click", refreshPorts);
  btnStart().addEventListener("click", startBridge);
  btnStop().addEventListener("click", stopBridge);
  refreshPorts();
  setInterval(pollStatus, 100);
});
