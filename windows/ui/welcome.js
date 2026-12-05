"use strict";
document.getElementById("close").addEventListener("click", () => {
  if (window.__TAURI__) window.__TAURI__.window.getCurrentWindow().close();
});
