#!/usr/bin/env python3
"""Builds the Jarvis website from website/page.html.

  python3 scripts/build-site.py [ARTIFACT_OUT]

- docs/              GitHub Pages site (sai-preetham007.github.io/jarvis-dictate/): the Jarvis
                     Dictate page, fonts and images served next to it. (make site) The landing
                     page lives in the jarvis repo, the Control page in jarvis-control.
- ARTIFACT_OUT       optional: the same page as a fragment with the fonts embedded as
                     data URIs, for the claude.ai preview (it can't load files as fonts).
"""
import base64
import re
import json
import pathlib
import shutil
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "website"
DOCS = ROOT / "docs"
SITE_URL = "https://sai-preetham007.github.io/jarvis-dictate/"

FONTS = [  # (family, weight, file)
    ("Instrument Sans", 400, "instrument-sans-400.woff2"),
    ("Instrument Sans", 500, "instrument-sans-500.woff2"),
    ("Instrument Sans", 600, "instrument-sans-600.woff2"),
    ("IBM Plex Mono", 400, "ibm-plex-mono-400.woff2"),
    ("IBM Plex Mono", 500, "ibm-plex-mono-500.woff2"),
]
PRELOAD = ["instrument-sans-400.woff2", "instrument-sans-500.woff2"]  # hero text


NAV_JS = """<script>
// Mobile menu (.nav-toggle in the stylesheet): copies the nav links and the download button into a
// panel under the bar. It closes on a link tap, on Escape and on a second tap of the button.
(function () {
  var nav = document.querySelector(".nav"), btn = nav && nav.querySelector(".nav-toggle");
  if (!btn) return;
  var panel = document.createElement("div"), inner = document.createElement("div");
  panel.className = "nav-panel"; panel.id = "nav-panel"; panel.hidden = true; inner.className = "wrap";
  nav.querySelectorAll(".nav-links a, .wrap > .btn").forEach(function (a) { inner.appendChild(a.cloneNode(true)); });
  panel.appendChild(inner); nav.appendChild(panel);
  function set(open) { btn.setAttribute("aria-expanded", String(open)); panel.hidden = !open; }
  btn.hidden = false;
  btn.addEventListener("click", function () { set(btn.getAttribute("aria-expanded") !== "true"); });
  panel.addEventListener("click", function (e) { if (e.target.closest("a")) set(false); });
  document.addEventListener("keydown", function (e) { if (e.key === "Escape" && !panel.hidden) { set(false); btn.focus(); } });
  window.matchMedia("(min-width: 901px)").addEventListener("change", function (e) { if (e.matches) set(false); });
})();
</script>"""


def font_css(src_for):
    return "\n".join(
        f'@font-face {{ font-family: "{fam}"; font-style: normal; font-weight: {w}; '
        f'font-display: swap; src: url({src_for(f)}) format("woff2"); }}'
        for fam, w, f in FONTS
    )


