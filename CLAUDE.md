# HexaView

HexaView is a viewer for every kind of file, for Windows, Linux, macOS and the browser, written in Rust with egui/eframe.
It is one of the Hexa apps, which look and work alike. `README.md` says what it can do.

## Code
- `doc.rs`: finds out what a file is and loads it in the background. `views.rs`, `text.rs`: one view per kind.
- `office.rs`, `archive.rs`, `mesh.rs`, `pdf.rs`, `raw.rs`: formats. `app.rs`: the window.
- `win.rs`, `unix.rs`, `web.rs` have the same functions for each system, as do `media.rs`, `media_unix.rs`, `media_web.rs`. `wave.rs` reads how loud a
  sound is (not in the browser, where it would stop the page).

## Checks
- Run `cargo test` before every commit and, after touching `#[cfg]` lines or web code, build the website.
- `tests/ui.rs` uses the interface off-screen and leaves pictures in `target/tmp/shots`.
- Website: `build-web.ps1`.

## Rules
- It never changes the files it opens and never starts programs or scripts. Documents load nothing from the network.
- Unpacked archive items must stay inside the chosen folder.
- The look comes from `vendor/hexa-ui`, a copy of the shared `Software\Shared\hexa-ui`. Never edit the copy: change the
  shared one and run `Software\Shared\sync.ps1`. Without that folder, leave the shared look as it is and say so.
- For colours use `hexa_ui::Palette` or this app's own theme constants. Dark is the default and greys stay neutral.
- The Android app is its website in a small shell (`Software\Shared\android`); `release.ps1 -For android` makes it.
- Releases and the website are made only with `Software\release.ps1`. Raise the version in `Cargo.toml` first.
- Commit every finished change once its tests pass. Push and publish only when asked.
- The `target` folder holds only build output.
- The licence is 0BSD (`LICENSE`). After changing a library or font, run `python -X utf8 Shared/licence/make.py HexaView` in the
  `Software` folder, which renews `THIRD-PARTY.txt`.
- On the web, the program draws with wgpu where there is WebGPU, and with `glow` (WebGL) otherwise. Never use wgpu's own WebGL: it stays empty in Safari on the iPhone simulator.
