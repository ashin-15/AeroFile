# AeroFile

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

## Product Purpose

AeroFile transfers one file at a time between Linux and Android devices. The sender chooses a file and destination. The receiver approves the request and chooses where to save it. The sender gets confirmation after the receiver verifies and saves the file.

## Operating Context

On Linux, users can browse, drop a file, or launch AeroFile with a file already selected. They can find a nearby device or connect by address or invitation. On Android, users can also scan an invitation QR code and share a file into AeroFile from another app.

## Capabilities and Constraints

- Use the existing Rust transfer engine and platform file pickers.
- Keep the pairing code comparison available for new devices reached by typed address.
- Preserve verified receive receipts so saved files can be reopened after relaunch.

## Evidence on Hand

The desktop plan and interactive prototype describe Send, Receive, Transfers, and Settings. The preview illustrates states with sample data. The app derives its device list and transfer states from its engine.
