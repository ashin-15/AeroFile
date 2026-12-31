<p align="center">
  <img src="assets/aerofile.svg" alt="" width="88" height="88">
</p>

<h1 align="center">AeroFile</h1>

<p align="center"><strong>Send files between Linux and Android over your local network.</strong><br>
Pick a device, share files, and see when the recipient has saved and verified them.</p>

<p align="center">
  <a href="#linux"><img src="assets/badges/linux.svg" width="142" height="24" alt="Linux on Wayland and X11"></a>
  <a href="#android"><img src="assets/badges/android.svg" width="148" height="24" alt="Android 14 and later on ARM64"></a>
  <a href="https://github.com/ashin-15/AeroFile/actions/workflows/ci.yml"><img src="assets/badges/ci.svg" width="136" height="24" alt="GitHub Actions CI workflow"></a>
</p>

<p align="center">
  <a href="#screenshots">Screenshots</a> ·
  <a href="#why-aerofile">Why AeroFile?</a> ·
  <a href="#send-files">Send files</a> ·
  <a href="#install">Install</a> ·
  <a href="#build-and-run">Build and run</a> ·
  <a href="#private-relay">Private relay</a> ·
  <a href="#license">License</a>
</p>

## Screenshots

<table>
  <thead>
    <tr><th scope="col">Linux</th><th scope="col">Android</th></tr>
  </thead>
  <tbody>
    <tr>
      <td align="center">
        <img src="assets/screenshots/linux-send.png" width="620" alt="Linux Review step with one file, its size and the selected recipient"><br>
        <sub>Review the files and recipient before sending.</sub><br><br>
        <img src="assets/screenshots/linux-confirmed.png" width="620" alt="Linux Transfers view showing that the recipient saved and verified the file"><br>
        <sub>See when the recipient has saved and verified it.</sub>
      </td>
      <td align="center">
        <img src="assets/screenshots/android-receive.png" width="235" alt="Android Receive view with an incoming file request, pairing prompt, and Accept and Decline buttons"><br>
        <sub>Review the request and choose whether to accept.</sub>
      </td>
    </tr>
  </tbody>
</table>

*Linux shows a local desktop transfer. Android shows a pilot request with pairing details redacted.*

## Why AeroFile?

| Feature | What you get |
| --- | --- |
| **Direct local transfers** | Devices that can reach each other on the LAN can share files directly. A relay is optional. |
| **Nearby discovery and invitations** | Pick a device from Nearby. If it does not appear, use a QR code, an invitation, or the destination's IP address and port. |
| **Recipient control** | The recipient can review the file list, accept or decline the transfer, and choose one destination. Requests and remembered devices show device names; a name is marked new until you remember the device, and **Forget** removes it. A first connection via a typed address uses a code you compare on both screens. |
| **Verified delivery** | The sender sees confirmation after the receiver verifies and saves each file. |
| **Resume a batch** | Reopen Transfers and select **Resume**. AeroFile skips saved files and reuses verified portions of unfinished files. |
| **Metered-network controls on Android** | Android pauses at a transfer window boundary when it detects a metered connection. You can continue or wait for an unmetered connection. |

AeroFile supports up to **256 files per batch**. Both devices need a batch-capable version for multi-file sends. Direct transfers require a network that allows the devices to reach each other. A private relay can help when direct routes are unavailable.

## Send files

1. Open AeroFile on both devices. On the destination, open **Receive** and enable discovery.
2. On the sender, open **Send** and choose one or more files. On Linux, you can also drop files into the window. On Android, you can share them from another app.
3. Choose a device. On Linux, check **Review** and press **Send** with the file count and recipient. **Back** changes the device; **Edit files** adds or removes files. The recipient approves the batch once and chooses one folder. On Android, choose a writable on-device folder, such as a subfolder under Documents.
4. Check **Transfers** for confirmation. On Linux, wait for **Saved and verified** even if the byte counter reaches 100%. Either side can stop a transfer at any point with **Stop sending** or **Stop receiving**. Once the recipient has saved and verified the files, they leave your selection, so the next send holds only what you add after. A transfer that stops or is declined keeps them selected. If a batch is stopped or interrupted, enable receiving on the recipient again and select **Resume** on the sender.

