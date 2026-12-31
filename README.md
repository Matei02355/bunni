<p align="center"><img src="assets/bunni.svg" width="82" alt=""></p>
<h1 align="center">Bunni</h1>
<p align="center">A compact download manager for Windows 10 and 11 x64, built in Rust.</p>
<p align="center"><a href="https://github.com/Matei02355/bunni/releases/latest">Download for Windows</a> · <a href="#connect-chrome-or-edge">Browser setup</a> · <a href="docs/BUILD.md">Build and test</a></p>

<p align="center"><img src="docs/queue.png" alt="Bunni showing two active transfers, a paused audio file and completed downloads" width="660"></p>
<p align="center"><sub>Example queue with simulated transfers. Speeds are illustrative.</sub></p>

## Install

1. Download **Bunni-Setup-2.2.2-x64.exe** from [Releases](https://github.com/Matei02355/bunni/releases/latest) and run it. The installer includes the app, the native messaging helper and the extension. It can download Microsoft WebView2 if missing.
2. Launch **Bunni**. Paste links with **Ctrl+V**, drop a link into the window or click **Add link**.
3. For automatic browser capture, follow the one-time setup below.

Windows may show an unknown-publisher warning because the installer has no Authenticode certificate. Compare the initial installer with `SHA256SUMS.txt` using `Get-FileHash` in PowerShell. Bunni verifies subsequent updates with a separate signing key.

## Start in the system tray

Starting with 2.2.0, Bunni starts when you sign in to Windows. It goes straight to the system tray by the clock, with no window or taskbar button. Check the **↑** menu if Windows hides the icon. Click the rabbit or open Bunni from Start to show the window. Right-click the rabbit and choose **Quit Bunni** to exit.

**Preferences → Start in the tray with Windows** controls sign-in startup for your Windows account. **Minimize and close to tray** controls what the window buttons do. Both are on by default. Automatic updates preserve your choices. Browser downloads that need your approval still open the review window.

## Automatic updates

**Updating Bunni?** Use **Preferences → Check now** and choose **Save & restart** when the update is ready. Existing installations keep their saved connection limit. Select **Preferences → Connections per file → 32** to use the new maximum for new downloads.

**Upgrading from 2.0.0?** Finish active downloads, quit Bunni and run the new installer once in the same folder. Your 2.x queue and preferences stay in place. If you already loaded the bundled extension, click **Reload** once on its card at `chrome://extensions` or `edge://extensions` to activate the new worker.

- Bunni checks the latest stable GitHub release shortly after launch and every six hours while open. A failed background check retries in 30 minutes. Only the update requests go to GitHub. They carry no queue data.
- The app checks the installer signature and signed version. It waits for active downloads, queued work and browser requests to finish, saves the queue and restarts after 60 seconds of inactivity. Open dialogs pause the countdown. Paused downloads stay paused.
- Choose **Restart now** to install sooner or **Later** to postpone until the next launch. **Preferences → Check now** also works with **Update automatically when idle** switched off. You can install a ready update from Preferences.
- Loading the extension from Bunni’s installation folder keeps it in sync. The extension checks its own local files on browser startup and every 30 minutes. When idle it reloads a newer version and keeps its settings. A separate ZIP extraction needs manual replacement.

## Connect Chrome or Edge

1. In Bunni click **Connect your browser** or the bottom-left browser button, then **Copy folder path**.
2. Go to `chrome://extensions` or `edge://extensions`. Disable the old Bunni extension if present.
3. Enable **Developer mode**, choose **Load unpacked**, paste the folder path into the folder picker and select it. Leave Developer mode enabled so the unpacked extension can reload.

The standalone ZIP is an alternative copy of the bundled extension. Extract it to a permanent folder before selecting it. Load just one copy. There is no store listing for this build. [Chrome's Windows installation rules](https://developer.chrome.com/docs/extensions/how-to/distribute/install-extensions) require a store listing for normal external distribution.

**Catch downloads** and **Ask before starting** are on by default. A browser download opens Bunni on demand. Pick **Download** to start, **Later** to keep a paused job or **Use browser** to return the original. Turn off **Ask before starting** in the extension popup for automatic transfers to your default folder. Right-click a link, image, audio file or video for a manual download.

<p align="center"><img src="docs/compact.png" alt="Compact Bunni window" width="395"> &nbsp; <img src="docs/review.png" alt="Review the filename and destination before downloading" width="320"></p>

## Everyday controls

| Action | How |
| --- | --- |
| Add one or several files | **Ctrl+N** or paste up to 100 links, one per line |
| Find a transfer | **Ctrl+F**, then enter a filename or host |
| Switch to a 440 × 400 window | **Ctrl+M** |
| See file parts, destination or full error | Click the file icon or name |
| Hide Bunni and keep it running | Minimize or close the window with **Minimize and close to tray** enabled |
| Pause, resume or quit from the tray | Right-click the Bunni icon |
| Change folders, parallelism and notifications | **Ctrl+,** or the gear |
| Clear completed entries | Queue options → **Clear completed**. Files stay on disk. |

## How transfers work

- Bunni uses up to 32 connections per file (32 by default on new installations) and one to four simultaneous downloads. It checks server responses and uses a single stream when ranges cannot be validated. Resuming a compatible download keeps its original parts. Higher limits may trigger server throttling.
- Files download directly into a single partial file on the destination drive. Progress is checkpointed under `.bunni-parts`. Resuming requires valid byte ranges and a matching strong ETag or Last-Modified date. Other transfers restart from byte zero.
- Temporary network errors and rate limits get bounded retries. The app checks expected sizes and rejects unexpected HTML responses. A second file with the same name receives a numbered suffix.
- The extension connects over [native messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging). The Windows installer registers a helper for the current user. No account, listening HTTP port, cookie permission or site-specific setup is needed.
- Direct HTTP and HTTPS files work across sites. The browser handles private downloads, browser-generated blobs, downloads already finished before capture and downloads flagged by its safety controls. If the server requires a session or refuses the independent request before handoff, the extension restores the browser download. **Later** deliberately transfers responsibility to Bunni before a network check, so a saved link can expire.
- The desktop queue keeps source URLs, including any query strings, and destinations locally in `%LOCALAPPDATA%\io.github.matei02355.bunni\queue.json`. Treat it as private. The extension stores preferences and recovery IDs. It does not collect cookies or send data to a Bunni service.

## Moving from the original project

This Windows app uses a separate queue and extension ID. Finish old partial transfers in [the previous app](https://github.com/Matei02355/bunni-download-manager) before switching. There is no automatic queue migration. The old project remains available for Linux users.

If the extension cannot find the app, confirm that both are installed for the same Windows account. Run the current installer again to repair the native messaging registration, then reload the extension. If a link is short-lived or requires a login, choose **Use browser** on the next attempt.

[MIT license](LICENSE) · [Inter font license](ui/inter-license.txt)
