# HexaView

One viewer for every kind of file on Windows, written in Rust. It never changes the files it opens.

    cargo build --release
    target\release\hexaview.exe [file or folder]

`.\build-installer.ps1` makes the installer and a portable copy in `dist` (needs Inno Setup).
The result is a single executable. Press F1 in the app for shortcuts.

## What it opens

| Kind | Formats | View |
| --- | --- | --- |
| Pictures | PNG, JPEG, GIF, WebP, BMP, TIFF, ICO, TGA, QOI, HDR, EXR, DDS, SVG, PSD | Zoom, rotate, animation, EXIF, save a copy |
| Pictures through Windows | HEIC, AVIF, JPEG XL, camera RAW | Needs the matching codec from the Microsoft Store |
| Video and audio | MP4, MKV, MOV, WebM, AVI, MP3, FLAC, WAV, M4A, OGG... | Whatever Windows has codecs for |
| Documents | PDF (also locked), DOCX, PPTX, ODT, ODP, EPUB, HTML, Markdown | PDF exactly; the others as a reading view |
| Tables | CSV, TSV, XLSX, XLS, XLSB, ODS, SQLite | Sort, filter, copy |
| Text and code | Anything textual, any common encoding | Highlighting, find, wrap |
| Archives | ZIP, 7z, RAR, TAR, GZ, XZ, ZST, CAB, ISO | View an item, extract all |
| Other | TTF/OTF fonts, STL/OBJ models, EXE/DLL | Glyphs, 3D view, imports and exports |
| Everything else | | Hex, with search and a value inspector |

The type is decided by content first and name second. Any file can also be shown as text or hex.
The **...** menu can add HexaView to Explorer's "Open with" list; default apps are not changed.

## Safety

Programs and scripts are never started. Archive items cannot leave the chosen folder, and nothing is
overwritten. Documents cannot load anything from the network or run scripts.

## Known limits

- Word, PowerPoint and similar files show text, tables and pictures, not the original page layout.
- No find inside PDF and Office documents. Old DOC and PPT files open as hex.
- Text beyond 64 MB and tables beyond 500,000 rows are cut, with a notice. Hex has no limit.
- No color management. Password-protected archives cannot be opened.

## Code

| File | Contents |
| --- | --- |
| `doc.rs` | Detects the type and loads the file, on a background thread |
| `office.rs`, `archive.rs`, `mesh.rs` | Documents, archives, 3D models |
| `win.rs`, `media.rs` | Windows: thumbnails, codecs, PDF, registry; sound and video |
| `app.rs`, `views.rs`, `text.rs`, `theme.rs` | The window and one view per kind of content |

`cargo test` runs the unit tests and drives the real interface off-screen; pictures of every view
are left in `target/tmp/shots`. Settings live in `%LOCALAPPDATA%\HexaView`.
