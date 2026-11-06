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
    if ([...sel.options].some((o) => o.value === prev)) {
      sel.value = prev;
    }
  } catch (e) {
    el("error-line").textContent = String(e);
  }
}

async function startBridge() {
  el("error-line").textContent = "";
  const port = el("port-select").value;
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

function setBar(id, valId, value, max = 255) {
  const pct = Math.round((value / max) * 100);
  el(id).style.width = Math.min(100, pct) + "%";
  el(valId).textContent = typeof value === "number" && max === 255 ? value : value;
}

async function pollStatus() {
  try {
    const s = await invoke("get_status");
    setBar("bar-bass", "val-bass", s.bass);
    setBar("bar-mid", "val-mid", s.mid);
    setBar("bar-treble", "val-treble", s.treble);
    const peakPct = Math.round(Math.min(1, s.peak || 0) * 100);
    el("bar-peak").style.width = peakPct + "%";
    el("val-peak").textContent = peakPct;

    el("status-line").textContent = s.status || (s.enabled ? "…" : "Kapalı");
    if (s.error) el("error-line").textContent = s.error;
    else if (!s.enabled) el("error-line").textContent = "";

    el("cap-device").textContent = s.capture_device || "—";
    el("cap-rate").textContent = s.sample_rate ? `${s.sample_rate} Hz` : "—";
    el("fft-frames").textContent = String(s.fft_frames ?? 0);
    el("tx-packets").textContent = String(s.tx_packets ?? 0);
    el("last-pkt").textContent = s.last_packet_hex || "—";

    // Visual cue: packet hex turns green when non-zero levels are flowing
    const live = (s.bass | s.mid | s.treble) > 0;
    el("last-pkt").classList.toggle("live", live);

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
  setInterval(pollStatus, 80);
  setInterval(() => {
    if (!el("btn-start").disabled) refreshPorts();
  }, 3000);
});
