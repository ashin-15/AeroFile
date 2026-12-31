---
name: AeroFile Linux Desktop
description: Tokyo Night workspace for sending and receiving files.
colors:
  canvas: "#181A26"
  rail: "#151722"
  panel: "#202332"
  control: "#282C3C"
  field: "#0A0A0A"
  border: "#373D52"
  text: "#D7DFF9"
  muted: "#ABB3CD"
  primary: "#8BADFF"
  focus: "#7DCFFF"
  selected: "#25334B"
  success: "#9ECEAD"
  attention: "#E0AF68"
  error: "#F997A1"
  drop-surface: "#26314A"
typography:
  display:
    fontFamily: "JetBrains Mono Nerd Font, monospace"
    fontSize: "24px"
    fontWeight: 700
  display-compact:
    fontFamily: "JetBrains Mono Nerd Font, monospace"
    fontSize: "20px"
    fontWeight: 700
  title:
    fontFamily: "JetBrains Mono Nerd Font, monospace"
    fontSize: "18px"
    fontWeight: 700
  filename:
    fontFamily: "JetBrains Mono Nerd Font, monospace"
    fontSize: "14px"
    fontWeight: 700
  body:
    fontFamily: "JetBrains Mono Nerd Font, monospace"
    fontSize: "13px"
    fontWeight: 400
  action:
    fontFamily: "JetBrains Mono Nerd Font, monospace"
    fontSize: "13px"
    fontWeight: 700
  compact-label:
    fontFamily: "JetBrains Mono Nerd Font, monospace"
    fontSize: "11px"
    fontWeight: 400
rounded:
  control: "8px"
  panel: "14px"
spacing:
  dialog-padding: "18px"
  card-padding: "16px"
  card-padding-compact: "12px"
  card-stack: "10px"
  card-stack-compact: "7px"
  page-stack: "20px"
  page-stack-compact: "14px"
  guide-stack: "26px"
  button-inline: "11px"
  button-block: "6px"
  page-inset: "24px"
  page-inset-compact: "16px"
components:
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.rail}"
    typography: "{typography.action}"
    rounded: "{rounded.control}"
    padding: "{spacing.button-block} {spacing.button-inline}"
  button-secondary:
    backgroundColor: "{colors.control}"
    textColor: "{colors.text}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "{spacing.button-block} {spacing.button-inline}"
  navigation:
    backgroundColor: "{colors.rail}"
    textColor: "{colors.muted}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "42px"
  navigation-selected:
    backgroundColor: "{colors.selected}"
    textColor: "{colors.focus}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "42px"
  navigation-compact:
    typography: "{typography.compact-label}"
    height: "52px"
  card:
    backgroundColor: "{colors.panel}"
    textColor: "{colors.text}"
    rounded: "{rounded.panel}"
    padding: "{spacing.card-padding}"
  card-compact:
    padding: "{spacing.card-padding-compact}"
  file-drop:
    backgroundColor: "{colors.drop-surface}"
    rounded: "{rounded.panel}"
    padding: "{spacing.card-padding}"
  device-row:
    textColor: "{colors.text}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "54px"
  device-row-selected:
    backgroundColor: "{colors.selected}"
    textColor: "{colors.focus}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "54px"
  connect-field:
    backgroundColor: "{colors.field}"
    textColor: "{colors.text}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "2px 4px"
  connect-dialog:
    backgroundColor: "{colors.panel}"
    textColor: "{colors.text}"
    rounded: "{rounded.panel}"
    padding: "{spacing.dialog-padding}"
---

# Design System: AeroFile Linux Desktop

## Overview

**Creative North Star: "Tokyo Night file transfer workspace"**

AeroFile puts the current file, peer and transfer state in view with dark surfaces and consistent mono typography. The interface leads with the current destination and keeps the other destinations visible while the page scrolls.

The blue file surface and its postcard illustration identify where to begin on Send. Elsewhere, neutral panels and brief status labels keep pairing, receiving and verification legible.

**Key Characteristics**

- A persistent navigation rail or bottom bar alongside a scrollable workspace.
- Blue primary actions, cyan selection and plain-language status.
- One bundled mono family for interface text and file details.

The approved Linux desktop plan establishes Tokyo Night, JetBrains Mono Nerd Font, the Send, Receive, Transfers and Settings shell, and the guided Files → Device → Review sequence. [Desktop redesign plan](plan/DESKTOP-REDESIGN-PLAN.md)

## Colors

Tokyo Night pairs cool dark surfaces with blue and cyan accents.

### Primary

- **Periwinkle** fills primary actions and the transfer progress bar. The dark rail color supplies text contrast on filled buttons.

### Secondary

- **Cyan** distinguishes current or selected destinations and devices, the file-drag border, and active widget strokes. It also appears in the brand mark.

### Tertiary

- **Soft green** identifies successful discovery, remembered senders and verified results.
- **Amber** signals discovery trouble, a paused transfer, a declined transfer or a transfer that needs review.
- **Rose** highlights transfer and validation errors, including an unavailable file and a failed connection check.

### Neutral

- **Canvas and rail** establish the workspace and persistent navigation.
- **Panel and control** establish the card and button layers. The address field uses a near-black fill. **Border** separates surfaces. An unticked checkbox has a lighter outline of its own, at least 3:1 against the panel.
- **Text and muted text** separate content from hints, paths and metrics.
- **Selected blue** marks chosen rows and interactive states. **Drop surface and postcard** belong to the file chooser.

