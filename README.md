# AeroFile

<img src="assets/aerofile.svg" alt="AeroFile logo" width="80" height="80">

AeroFile sends one file at a time between Linux and Android 14+ devices. Open AeroFile on both devices and enable receiving on the destination. Select that device from Nearby, choose a file, and send. The recipient approves the offer and chooses where to save it. The sender receives a confirmation after the receiver verifies and saves the file.

## Build and run

On Linux, install a Rust toolchain, working Wayland or X11 graphics drivers, and your desktop's XDG file chooser portal. Start AeroFile with `cargo run --locked`. To open with a file preselected, append `-- /path/to/file`.

Run `./scripts/install-local.sh` to build the Linux release and add AeroFile to your application menu. The script installs the executable in `~/.local/bin` and the launcher and icon under `${XDG_DATA_HOME:-~/.local/share}`. Run it again to update the installation.

For Android, use JDK 21, Android SDK Platform 35, NDK 29.0.14206865, and the Rust ARM64 Android target. With `ANDROID_HOME` set, run:

```sh
rustup target add aarch64-linux-android
./android/build-apk.sh
```

The script produces `android/app/build/outputs/apk/debug/app-debug.apk`.

### Pilot builds

Extract the Linux pilot archive, enter its directory, and run `./scripts/install-local.sh --prebuilt ./aerofile`. The installer uses the bundled binary and adds the same application-menu entry as a source install.

Run `./android/build-apk.sh --pilot` to build `android/app/build/outputs/apk/pilot/app-pilot-unsigned.apk` with optimized Rust code. Align and sign it with the Android SDK tools and the pilot signing key before installing. The signed APK appears as **AeroFile Pilot** (`sh.aerofile.pilot`) and can be installed alongside AeroFile. Use the same signing key for pilot updates.

## Connect and retry

- If Nearby stays empty, enable receiving on the destination and scan or copy its invitation. You can also type its displayed IP address and port. For a new device reached by typed address, compare the code on both screens before allowing the send.
- A LAN invitation needs a network that allows the devices to talk directly. A guest network with client isolation may require the relay.
- Android pauses at a transfer window boundary when it detects a metered network. The user can continue on mobile data or wait for an unmetered network.
- After a disconnect that ends the connection, send and accept the same file again. The receiver reuses verified ranges from its local blob store. Android source files selected through the picker or Sharesheet are staged locally for the current app session.
- Linux saves to an unused filename in a destination that supports hard links. Android saves through the system document picker.

Linux listens on TCP and UDP port 41735 by default. Override it with `AEROFILE_PORT` when running a second instance. If your Linux firewall blocks incoming connections, allow this port from the other device or your trusted LAN. TCP serves manual address lookup and UDP carries the direct connection.

## Private relay

On a pilot host, install the matching Iroh relay server with `cargo install iroh-relay --version 1.5.0 --features server --locked`. Fill `access.allowlist` in [relay/pilot.toml](relay/pilot.toml) with the invited devices' public IDs, available as the `id` in their invitations. Start it with `iroh-relay --config-path relay/pilot.toml` and terminate HTTPS at a reverse proxy that forwards WebSocket upgrades to the loopback listener. Relay metrics are exposed locally on port 9090.

Set `AEROFILE_RELAY` to the HTTPS relay URL when launching Linux and when building the Android APK. Wait for the receiving device's invitation to include the `via` route before sharing it. Both devices must remain online during the send.

## Development checks

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The transfer test uses real loopback TCP and UDP sockets. It exercises address lookup, invitation parsing, code confirmation, a metered pause, and verification of the received file.

To test the private relay on loopback, point `AEROFILE_TEST_RELAY` at the server binary and run `cargo test --locked forwards_transfer_through_allowlisted_relay -- --ignored`. The test disables direct routes, verifies the saved bytes, and checks that an endpoint outside the allowlist stays offline.
