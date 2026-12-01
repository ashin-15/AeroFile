# AeroFile desktop redesign plan

Build a Linux desktop workspace around the four destinations in [AeroFile.html](AeroFile.html): **Send, Receive, Transfers, and Settings**. Use the HTML for layout and navigation, Watermelon UI for component and interaction references, and **JetBrains Mono Nerd Font** for the desktop typography. The preview's sample devices, timed progress, simulated QR scan, and sample document illustrate states that the app will populate from live data.

## 1. Desktop shell and design system

- Keep the AeroFile logo and name in a persistent left sidebar with icon-and-text navigation. Start with the preview's roughly 220 px sidebar, slim header, prominent page title, and shared content grid. Compact the sidebar and stack paired cards as the window narrows. Check the existing 780 × 640 default and 360 × 440 minimum window sizes before locking layout dimensions. At minimum width, use a compact navigation row if the sidebar leaves too little room. [Desktop entry point](src/lib.rs#L48)
- Start with the prototype's Tokyo Night palette: `#181A26` canvas, `#151722` rail, `#202332` panels, `#373D52` borders, `#D7DFF9` text, `#ABB3CD` secondary text, and `#8BADFF` primary actions. Use `#7DCFFF` for focus and accents. Use status text with color to distinguish waiting, failure, and successful verification. Keep the radial contour treatment subtle and local to the file drop surface. Verify contrast before finalizing tokens.
- Bundle pinned **JetBrains Mono Nerd Font** regular and bold TTF files and their license notices with the desktop build. Register them for body text, controls, headings, filenames, addresses, and transfer metrics. Verify offline startup and fallback coverage for filenames containing characters the font lacks. Keep navigation labels alongside icons and check glyph sizing at each desktop scale. [JetBrains Mono Nerd Font variants](https://github.com/ryanoasis/nerd-fonts/tree/master/patched-fonts/JetBrainsMono) · [Nerd Fonts licensing](https://github.com/ryanoasis/nerd-fonts/blob/master/LICENSE)

### Watermelon UI references

| Reference | AeroFile use |
|---|---|
| [Gridline Dashboard](https://ui.watermelon.sh/dashboard/gridline-dashboard) | Responsive workspace navigation and aligned work areas. Apply this to the sidebar and the Choose a file / Send to grid. |
| [Agndex Dashboard](https://ui.watermelon.sh/dashboard/agndex-dashboard) | Developer-oriented settings and dark workspace hierarchy. Apply this to the device identity form, connection dialog, and supporting cards. |
| [Tallie Dashboard](https://ui.watermelon.sh/dashboard/tallie-dashboard) | Operational rows and live status hierarchy. Apply this to active transfer progress and previous activity. |
| [Copy Confirm](https://ui.watermelon.sh/animated-components/copy-confirm) | Brief clipboard confirmation on Receive. Keep focus on the action and show a readable copied state with reduced motion. |

Implement these patterns in AeroFile's existing Rust/eframe UI. Watermelon's source components target React and Tailwind, so use their documented patterns to specify the desktop widgets. The plan assumes the desktop app will continue to use eframe and the existing Rust engine. [Watermelon framework support](https://ui.watermelon.sh/framework-support) · [AeroFile rendering stack](Cargo.toml)

## 2. Screen plan

| Screen | Layout and interactions |
|---|---|
| **Send** | Put **Choose a file** and **Send to** side by side, with **Nearby devices** below. Support single-file drop, native browse and change, and CLI file preselection. Show the selected filename and size, preserve remembered devices, and select peers by identity. Enable Send once a file and target are ready and the transfer slot is free. Desktop manual connection stays in a dialog opened from Send. Validate an address or invitation, surface resolution errors, and return focus to the invoking action. Preserve the raw-address pairing check. |
| **Receive** | Put the receiving toggle, discoverability state, real invitation QR, and **Copy invitation** above **Incoming requests**. Show available addresses and an explanation when discovery fails. Surface pending requests from any page. Each request shows file name, size, sender identity, and pairing information where applicable. Use **Accept and save** to open the native save chooser and keep **Decline** available. |
| **Transfers** | Put the active transfer first, then recent activity. Show direction, file, peer, phase, transferred bytes, and percentage where measurable. Show speed only when derived from live byte samples. Distinguish preparing, waiting, transferring, paused, verifying, completed, declined, and interrupted states. Offer **Open received file** after verified publication and show a useful error when the saved path is missing. |
| **Settings** | Use the prototype's **Device identity** and **Appearance** cards. Initialize identity from the configured name or current hostname. Validate and persist the visible name, then update the mDNS advertisement if receiving is enabled. Keep the appearance card informational while Tokyo Night and JetBrains Mono Nerd Font are the single design. |

The preview's **Scan QR** opens a simulated Android flow. For the desktop Send screen, use **Enter invitation** with paste support. The desktop Receive screen still shows a real invitation QR that an Android device can scan.

## 3. Implementation sequence

1. **Build the shell and reusable widgets.** Add desktop-specific navigation and page state to the shared renderer. Keep file, recipient, and manual-entry state intact when changing pages. Implement common cards, device rows, buttons, status labels, and dialogs. Prototype keyboard navigation, focus restoration, and narrow resizing before wiring all pages. [Shared UI](src/ui.rs)
2. **Wire Send and Receive to platform actions.** Reuse native file selection, desktop drag-and-drop, mDNS discovery, invitation generation, pairing and trust checks, and the native save chooser. Preserve selected-state feedback when a peer disappears. Reflect advertising confirmation and failures in the Receive panel. [Linux integration](src/platform/linux.rs) · [Invitation resolution and engine](src/engine.rs)
3. **Expose shared transfer state and history.** Use a structured active transfer snapshot, with one source of truth for the desktop and Android redesigns. Reuse existing receive receipts and retain older records with missing metadata. Add persistent outgoing history for acknowledged sends so the Transfers list matches the preview across relaunches. Keep verification and save acknowledgement distinct from reaching 100% bytes. [Engine state and receipt storage](src/engine.rs#L52) · [Android redesign plan](ANDROID-REDESIGN-PLAN.md)
4. **Implement device identity.** Persist the app-specific display name in the existing data directory. Re-advertise under the new display name when receiving is on, keeping the endpoint identity and remembered routes valid. Check that failures to refresh advertising are visible and that the displayed state reflects what happened. [Linux discovery and data directory](src/platform/linux.rs)

## 4. Acceptance checks

- Compare all four desktop screens with the HTML at a wide window, the default size, and the smallest supported size. Capture Send with a selected file and peer, Receive with a pending request, Transfers with active and completed entries, and Settings after saving the device name. Check at 100% and fractional display scaling.
- Verify complete keyboard use, including tab order, visible focus, modal dismissal and focus return, and scroll behavior. Test long file and peer names, non-Latin filenames, offline font loading, and reduced-motion clipboard feedback.
- Run real desktop-to-Android transfers in both directions. Cover drag-and-drop and native file picking, CLI preselection, nearby discovery, manual pairing, QR invitation scanning from Android, accept and decline, save cancellation, interruption, metered-data consent where applicable, and reopening received files after relaunch.
- Verify the renamed desktop appears on a second device, and test discovery failure and recovery. Check send and receive history after relaunch, including older receipts. Verify actual desktop behavior on Wayland and X11 where available. Smoke-test Android after shared engine changes.

This plan is based on the HTML and application source plus Watermelon's public documentation. Rendered desktop comparison and live transfer checks belong to implementation.