def esc(t):
    return (t.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;"))


def rooted(html, root):
    """Point img/ and fonts/ references at the site root (pages in subfolders)."""
    return re.sub(r'(["(])(img|fonts)/', lambda m: f"{m.group(1)}{root}{m.group(2)}/", html)


def shell(head_part, title, desc, path, body, root):
    """A full page around a body fragment, sharing the one stylesheet in website/page.html."""
    head = re.sub(r"<title>.*?</title>", lambda m: f"<title>{esc(title)}</title>", head_part, count=1)
    preloads = "\n".join(
        f'<link rel="preload" href="{root}fonts/{f}" as="font" type="font/woff2" crossorigin>' for f in PRELOAD)
    return rooted(f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<meta name="description" content="{esc(desc)}">
<meta name="theme-color" content="#0b0d14" media="(prefers-color-scheme: dark)">
<meta name="theme-color" content="#f5f7fa" media="(prefers-color-scheme: light)">
<meta property="og:type" content="website">
<meta property="og:title" content="{esc(title)}">
<meta property="og:description" content="{esc(desc)}">
<meta property="og:url" content="{SITE_URL}{path}">
<meta property="og:image" content="{SITE_URL}img/og.jpg">
<meta name="twitter:card" content="summary_large_image">
<link rel="canonical" href="{SITE_URL}{path}">
<link rel="icon" type="image/png" sizes="32x32" href="img/favicon-32.png">
<link rel="apple-touch-icon" href="img/apple-touch-icon.png">
{preloads}
<style>html{{-webkit-text-size-adjust:100%}} body{{margin:0}} [hidden]{{display:none!important}}</style>
{head}</head>
<body>
{body}
{NAV_JS}
</body>
</html>
""", root)


def fill(text, apps):
    """Swap {{DICTATE_*}} / {{CONTROL_*}} placeholders for the values in website/apps.json."""
    for key in ("dictate", "control"):
        a, K = apps[key], key.upper()
        repo = a["repo"]
        for ph, val in {
            "VERSION": a["version"], "DMG": a["dmg"], "SIZE": a["size"],
            "DMG_URL": f"{repo}/releases/download/{a['tag']}/{a['dmg']}",
            "NOTES_URL": f"{repo}/releases/tag/{a['tag']}",
            "PAGE": a.get("page", ""),
        }.items():
            text = text.replace("{{" + f"{K}_{ph}" + "}}", val)
    text = text.replace("{{HOME_URL}}", apps["home"])
    assert "{{" not in text, "unfilled placeholder"
    return text


def main():
    apps = json.loads((SRC / "apps.json").read_text())
    page = fill((SRC / "page.html").read_text(), apps)
    assert "/*FONTS*/" in page

    # The one stylesheet (inside page.html's head) is shared by every page.
    split = page.index("<nav")
    head_part, body_part = page[:split], page[split:]
    head_part = head_part.replace("/*FONTS*/", font_css(lambda f: f"fonts/{f}"))
    head_part = head_part.replace('<meta name="claude:viewport-fit-sides" content="cover">\n', "")

    if DOCS.exists():
        shutil.rmtree(DOCS)
    (DOCS / "img").mkdir(parents=True)
    (DOCS / "fonts").mkdir()
    (DOCS / ".nojekyll").write_text("")  # serve files as-is, no Jekyll build step

    # --- Jarvis Dictate: the site root ------------------------------------------------
    (DOCS / "index.html").write_text(shell(
        head_part, "Jarvis Dictate for Mac: talk, and it types in any app",
        "Free voice dictation for Mac. Talk, and your words appear in any app while you speak. "
        "Private, offline, and it answers only to your voice.", "", body_part, ""))

    # The page used to live at /dictate/: keep that address working.
    (DOCS / "dictate").mkdir()
    (DOCS / "dictate" / "index.html").write_text(
        '<!doctype html><meta charset="utf-8"><title>Jarvis Dictate</title>'
        f'<meta http-equiv="refresh" content="0; url={SITE_URL}"><link rel="canonical" href="{SITE_URL}">'
        f'<script>location.replace("{SITE_URL}")</script><a href="{SITE_URL}">Jarvis Dictate</a>')

    for f in (SRC / "img").iterdir():
        shutil.copy(f, DOCS / "img" / f.name)
    for f in (SRC / "fonts").iterdir():
        shutil.copy(f, DOCS / "fonts" / f.name)
    total = sum(p.stat().st_size for p in DOCS.rglob("*") if p.is_file())
    print(f"docs/: {len(list(DOCS.rglob('*.*')))} files, {total / 1024:.0f} KB")

    # --- claude.ai preview: Dictate page as a fragment with embedded fonts -------------
    if len(sys.argv) > 1:
        out = pathlib.Path(sys.argv[1])
        def data_uri(f):
            b = base64.b64encode((SRC / "fonts" / f).read_bytes()).decode()
            return f"data:font/woff2;base64,{b}"
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(page.replace("/*FONTS*/", font_css(data_uri)))
        print(f"preview: {out} ({out.stat().st_size / 1024:.0f} KB)")


if __name__ == "__main__":
    main()
