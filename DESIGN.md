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
  contours: "#354565"
typography:
  display:
    fontFamily: "JetBrains Mono Nerd Font, monospace"
    fontSize: "34px"
    fontWeight: 700
  display-compact:
    fontFamily: "JetBrains Mono Nerd Font, monospace"
    fontSize: "28px"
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
  page-stack: "12px"
  page-stack-compact: "8px"
  column-gap: "16px"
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
    height: "46px"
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
    height: "40px"
  device-row-selected:
    backgroundColor: "{colors.selected}"
    textColor: "{colors.focus}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "40px"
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

The blue file surface and its contour lines identify where to begin on Send. Elsewhere, neutral panels and brief status labels keep pairing, receiving and verification legible.

**Key Characteristics**

- A persistent navigation rail or bottom bar alongside a scrollable workspace.
- Blue primary actions, cyan selection and plain-language status.
- One bundled mono family for interface text and file details.

The approved Linux desktop plan establishes Tokyo Night, JetBrains Mono Nerd Font, the Send, Receive, Transfers and Settings shell, and the paired Send cards. [Desktop redesign plan](DESKTOP-REDESIGN-PLAN.md)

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
- **Panel and control** establish the card and button layers. The address field uses a near-black fill. **Border** separates surfaces.
- **Text and muted text** separate content from hints, paths and metrics.
- **Selected blue** marks chosen rows and interactive states. **Drop surface and contours** belong to the file chooser.

**The Status Text Rule.** Pair meaningful status color with a readable label that names what happened or what needs attention.

## Typography

The desktop bundles regular and bold JetBrains Mono Nerd Font. The native text renderer retains egui's fallback families for missing glyphs. Sizes below map from native egui points to the DESIGN.md token format.

### Hierarchy

- **Display (34 pt, bold)** names the current destination. Compact windows use 28 pt bold.
- **Title (18 pt, bold)** names a card or dialog.
- **Filename (14 pt, bold)** identifies the selected or saved file. The incoming request name uses 16 pt bold.
- **Body (13 pt, regular)** carries labels, notes and transfer details. Primary button labels use the bold face at the same size.
- **Compact labels (11 pt, regular)** preserve full destination names in bottom navigation.

## Layout

Keep the shell visible and scroll each destination vertically. The left rail has a configured width of 220 pt at viewport widths of 950 pt and above and 164 pt from 590 pt. Below 590 pt, move navigation to an equal-width row at the bottom and move the brand into the workspace header. The workspace insets are 24 pt horizontally and 12 pt vertically with a rail, and 16 pt horizontally and 8 pt vertically with the bottom bar. The configured content width limit is 1080 pt.

On Send, place Choose a file and Send to in a 56:44 pair with a 16 pt gap once available content width reaches 490 pt. Below that width, stack them in the same reading order. Put Nearby devices below both layouts. Both cards use a minimum content height of 154 pt with the rail and 96 pt at compact window sizes. Cards use 16 pt internal padding and 10 pt internal vertical gaps with the rail, and 12 pt padding and 7 pt gaps in compact windows. The workspace's vertical spacing steps down from 12 pt to 8 pt.

## Elevation & Depth

At rest, cards rely on tonal surfaces and a one-point stroke. The navigation shell and workspace have their own tones. The centered manual connection dialog uses egui's dark backdrop with the flat panel frame and a one-point stroke. Contours are clipped to the right side of the file surface.

**The Surface Hierarchy Rule.** Establish resting card depth with fill and a one-point border. Reserve the contour motif for the file chooser.

## Shapes

Use 14 pt corners for cards and the manual connection dialog, and 8 pt corners for styled control states. The file chooser shares the card radius and adds fine concentric arcs inside the surface. Invitation QR images retain square, high-contrast modules and a four-module quiet zone.

## Components

### Buttons

Primary actions use a periwinkle fill and a bold dark label. Secondary buttons use the control fill and light text. Standard button padding is 6 pt vertically and 11 pt horizontally. Hover and active widget states use cyan strokes, with selected blue on weak fills. Use the disabled state when the required file or peer is unavailable or the transfer slot is occupied.

### Cards and device rows

Cards group one task or a related status. The file chooser changes from its blue fill to selected blue with a cyan border during a file drag. Nearby devices use a full-width selectable row (40 pt tall), with cyan text for the selected device. Truncated names have hover text with the full name.

### Navigation

The rail uses left-aligned labels in vertically arranged controls (42 pt tall). The bottom bar uses equal-width controls (46 pt tall) and keeps all four text labels visible. Selection uses cyan text and a dark blue fill. A cyan Incoming file button and an amber Review transfer button can appear in the header and link to the relevant destination.

### Manual connection

Enter invitation opens the centered modal from the Send to card, above Send file. The modal uses the standard panel material and 18 pt padding. Its content width is capped at 430 pt and constrained by the window width minus 86 pt. A single-line field takes an address or invitation and receives focus on opening and after a failed check. Use device and Cancel sit below the field. A pending check changes Use device to Checking… and an error appears below the field. Closing the modal returns focus to Enter invitation.

### Invitation and transfer status

Receive leads with receiving and discovery status. The Invitation card comes next when receiving is enabled and no request is pending. A pending request moves above the invitation so Accept and save and Decline are easy to reach. The invitation pairs a real QR with a copy button and available addresses. Copy feedback changes the button text for two seconds.

Transfer activity shows the current state first, then a blue progress bar with bytes and percentage when available. Ordinary transfer phases use the default text color, verification uses green, pause or decline uses amber, and errors use rose. A verified received file can be reopened from the card below.

## Do's and Don'ts

- **Do** keep destination labels visible in both navigation layouts.
- **Do** pair status colors with text and show progress together with bytes when available.
- **Do** keep the contour treatment inside the file chooser.
- **Don't** extend file chooser contours to other cards or the workspace background.
- **Don't** use status color as the sole indicator of a transfer outcome.
