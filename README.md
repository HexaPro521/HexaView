# HexaView

One viewer for every kind of file on Windows, Linux and macOS, written in Rust. It never changes the files it opens.

    cargo build --release
    target/release/hexaview [file or folder]

The result is a single executable. Press F1 in the app for shortcuts.

| System | Packages | Made by |
| --- | --- | --- |
| Windows 10 and 11, x64 | `HexaView-Setup.exe`, `HexaView-portable.exe` | `.\build-installer.ps1` (needs Inno Setup) |
| Linux x64, glibc 2.35 or newer | `HexaView-linux-x64.deb`, `HexaView-linux-x64.tar.gz` | `sh package/linux.sh` (needs `libasound2-dev`) |
| macOS 11 or newer, Apple and Intel | `HexaView-macos.dmg` | `sh package/macos.sh` |

GitHub builds and tests the Linux and macOS packages: Actions > build > Run workflow.

On Linux and macOS, **FFmpeg** plays video (`sudo apt install ffmpeg`, `brew install ffmpeg`). Without it,
MP3, FLAC, WAV, OGG, M4A and AIFF still play. On Linux, 7z, RAR and ISO need `libarchive-tools` (`bsdtar` on Fedora).
The macOS app is not notarized by Apple: the first time, allow it under System Settings > Privacy & Security.

## What it opens

| Kind | Formats | View |
| --- | --- | --- |
| Pictures | PNG, JPEG, GIF, WebP, BMP, TIFF, ICO, TGA, QOI, HDR, EXR, DDS, SVG, PSD | Zoom, rotate, animation, EXIF, save a copy |
| Pictures through the system | HEIC, AVIF, JPEG XL, camera RAW | Windows: codecs from the Microsoft Store. macOS: built in. Linux: FFmpeg; RAW shows the camera's own preview |
| Video and audio | MP4, MKV, MOV, WebM, AVI, MP3, FLAC, WAV, M4A, OGG... | Windows: whatever it has codecs for. Linux, macOS: FFmpeg |
| Documents | PDF (also locked), DOCX, PPTX, ODT, ODP, EPUB, HTML, Markdown | PDF exactly; the others as a reading view |
| Tables | CSV, TSV, XLSX, XLS, XLSB, ODS, SQLite | Sort, filter, copy |
| Text and code | Anything textual, any common encoding | Highlighting, find, wrap |
| Archives | ZIP, 7z, RAR, TAR, GZ, XZ, ZST, CAB, ISO | View an item, extract all |
| Other | TTF/OTF fonts, STL/OBJ models, EXE/DLL, ELF and Mach-O programs | Glyphs, 3D view, imports and exports |
| Everything else | | Hex, with search and a value inspector |

The type is decided by content first and name second. Any file can also be shown as text or hex.
The **...** menu can add HexaView to the "Open with" list on Windows and Linux; on macOS it is there once installed. Default apps are not changed.

## Safety

Programs and scripts are never started. Archive items cannot leave the chosen folder, and nothing is
overwritten. Documents cannot load anything from the network or run scripts.

## Known limits

- Word, PowerPoint and similar files show text, tables and pictures, not the original page layout.
- No find inside PDF and Office documents. Old DOC and PPT files open as hex.
- Text beyond 64 MB and tables beyond 500,000 rows are cut, with a notice. Hex has no limit.
- Linux and macOS draw PDFs with a built-in renderer; rare effects can look different.
- On Linux with Wayland, dropping files on the window does not work. Use Open or the file list.
- No color management. Password-protected archives cannot be opened.

## Code

| File | Contents |
| --- | --- |
| `doc.rs` | Detects the type and loads the file, on a background thread |
| `office.rs`, `archive.rs`, `mesh.rs` | Documents, archives, 3D models |
| `win.rs`, `media.rs` | Windows: thumbnails, codecs, PDF, registry; sound and video |
| `unix.rs`, `media_unix.rs`, `mac.rs` | The same for Linux and macOS; files opened from Finder |
| `app.rs`, `views.rs`, `text.rs`, `theme.rs` | The window and one view per kind of content |

`cargo test` runs the unit tests and drives the real interface off-screen; pictures of every view
are left in `target/tmp/shots`. Settings live in `%LOCALAPPDATA%\HexaView`,
`~/.config/hexaview` or `~/Library/Application Support/HexaView`.