On Android, AeroFile follows the system font size. TalkBack cannot read the app yet. On Linux, AeroFile names its controls for screen readers, but Orca reads only status changes and the comparison code, not buttons.

## Install

Download release files from the [GitHub Releases](https://github.com/ashin-15/AeroFile/releases) page. Release downloads are built without a relay (`AEROFILE_RELAY` is unset).

Verify downloaded files against `SHA256SUMS` before installing:

```sh
sha256sum -c --ignore-missing SHA256SUMS
```

### Linux (x86_64)

Requires Ubuntu 24.04 or newer, or Arch Linux, with Wayland or X11 graphics drivers and an XDG desktop portal. Extract the archive, enter its folder, and run the local installer without sudo:

```sh
tar -xzf aerofile-0.2.0-linux-x86_64.tar.gz
cd aerofile-0.2.0-linux-x86_64
./scripts/install-local.sh --prebuilt ./aerofile
```

The archive contains the stripped `aerofile` executable, `scripts/install-local.sh`, the icon, this README, `LICENSE`, `assets/fonts/OFL.txt`, and `THIRD-PARTY-NOTICES.txt`.

### Android (ARM64)

Requires Android 14 or newer on ARM64. Download `aerofile-0.2.0-android-arm64.apk` and install it directly.

Regular **AeroFile** (`sh.aerofile`) releases are signed with the same pilot signing key so existing installs update in place with their data and remembered devices kept. Expected signing certificate SHA-256:

```text
7f1354684e796642dfa1d0207fa799825f27f2263580acdbee84d10856de97c8
```

The APK bundles `LICENSE`, `OFL.txt`, and `THIRD-PARTY-NOTICES.txt` under `assets/`.

## Build and run

### Linux

On Linux, install a Rust toolchain, working Wayland or X11 graphics drivers, and your desktop's XDG file chooser portal. Start AeroFile with `cargo run --locked`. To open with files preselected, append `-- /path/to/file /path/to/another`. Launching AeroFile again, from the menu, a file manager or the command line, adds the files to the window that is already open and brings it forward where the desktop allows; Wayland desktops may only highlight it. Desktop drag-and-drop uses X11, including XWayland on Wayland desktops. Set `AEROFILE_NATIVE_WAYLAND=1` to use native Wayland with the file picker.

#### Install or update for your user

From the repository root, run `./scripts/install-local.sh` without sudo. This builds a locked release and installs the executable in `~/.local/bin` and the launcher and icon under `${XDG_DATA_HOME:-~/.local/share}`. After updating the checkout, repeat the same command. For a prebuilt release, run `./scripts/install-local.sh --prebuilt /absolute/path/to/aerofile` instead, using the new executable on each update.

#### Build an Arch Linux package (x86_64)

With `base-devel`, `cargo`, `desktop-file-utils` and the runtime dependencies listed in `packaging/arch/PKGBUILD` installed, run this from the repository root as a regular user:

```sh
(cd packaging/arch && makepkg)
```

The recipe builds the current checkout with `Cargo.lock` and stages the executable, launcher and icon under `/usr` in the package only. Run `pacman -Qlp packaging/arch/aerofile-*.pkg.tar.zst` to inspect the default output without installing it. To rebuild the same package version after updating the checkout, use `makepkg -f` in `packaging/arch`.

### Android

Install JDK 21, Android SDK Platform 35, Build Tools 35.0.0, and NDK 29.0.14206865. Set `ANDROID_HOME` to your SDK directory, then run:

```sh
rustup target add aarch64-linux-android
./android/build-apk.sh
```

The script produces `android/app/build/outputs/apk/debug/app-debug.apk`.

### Pilot builds

Extract the Linux pilot archive, enter its directory, and run `./scripts/install-local.sh --prebuilt ./aerofile`. The installer uses the bundled binary and adds the same application-menu entry as a source install.

Run `./android/build-apk.sh --pilot` to build `android/app/build/outputs/apk/pilot/app-pilot-unsigned.apk` with optimized Rust code. Align and sign it with the Android SDK tools and the pilot signing key before installing. The signed APK appears as **AeroFile Pilot** (`sh.aerofile.pilot`) and can be installed alongside AeroFile. Use the same signing key for pilot updates.

## Connect and retry

- If Nearby stays empty, enable receiving on the destination and scan or copy its invitation. You can also type its displayed IP address and port. For a new device reached by typed address, compare the code on both screens before allowing the send. When both devices run this version or later, the recipient learns the file names and sizes only after you confirm the codes match; an older recipient sees them while you compare.
- Choose a remembered device to send to it again without a code. To forget one, select **Forget** in Settings on Linux, or under **Remembered devices** in Send on Android.
- A device name is only what the other device calls itself. A send to a nearby device has no code step, so check that you expected it before accepting.
- A LAN invitation needs a network that allows the devices to talk directly. A guest network with client isolation may require the relay.
- Android pauses at a transfer window boundary when it detects a metered network. The user can continue on mobile data or wait for an unmetered network.
- If AeroFile could not reach the recipient, turn receiving on there and select **Try again**, or **Choose another device**. Your files stay selected.
- After an interrupted single-file transfer, send and accept the same file again to reuse verified ranges. For a batch, use **Resume** in Transfers. Unfinished received files and pending batch data are kept for seven days.
- The receiving device deletes its private transfer copy once a file is saved. Android also deletes its copy of a picked or shared file once it is off the list and no send or **Try again** still needs it, and at the next app start.
- Linux saves to an unused filename in a destination that supports hard links. Android saves through the system document picker.

Linux listens on TCP and UDP port 41735 by default. Override it with `AEROFILE_PORT` when running a second instance; it also needs its own `XDG_DATA_HOME`. If your Linux firewall blocks incoming connections, allow this port from the other device or your trusted LAN. TCP serves manual address lookup and UDP carries the direct connection.

## Private relay

On a pilot host, install the matching Iroh relay server with `cargo install iroh-relay --version 1.5.0 --features server --locked`. Fill `access.allowlist` in [relay/pilot.toml](relay/pilot.toml) with the invited devices' public IDs, available as the `id` in their invitations. Start it with `iroh-relay --config-path relay/pilot.toml` and terminate HTTPS at a reverse proxy that forwards WebSocket upgrades to the loopback listener. Relay metrics are exposed locally on port 9090.

Set `AEROFILE_RELAY` to the HTTPS relay URL when launching Linux and when building the Android APK. Wait for the receiving device's invitation to include the `via` route before sharing it. Both devices must remain online during the send.

## Development checks

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The transfer tests use real loopback TCP and UDP sockets. They cover pairing, metered pauses, multi-file delivery, filename conflicts, and replay of a save interrupted before confirmation.

Compare batch and single-file throughput locally with `cargo test --release --locked compares_batch_and_legacy_throughput -- --ignored --nocapture`. The benchmark uses 256 small files and a mixed 2 GiB batch. Use a temporary directory with several GiB of free space.

To test the private relay on loopback, point `AEROFILE_TEST_RELAY` at the server binary and run `cargo test --locked forwards_transfer_through_allowlisted_relay -- --ignored`. The test disables direct routes, verifies the saved bytes, and checks that an endpoint outside the allowlist stays offline.

## License

AeroFile is licensed under the [MIT License](LICENSE). The bundled JetBrains Mono Nerd Font files are licensed under the [SIL Open Font License 1.1](assets/fonts/OFL.txt). Third-party dependency notices are generated for each release build by `scripts/generate-third-party-notices.py` and included as `THIRD-PARTY-NOTICES.txt` in the Linux archive and `assets/THIRD-PARTY-NOTICES.txt` in the Android APK.
