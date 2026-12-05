**Alpha for testing.** Jarvis Dictate for Windows is offline voice typing: hold **Right Ctrl**, speak, and let go (or tap once to start and again to stop). Your voice never leaves your PC.

**Install**
1. Download `JarvisDictate-setup.exe`.
2. Right-click it → **Properties** → tick **Unblock** → OK.
3. Run it. The app isn't code-signed yet, so Windows may say "Windows protected your PC": click **More info → Run anyway**. No administrator rights are needed.

**Needs:** Windows 10 or 11 (64-bit) and a microphone. The speech model is included.

**Not in this alpha:** "Hey Jarvis", "Only my voice", and the Moonshine engine.

**Uninstall:** Settings → Apps → Installed apps → Jarvis Dictate. Tick "Delete the application data" to also remove your settings and logs.

To check a download: compare `Get-FileHash .\JarvisDictate-setup.exe` with `JarvisDictate-setup.exe.sha256`.
