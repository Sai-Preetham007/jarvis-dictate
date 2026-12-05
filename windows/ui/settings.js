// Settings window. Talks to the app through Tauri commands (get_settings, save_settings,
// open_mic_settings, open_welcome, copy_diagnostics). Open with ?demo to preview the page
// in a browser with sample data (the screenshots do that); nothing is saved then.
"use strict";

const DEMO = new URLSearchParams(location.search).has("demo");
if (DEMO) document.documentElement.classList.add("demo");

const demoPage = {
  settings: { hotkey: "right-ctrl", insertMode: "live", playSounds: true, showOverlay: true, silenceSeconds: 3,
    onboardingDone: true, livePreview: true, engine: "parakeet", engineThreads: 0,
    typeInterim: false, testerReport: true },
  launchAtLogin: true,
  hotkeys: [["right-ctrl", "Right Ctrl"], ["right-alt", "Right Alt (US-style layouts only)"], ["caps-lock", "Caps Lock"],
    ["insert", "Insert"], ...Array.from({ length: 12 }, (_, i) => [`f${i + 13}`, `F${i + 13}`])].map(([id, title]) => ({ id, title })),
  silenceChoices: [2, 3, 5, 8, 12],
  version: "1.0.0-alpha.1",
  moonshineInstalled: false,
  engineStatus: "parakeet, 2 thread(s), loaded in 4.2 s",
  micBlocked: new URLSearchParams(location.search).has("micblocked"),
  micMessage: "Desktop apps can't use the microphone. Turn on \"Let desktop apps access your microphone\" in Settings → Privacy & security → Microphone.",
};

async function call(cmd, args) {
  if (DEMO) return cmd === "get_settings" ? structuredClone(demoPage) : undefined;
  if (!window.__TAURI__) throw new Error("Jarvis Dictate's settings must be opened from the app.");
  return window.__TAURI__.core.invoke(cmd, args);
}

const $ = (id) => document.getElementById(id);
let page;

function flash(text, error = false) {
  const el = $("saved");
  el.textContent = text;
  el.classList.toggle("error", error);
  el.classList.add("show");
  clearTimeout(flash.t);
  flash.t = setTimeout(() => el.classList.remove("show"), error ? 5000 : 1500);
}

function render() {
  const s = page.settings;
  $("hotkey").replaceChildren(...page.hotkeys.map((h) => new Option(h.title, h.id, false, h.id === s.hotkey)));
  $("silenceSeconds").replaceChildren(
    ...page.silenceChoices.map((n) => new Option(`${n} seconds`, String(n), false, n === s.silenceSeconds)));
  document.querySelectorAll("input[name=insertMode]").forEach((r) => (r.checked = r.value === s.insertMode));
  document.querySelectorAll("input[name=engine]").forEach((r) => (r.checked = r.value === s.engine));
  for (const id of ["livePreview", "playSounds", "showOverlay", "typeInterim", "testerReport"]) $(id).checked = !!s[id];
  const moonshine = document.querySelector("input[name=engine][value=moonshine]");
  moonshine.disabled = !page.moonshineInstalled;
  moonshine.closest(".choice").classList.toggle("unavailable", !page.moonshineInstalled);
  $("moonshine-note").textContent = page.moonshineInstalled
    ? "Uses less memory. Less accurate in noise."
    : "Not included in this version.";
  $("launchAtLogin").checked = page.launchAtLogin;
  $("engine-status").textContent = `Engine: ${page.engineStatus}`;
  $("version").textContent = `Version ${page.version}`;
  $("mic-notice").hidden = !page.micBlocked;
  $("mic-message").textContent = page.micMessage;
  updateDependent();
}

function updateDependent() {
  const paste = page.settings.insertMode === "pasteWhenDone";
  $("livePreview").disabled = paste;
  $("typeInterim").disabled = paste;
  $("preview-help").textContent = paste
    ? "Not used with Paste when done: nothing is shown until you finish."
    : "Shows the words in the bar at the bottom while you speak. Uses some CPU.";
  $("altgr-warning").hidden = page.settings.hotkey !== "right-alt";
}

async function save() {
  updateDependent();
  try {
    await call("save_settings", { settings: page.settings, launchAtLogin: page.launchAtLogin });
    flash(DEMO ? "Preview: not saved" : "Saved");
  } catch (e) {
    flash(String(e), true);
  }
}

function wire() {
  $("hotkey").addEventListener("change", (e) => { page.settings.hotkey = e.target.value; save(); });
  document.querySelectorAll("input[name=insertMode]").forEach((r) =>
    r.addEventListener("change", () => { page.settings.insertMode = r.value; save(); }));
  document.querySelectorAll("input[name=engine]").forEach((r) =>
    r.addEventListener("change", () => { page.settings.engine = r.value; save(); }));
  for (const id of ["livePreview", "playSounds", "showOverlay", "typeInterim", "testerReport"]) {
    $(id).addEventListener("change", (e) => { page.settings[id] = e.target.checked; save(); });
  }
  $("launchAtLogin").addEventListener("change", (e) => { page.launchAtLogin = e.target.checked; save(); });
  $("open-mic").addEventListener("click", () => call("open_mic_settings"));
  $("welcome").addEventListener("click", () => call("open_welcome"));
  $("save-report").addEventListener("click", async () => {
    try { await call("save_test_report"); flash("Saved to your Desktop"); } catch (e) { flash(String(e), true); }
  });
  $("clear-report").addEventListener("click", async () => {
    try { await call("clear_test_report"); flash("Recorded dictations deleted"); } catch (e) { flash(String(e), true); }
  });
  $("diagnostics").addEventListener("click", async () => {
    try { await call("copy_diagnostics"); flash("Diagnostics copied"); } catch (e) { flash(String(e), true); }
  });
}

(async () => {
  try {
    page = await call("get_settings");
    render();
    wire();
    // Something else (the welcome guide) may have changed settings while this was hidden.
    window.addEventListener("focus", async () => { page = await call("get_settings"); render(); });
  } catch (e) {
    document.body.textContent = String(e);
  }
})();
