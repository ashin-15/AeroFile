# Guided Linux desktop

Use one task per step rather than asking people to compare two panels and a device list. The [desktop renderer](../src/desktop_ui.rs) owns navigation and selection presentation. The existing engine remains responsible for identity, network connections, consent, verification, receipts and resumable work. See the [design system](../DESIGN.md) for dimensions and colors.

## Navigation

Keep Send, Receive, Transfers and Settings visible beside a scrollable column. At less than 590 points, use a labeled bottom bar. Changing destinations preserves the draft. During an active transfer, Send links to the transfer or incoming request instead of starting another one.

## Send

1. **Files.** Open the native picker from the illustrated drop area, drop files on X11 or XWayland, or supply a launch file. Advance after a first selection. Returning here shows names, sizes, totals, removal and Add files. Keep valid entries when reporting unreadable files or the 256-file limit.
2. **Device.** Choose a nearby or remembered device, or use Enter invitation to validate an invitation or address. Escape cancels the dialog and restores focus. Selection advances to Review without sending.
3. **Review.** Check the recipient, file list and total. Back and Edit files keep the draft. When a nearby peer disappears, show its name and recovery advice. Only the final action naming the count and recipient starts a transfer.

## Receive, Transfers and Settings

- **Receive** starts off. Enabling it shows discovery, a real invitation QR, copy feedback and addresses. A request takes priority. Compare codes before opting to remember a device. Accept and save opens the native file or batch folder chooser. Declining or cancelling saves nothing.
- **Transfers** puts the current phase, pairing and measured bytes first. Reaching 100% does not confirm publication. Show Saved and verified only on a single or batch receipt. Offer Resume and Discard for persisted interrupted batches and let the recipient reopen the last verified file after relaunch.
- **Settings** displays the existing device name, Tokyo Night and JetBrains Mono Nerd Font. It does not edit identity, appearance or storage.

## Checks

Run the [Rust gate](../README.md#development-checks) and check the Android debug build. Inspect all four pages at 360 × 440, 780 × 640 and wide, including fractional scale. Check keyboard focus and modal cancellation, long names, selection errors and unavailable devices. Use disposable peers to test discovery, invitations, address pairing, optional trust, explicit consent and denial. Verify single and batch transfers in both directions, interruption, resume, discard and reopening a receipt after relaunch. Compare received bytes, not just the progress bar.