**The Status Text Rule.** Pair meaningful status color with a readable label that names what happened or what needs attention.

## Typography

The desktop bundles regular and bold JetBrains Mono Nerd Font. The native text renderer retains egui's fallback families for missing glyphs. Sizes below map from native egui points to the DESIGN.md token format. Android multiplies its text sizes by the system font size, and its bottom navigation takes two rows when four labels no longer fit across.

### Hierarchy

- **Display (24 pt, bold)** names the current step. Compact windows use 20 pt bold.
- **Title (18 pt, bold)** names a card or dialog.
- **Filename (14 pt, bold)** identifies the selected or saved file. File rows use 13 pt bold.
- **Body (13 pt, regular)** carries labels, notes and transfer details. Primary button labels use the bold face at the same size.
- **Compact labels (11 pt, regular)** preserve full destination names in bottom navigation.

## Layout

Keep the shell visible and scroll each destination vertically. At 590 pt and above, use a 164 pt rail with the brand and four labeled destinations. Below 590 pt, move navigation to the bottom and the brand into the workspace. Use 24 pt horizontal and 28 pt vertical insets with the rail and 16 pt horizontal and 12 pt vertical insets without it.

Center Send in a column up to 444 pt wide. Use 26 pt between groups. Mark the current step in cyan and earlier steps with green checks. The file drop target is 210 pt tall or 185 pt in compact windows. Keep the recipient and count on the final action. Other pages use up to 576 pt and 20 pt between groups. Compact layouts reduce spacing to 14 pt.

## Elevation & Depth

At rest, cards rely on tonal surfaces and a one-point stroke. The navigation shell and workspace have their own tones. The centered manual connection dialog uses egui's dark backdrop with the flat panel frame and a one-point stroke.

**The Surface Hierarchy Rule.** Establish resting card depth with fill and a one-point border. Reserve the postcard illustration for the file chooser.

## Shapes

Use 14 pt corners for cards and the manual connection dialog, and 8 pt corners for styled control states. The file chooser shares the card radius and centers the illustration and primary action. Invitation QR images retain square, high-contrast modules and a four-module quiet zone.

## Components

### Buttons

Primary actions use a periwinkle fill and a bold dark label. Secondary buttons use the control fill and light text. Standard button padding is 6 pt vertically and 11 pt horizontally. Hover and active widget states use cyan strokes, with selected blue on weak fills. Use the disabled state when the required file or peer is unavailable or the transfer slot is occupied.

### Cards and device rows

Cards group one task or a related status. A supported file drag covers the window with a selected-blue overlay and cyan border. Hover over a selected filename to check its local path. Nearby devices use a full-width selectable row (54 pt tall), with cyan text for the selected device. Truncated names have hover text with the full name.

### Navigation

The rail uses left-aligned labels in vertically arranged controls (42 pt tall). The bottom bar uses equal-width controls (52 pt tall) and keeps all four text labels visible. Selection uses cyan text with a blue fill in the rail or a top rule in the bottom bar. Requests and active transfers link to the relevant destination.

### Manual connection

Enter invitation opens the centered modal from the Device step. The modal uses the standard panel material and 18 pt padding. Its content width is capped at 352 pt and constrained by the window width minus 86 pt. A single-line field takes an address or invitation and receives focus on opening and after a failed check. Use device and Cancel sit below the field. A pending check changes Use device to Checking… and an error appears below the field. Cancelling returns focus to Enter invitation. Choosing a valid device advances to Review without sending.

### Remembered devices

Linux Settings lists every remembered device with a Forget button; the Device step lists those it can send to. Android lists them all in the collapsed Remembered devices group on Send, each with Forget. A claimed name that nothing has confirmed ends in "(new)". Devices that share a name also show a short piece of their ID. Long names wrap.

### Invitation and transfer status

Receive centers the receiving switch when off and shows discovery status and the invitation when on. A pending request replaces these controls until the recipient chooses Accept and save or Decline. Its heading names the sender and the file count; below the files and total, a new device shows the code, grouped in fours, and a checkbox to remember it. While the sender of an unconfirmed device is still comparing codes, the card shows only the name, the code and Decline. The invitation pairs a real QR with a copy button and available addresses. Copy feedback changes the button text for two seconds.

Transfer activity shows the current state first, then a blue progress bar with bytes and percentage when available. Active phases use cyan, confirmed saves use green, and interrupted or declined transfers use amber. The title names the other device, and the line under it names the file or the file count. Time left appears only after a few seconds of measured speed. An active transfer offers Stop; an ended one offers the next step: Resume or Try again, Send more files, Choose another device, or Back to Send. An unreachable device lists numbered things to check. Reaching 100% alone does not show success. Validation and open errors use rose. A verified received file can be reopened below the current activity.

## Do's and Don'ts

- **Do** keep destination labels visible in both navigation layouts.
- **Do** pair status colors with text and show progress together with bytes when available.
- **Do** keep the postcard illustration inside the file chooser.
- **Don't** extend file chooser artwork to other cards or the workspace background.
- **Don't** use status color as the sole indicator of a transfer outcome.
