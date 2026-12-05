// The first-run guide: Meet Jarvis, microphone check, try it, voice (later), all set.
// ?demo&page=mic previews one page in a browser with sample data (screenshots).
"use strict";

const PAGES = ["welcome", "mic", "try", "voice", "done"];
const q = new URLSearchParams(location.search);
const DEMO = q.has("demo");
if (DEMO) document.documentElement.classList.add("demo");

const demoSettings = {
  settings: { hotkey: "right-ctrl" },
  launchAtLogin: true,
  hotkeys: [{ id: "right-ctrl", title: "Right Ctrl" }, { id: "caps-lock", title: "Caps Lock" }],
  engineStatus: "parakeet, 2 thread(s), loaded in 4.2 s",
};
const demoMic = { blocked: q.has("micblocked"), device: "Microphone Array (Realtek)",
  message: "Desktop apps can't use the microphone. Turn on \"Let desktop apps access your microphone\" in Settings → Privacy & security → Microphone." };

async function call(cmd, args) {
  if (DEMO) return cmd === "get_settings" ? structuredClone(demoSettings) : cmd === "mic_status" ? demoMic : undefined;
  if (!window.__TAURI__) throw new Error("The welcome guide must be opened from the app.");
  return window.__TAURI__.core.invoke(cmd, args);
}

const $ = (id) => document.getElementById(id);
let current = 0;
let timer = null;

function show(index) {
  current = Math.max(0, Math.min(PAGES.length - 1, index));
  const name = PAGES[current];
  document.querySelectorAll(".page").forEach((p) => (p.hidden = p.dataset.page !== name));
  $("dots").replaceChildren(...PAGES.map((_, i) => {
    const d = document.createElement("i");
    d.className = i === current ? "now" : i < current ? "past" : "";
    return d;
  }));
  $("back").style.visibility = current === 0 || name === "done" ? "hidden" : "visible";
  $("next").textContent = name === "welcome" ? "Get started" : name === "done" ? "Start using Jarvis" : "Continue";
  // The app runs the mic meter and lets dictation type into this window only on those pages.
  call("welcome_page", { page: name }).catch(() => {});
  clearInterval(timer);
  if (name === "mic") { pollMic(); timer = setInterval(pollMic, 1000); }
  if (name === "try") { refreshSettings(); timer = setInterval(refreshStatus, 1000); $("try-box").focus(); }
  if (name === "done") refreshSettings();
}

// ---- microphone

let micBlocked = false;
let micError = "";

async function pollMic() {
  const m = await call("mic_status");
  micBlocked = m.blocked;
  $("mic-card").classList.toggle("bad", m.blocked || !m.device);
  $("mic-card").classList.toggle("good", !m.blocked && !!m.device);
  $("mic-title").textContent = m.blocked ? "Microphone access is off" : m.device ? "Microphone access is on" : "No microphone found";
  $("mic-detail").textContent = m.blocked ? m.message : m.device ? m.device : "Plug one in, or pick one in Windows Settings → System → Sound.";
  $("open-mic").hidden = !m.blocked;
  showMeterHelp();
}

function showMeterHelp() {
  $("meter-help").textContent = micError && !micBlocked ? micError : "The bar should move when you talk.";
}

function level(l, error) {
  micError = error;
  const pct = Math.round(Math.min(1, l) * 100);
  $("meter-fill").style.width = `${pct}%`;
  $("meter").setAttribute("aria-valuenow", String(pct));
  showMeterHelp();
}

// ---- try it and all set

let page = null;

async function refreshSettings() {
  page = await call("get_settings");
  $("hotkey").replaceChildren(...page.hotkeys.map((h) => new Option(h.title, h.id, false, h.id === page.settings.hotkey)));
  showKeyName();
  $("launchAtLogin").checked = page.launchAtLogin;
  showStatus();
}

function showKeyName() {
  const h = page.hotkeys.find((x) => x.id === page.settings.hotkey);
  document.querySelectorAll(".key-name").forEach((e) => (e.textContent = h ? h.title : page.settings.hotkey));
}

function showStatus() {
  const s = page.engineStatus || "";
  $("try-status").textContent = s === "loading" ? "Getting ready… the speech engine is loading."
    : s.startsWith("not") || s.startsWith("couldn't") ? `The speech engine isn't working: ${s}`
    : "Ready. Hold the key to talk.";
}

async function refreshStatus() {
  const fresh = await call("get_settings");
  page.engineStatus = fresh.engineStatus;
  showStatus();
}

// Re-read before saving, so this page never overwrites a change made in Settings meanwhile.
async function change(apply) {
  try {
    const fresh = await call("get_settings");
    apply(fresh);
    await call("save_settings", { settings: fresh.settings, launchAtLogin: fresh.launchAtLogin });
    page = fresh;
    showKeyName();
    $("done-error").textContent = "";
  } catch (e) {
    $("done-error").textContent = String(e);
  }
}

// ---- wiring

$("back").addEventListener("click", () => show(current - 1));
$("next").addEventListener("click", () => {
  if (current < PAGES.length - 1) show(current + 1);
  else if (window.__TAURI__) window.__TAURI__.window.getCurrentWindow().close();
});
$("open-mic").addEventListener("click", () => call("open_mic_settings"));
$("hotkey").addEventListener("change", async (e) => {
  const id = e.target.value;
  await change((p) => (p.settings.hotkey = id));
  $("try-box").focus();
});
$("launchAtLogin").addEventListener("change", (e) => {
  const on = e.target.checked;
  change((p) => (p.launchAtLogin = on));
});
if (window.__TAURI__) window.__TAURI__.event.listen("mic-level", (e) => level(e.payload.level, e.payload.error));

// Used by the app's smoke test to walk through the pages.
window.jarvisGoTo = (name) => show(PAGES.indexOf(name));

show(Math.max(0, PAGES.indexOf(q.get("page") || "welcome")));
if (DEMO) level(0.55, "");
