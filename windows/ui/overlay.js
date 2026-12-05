// The overlay: listens for the `overlay` event (OverlayView in dictation.rs) and draws it.
// ?demo&state=listening&text=...&level=0.6 previews it in a browser.
"use strict";

const WEIGHTS = [0.55, 0.85, 1.0, 0.75, 0.5];
const pill = document.getElementById("pill");
const caption = document.getElementById("caption");
const hint = document.getElementById("hint");
const bars = [...document.querySelectorAll(".bars i")];

function draw(v) {
  pill.dataset.state = v.state;
  caption.className = "caption" + (v.isText ? " text" : "") + (v.isMessage ? " message" : "");
  const span = document.createElement("span");
  span.textContent = v.caption;
  caption.replaceChildren(span);
  hint.textContent = v.hint;
  bars.forEach((b, i) => (b.style.height = `${Math.max(4, v.level * WEIGHTS[i] * 20)}px`));
}

const q = new URLSearchParams(location.search);
if (q.has("demo")) {
  document.body.classList.add("demo");
  document.documentElement.classList.add("demo");
  const state = q.get("state") || "listening";
  const text = q.get("text") || "";
  const message = q.get("message") || "";
  draw({
    state,
    caption: message || text || "Listening… start talking",
    isText: !!text && !message,
    isMessage: !!message,
    hint: message || state === "finishing" ? "" : "“Stop Jarvis” to finish",
    level: Number(q.get("level") || 0.6),
  });
} else if (window.__TAURI__) {
  window.__TAURI__.event.listen("overlay", (e) => draw(e.payload));
}
