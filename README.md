# HexaView

One viewer for every kind of file on Windows, Linux and macOS, written in Rust. It never changes the files it opens.

    cargo build --release
    target/release/hexaview [file or folder]

The result is a single executable. Press F1 in the app for shortcuts.

| System | Packages | Made by |
| --- | --- | --- |
| Windows 10 and 11, x64 | `HexaView-<version>-windows-x64-setup.exe`, `HexaView-<version>-windows-x64.exe` | `.\build-installer.ps1` (needs Inno Setup) |
| Linux x64, glibc 2.35 or newer | `HexaView-linux-x64.deb`, `HexaView-linux-x64.tar.gz` | `sh package/linux.sh` (needs `libasound2-dev`) |
| macOS 11 or newer, Apple and Intel | `HexaView-macos.dmg` | `sh package/macos.sh` |
| Windows 10, 32-bit | `HexaView-<version>-windows-x86-setup.exe`, `HexaView-<version>-windows-x86.exe` | `.\build-installer.ps1 -x86` |
| Linux, 32-bit Intel and AMD | `HexaView-linux-x86.deb`, `.tar.gz` | `sh package/linux.sh x86` (its first lines say what it needs) |
| Linux, 32-bit ARMv7, such as a Raspberry Pi 2 or newer | `HexaView-linux-armv7.deb`, `.tar.gz` | `sh package/linux.sh armv7` |

GitHub builds and tests the Linux and macOS packages: Actions > build > Run workflow.

On Linux and macOS, **FFmpeg** plays video (`sudo apt install ffmpeg`, `brew install ffmpeg`). Without it,
MP3, FLAC, WAV, OGG, M4A and AIFF still play. On Linux, 7z, RAR and ISO need `libarchive-tools` (`bsdtar` on Fedora).
The macOS app is not notarized by Apple: the first time, allow it under System Settings > Privacy & Security.

## What it opens

| Kind | Formats | View |
| --- | --- | --- |
| Pictures | PNG, JPEG, GIF, WebP, BMP, TIFF, ICO, TGA, QOI, HDR, EXR, DDS, SVG, PSD | Zoom, rotate, swipe to the next one, animation, EXIF, save a copy |
| Pictures through the system | HEIC, AVIF, JPEG XL, camera RAW | Windows: codecs from the Microsoft Store. macOS: built in. Linux: FFmpeg; RAW shows the camera's own preview |
| Video and audio | MP4, MKV, MOV, WebM, AVI, MP3, FLAC, WAV, M4A, OGG... | Windows: whatever it has codecs for. Linux, macOS: FFmpeg |
| Documents | PDF (also locked), DOCX, PPTX, ODT, ODP, EPUB, HTML, Markdown | PDF exactly; the others as a reading view |
| Tables | CSV, TSV, XLSX, XLS, XLSB, ODS, SQLite | Sort, filter, copy |
| Text and code | Anything textual, any common encoding | Highlighting, find, wrap |
| Archives | ZIP, 7z, RAR, TAR, GZ, XZ, ZST, CAB, ISO | View an item, extract all |
| Other | TTF/OTF fonts, STL/OBJ models, EXE/DLL, ELF and Mach-O programs | Glyphs, 3D view, imports and exports |
| Everything else | | Hex, with search and a value inspector |

Find (Ctrl+F) works in text, tables and documents such as DOCX, PPTX and EPUB; matches there are shown in their plain text.
A PDF opens again at the page where you stopped; *Clear list* on the start page forgets that too.
Sound is shown as a wave; click it to go there.
F8 shows the pictures of a folder as a slideshow. The type is decided by content first and name second. Any file can also be shown as text or hex.
The **...** menu can add HexaView to the "Open with" list on Windows and Linux; on macOS it is there once installed. Default apps are not changed.

## In the browser

The same program, compiled to WebAssembly: <https://hexapro521.github.io/HexaView/>. It runs entirely in the page.
Files are read by the page itself and never uploaded, and the site's security policy forbids the page to talk to any
other server. It differs from the app in this:

