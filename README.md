<p align="center">
  <img src="assets/icon.svg" alt="Crabshot icon" width="128">
</p>

<h1 align="center">Crabshot</h1>

Crabshot is a screenshot tool for the desktop. Press a key, drag over the part of the
screen you want, annotate up, then copy it or save it.

It's inspired by Lightshot, an old screenshot tool that did this one job well. Crabshot is
written in Rust with [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), the UI
framework behind the Zed editor.

<p align="center">
  <img src="assets/screenshot.png" alt="A selected region showing each annotation tool, with the tool bars beside it">
</p>

## Platforms

| Platform | Supported now | Planned |
|---|:---:|:---:|
| Linux, KDE Plasma (Wayland) | ✅ | ✅ |
| Linux, Hyprland (Wayland) | ❌ | ✅ |
| Linux, GNOME (Wayland) | ❌ | ✅ |
| Linux, MATE and other X11 desktops | ❌ | ✅ |
| Windows 10 and 11 (64-bit) | ✅ | ✅ |
| macOS | ❌ | ✅ |

It has been tested on KDE Plasma on Wayland and on Windows 11. Windows 10 should work
too, but nobody has tried it yet, and the same goes for Hyprland. GNOME still needs a
different overlay window and clipboard path, and X11 needs its own capture and shortcut
code.

## Building

There are no releases yet. Crabshot is in active development, so for now you build it
from source. You need a recent Rust toolchain (the exact version is pinned in
`rust-toolchain.toml`).

### Linux

You also need the usual development packages for Wayland, xkbcommon and Vulkan.

```sh
cargo build --release
```

The global shortcut is registered under the app's desktop entry, so install a
development copy once (it also installs the icon):

```sh
./scripts/dev-install-desktop-entry.sh
```

To build the release files, a tarball and an AppImage, run `./scripts/package-linux.sh`.
They end up in `dist/`. The tarball has an `install.sh` that installs into `~/.local`, and
the AppImage installs its menu entry with `--install`. The *Release* workflow on GitHub
builds the same files on Ubuntu 22.04, so they run on older distributions too.

### Windows

You also need the Visual Studio Build Tools with the "Desktop development with C++"
workload, which Rust uses to link.

```powershell
cargo build --release
```

To build the installer, run `.\scripts\package-windows.ps1`. It writes
`dist\Crabshot-<version>-x86_64.msi`, for 64-bit Windows 10 and newer, and needs the .NET
SDK (`winget install Microsoft.DotNet.SDK.10`) to fetch WiX, the installer toolkit. The
*Release* workflow on GitHub builds the same file.

The installer puts Crabshot in Program Files and the Start menu, asks whether it should
start when you sign in, and offers to launch it at the end. You uninstall it from
Settings > Apps. For a silent install, run `msiexec /i Crabshot-<version>-x86_64.msi /qn`,
and add `AUTOSTART=0` to leave out starting at sign-in.

## Using it

```sh
crabshot            # start in the background (tray icon + shortcut)
crabshot capture    # take a screenshot now
crabshot settings   # open the settings
crabshot quit       # stop it
```

From a build, that's `./target/release/crabshot` (`.\target\release\crabshot.exe` on
Windows). On Windows, the installer adds a Start menu entry that starts it in the
background.

The capture shortcut is Ctrl+Shift+Print by default.

- **Linux:** the first time Crabshot starts, your desktop asks you to confirm the
  shortcut. If your desktop has no global shortcut support, bind `crabshot capture` to a
  key in its own keyboard settings instead.
- **Windows:** Crabshot registers the shortcut itself, and you change it in the
  settings. If another app already uses the key, the settings say so. To use Print
  Screen on its own on Windows 11, first turn off *Use the Print screen key to open
  screen capture* under Settings > Accessibility > Keyboard.

In the overlay, Ctrl+C or Enter copies and closes, Ctrl+S saves, Ctrl+Z undoes and Esc
backs out one step at a time. The tool letters (R, E, L, P, H, T, B, O, N) pick a tool, and
pressing the active tool again shows its options.

## Contributing

Contributions are welcome.

1. For anything bigger than a small fix, open an issue first so we can agree on the
   approach.
2. Read `docs/ARCHITECTURE.md`. It explains how the pieces fit together and why some
   choices were made.
3. Before sending a pull request, make sure these pass:

   ```sh
   cargo fmt --all
   cargo clippy --workspace --all-targets
   cargo test --workspace
   ```

4. Keep changes focused and describe what you tested and on which desktop.

On Linux the project prefers generic mechanisms (xdg-desktop-portal, standard Wayland
protocols, freedesktop specs) so it runs on as many desktops as possible. Desktop-specific
code is fine as an optional fast path, but never as the only way something works.

Crabshot has only been tested extensively on KDE Plasma. If you use GNOME, Hyprland,
Sway, MATE or another desktop, trying it out and reporting what happens would help a lot.
Please include your desktop, distribution and session type (Wayland or X11), and the
output of:

```sh
RUST_LOG=crabshot=debug,crabshot_ui=debug,crabshot_capture=debug ./target/release/crabshot
```

## AI disclaimer

Parts of this project, including this readme were created using AI Assistance. AI was
used to assist in cross-platform compatibility.
