# AeroFile

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

## Product Purpose

AeroFile transfers files between Linux and Android devices. The sender reviews one or more files and chooses a device. The receiver approves the request and chooses one folder for a batch. Each saved file is verified and recorded so interrupted batches can resume.

## Operating Context

On Linux, users can browse for files, drop files into the window, or launch AeroFile with a file already selected. They can find a nearby device or connect by address or invitation. On Android, users can also scan an invitation QR code and share files into AeroFile from another app.

## Capabilities and Constraints

- Use the existing Rust transfer engine and platform file pickers.
- Keep the pairing code comparison available for new devices reached by typed address.
- Preserve verified receive receipts so saved files can be reopened after relaunch.

## Evidence on Hand

The [desktop design](plan/DESKTOP-REDESIGN-PLAN.md) describes the guided Files → Device → Review sequence and the Receive, Transfers and Settings views. The [screenshots](README.md#screenshots) show a reviewed transfer and its confirmation. The app derives its device list and transfer states from its engine.
