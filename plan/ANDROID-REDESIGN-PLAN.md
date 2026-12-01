# AeroFile Android redesign plan

Use the [supplied reference](AeroFile%20Four-Screen%20Transfer%20Suite.png) as the visual specification for four tabs: **Send, Connect, Receive, and Transfers**. Keep the compact AeroFile wordmark, dark navy surfaces, pale monospace typography, blue primary actions, and cyan selection outlines. Use real device names, files, addresses, QR codes, and transfer statistics in the app.

## 1. Build the shared Android layout

AeroFile currently renders a single scrolling Rust/egui screen. Kotlin handles Android integration such as file selection, QR scanning, clipboard access, and nearby discovery. Add an Android-specific layout to the existing renderer and reuse those integrations. Before building all four screens, prototype the tab bar and Connect input to verify keyboard behavior, system insets, and TalkBack. That check will determine whether any controls need native Android views. [Current UI](src/ui.rs#L61) · [Android integration](android/app/src/main/java/sh/aerofile/MainActivity.kt#L71)

- Use a shared branded header, fixed bottom navigation with icon and text labels, and independently scrollable screen content. Anchor the Send button above the navigation bar.
- Define shared colors, type sizes, spacing, corner radii, and control states from the reference. Allow cards and action rows to expand for long names and larger text.
- Keep the active tab, selected file, recipient, and Connect draft when switching screens. Make the reference’s Connect back arrow return to Send when opened through **Connect manually**.
- Account for the status bar, system navigation, and keyboard. AeroFile targets SDK 35, which enables edge-to-edge by default on Android 15. [Android build configuration](android/app/build.gradle.kts) · [Android edge-to-edge guidance](https://developer.android.com/about/versions/15/behavior-changes-15)

## 2. Implement the four screens

| Screen | Reference layout | Behavior to wire up |
|---|---|---|
| **Send** | File name and size card with **Change**, nearby device list, selected peer outline and checkmark, and **Send to [device]** at the bottom. | Reuse the Android picker and Share-to-AeroFile flow. Keep remembered devices available. Enable Send once a file is staged, a recipient is selected, and the transfer slot is free. Show a platform label only when discovery provides it. |
| **Connect** | Address or invitation field, blue **Connect** button, and separate **Scan QR** panel. | Route pasted text and scans through the same resolver. Show resolving and actionable error states. On success, return to Send with the recipient selected and the file still staged. Preserve the existing pairing-code step where required. |
| **Receive** | **Discoverable** switch, invitation QR, device name and address, **Copy address**, **Share invite**, and an incoming request card. | Generate the QR from the current invitation. Copy the displayed address and share the invitation link through Android’s share sheet. Surface pending requests from any tab and put Accept and Decline on Receive. Keep pairing details visible where applicable and launch the Android save picker on Accept. |
| **Transfers** | Active transfer card with direction, peer, progress, bytes, and speed. Completed cards with **Open file** for saved incoming files. | Show preparation, waiting for acceptance, sending or receiving, metered pause, verification, completion, and failure. Keep **Continue on mobile data** reachable. Open received files through their saved document URI. |

## 3. Add the data the reference requires

- **Connect result.** The current Android dialog stores the target and resolution happens when Send is pressed. Move resolution into the Connect action and retain whether the target came from a raw address or an invitation, since the send path uses that distinction for pairing. [Target handling](src/ui.rs#L200) · [Send and pairing](src/engine.rs#L450)
- **Transfer state and speed.** Add a structured snapshot with direction, file, peer, phase, and byte counts. Calculate speed from measured byte changes over elapsed time. Handle resumed ranges and zero-byte files, and distinguish full byte progress from successful verification and saving. [Engine state](src/engine.rs#L52) · [Receive and save](src/engine.rs#L374)
- **Completed files.** Populate the Completed section from the existing receive receipts. Preserve older entries and add optional metadata where needed for file size and sender display. Show a clear error if a saved document can no longer be opened. [Receipt storage](src/engine.rs#L161) · [Open received file](android/app/src/main/java/sh/aerofile/MainActivity.kt#L123)

## 4. Verify before shipping

- Capture all four screens in the states shown in the reference. Compare header and navigation placement, card spacing, type hierarchy, and action prominence. Repeat on a compact phone and at large font scale, including Connect with the keyboard open.
- Run real Android-to-desktop transfers in both directions. Cover nearby discovery, manual address, QR scan, Android share-in, pairing, accept and decline, save-picker cancellation, progress, and reopening a completed file after relaunch.
- Check TalkBack focus order and selected states, QR readability on a second device, and recovery from camera denial, peer loss, metered pause, or interrupted transfers. Smoke-test the desktop UI because it shares the renderer and engine.

This is a source-based plan. The proposed interaction decisions are to return users to Send after Connect succeeds and to use the existing receive receipts for Completed. Device and visual verification are part of implementation.