- Sound is shown without its wave.
- Video, sound, HEIC, AVIF and JPEG XL: whatever the browser knows. RAW shows the camera's own preview.
- Archives: ZIP, TAR and GZ only. "Unpack all" unpacks into the page (1 GB at most); **...** > Download saves an item.
- Files above 1 GB cannot be opened, except video and sound. Work on large files stops the page for a moment.
- Highlighting only for text below 256 KB. No Chinese, Japanese or Korean letters in the interface font.
- SQLite databases without changes that are still in a separate `-wal` file.

To update the site (what the build needs is listed in the script):

    ..\release.ps1 HexaView -For web
    ..\release.ps1 HexaView -Site

## Graphics

Everything is drawn by the graphics card: Vulkan on Windows and Linux, Metal on macOS. If that does not
start, HexaView restarts itself with DirectX 12 and OpenGL allowed. F1 shows what is in use, and
In the browser it is WebGPU, or WebGL 2 where that is missing. `WGPU_BACKEND=dx12` (or `vulkan`, `metal`, `gl`) chooses by hand. 3D models above 14 million triangles are
drawn by the processor.

## Animations

Views fade in, pictures slide, and panels, zoom and pages move smoothly, each in about 0.2 seconds. When nothing moves,
nothing is drawn. **...** > Animations turns them off. Until that is used, HexaView follows the setting of Windows or,
in the browser, of the visitor's system; on Linux and macOS animations start switched on.

## 32-bit systems

A 32-bit program can use only 2 to 4 GB of memory, whatever the computer has. So this version shows pictures of up to
64 megapixels, workbooks with sheets of up to 128 MB unpacked, other files read whole of up to 256 MB, and the first
512 MB of anything else as hex. Video and music have no such limit. It draws with Vulkan or OpenGL, not DirectX 12.
On ARM, it uses Vulkan only with a real graphics chip.
The website also works in 32-bit browsers.

## Safety

Programs and scripts are never started. Archive items cannot leave the chosen folder, and nothing is
overwritten. Documents cannot load anything from the network or run scripts.

## Known limits

- Word, PowerPoint and similar files show text, tables and pictures, not the original page layout.
- No find inside PDF files. Old DOC and PPT files open as hex.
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
| `web.rs`, `media_web.rs`, `web/` | The same for the browser, its files, and the page |
| `fs.rs`, `task.rs` | Files and background work, which a browser does not have |
| `pdf.rs`, `raw.rs` | PDF pages and RAW previews everywhere but Windows |
| `gpu.rs` | Choice of graphics system, 3D models on the graphics card |
| `app.rs`, `views.rs`, `text.rs`, `theme.rs` | The window and one view per kind of content |

`cargo test` runs the unit tests and drives the real interface off-screen; pictures of every view
are left in `target/tmp/shots`. Settings live in `%LOCALAPPDATA%\HexaView`,
`~/.config/hexaview` or `~/Library/Application Support/HexaView`.

## Releases

`release.ps1` in the folder above this one makes the downloads of every Hexa app in the same way:

    ..\release.ps1 HexaView

They go to `Releases\HexaView\<version>` there, as `HexaView-<version>-<system>`, with their checksums.
The look (colours, fonts, the gradient, icons) is shared too: change it in `Shared\hexa-ui`, then run
`Shared\sync.ps1`, which updates the copy in `vendor/hexa-ui`.

## Phones

It works by touch on Android (the `.apk` of a release) and on iPhones and iPads (open the website and choose
**Share > Add to Home Screen**).

## Licence

HexaView is free and open source under the [BSD Zero Clause License](LICENSE): use it, change it, share it or sell it, for any
purpose. Naming the author is welcome, but not needed. Libraries and fonts by other people keep their own licences, which are
in [THIRD-PARTY.txt](THIRD-PARTY.txt); pass that file on with the app.
