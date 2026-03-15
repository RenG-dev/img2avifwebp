# img2avifwebp

A simple GUI tool for converting images to **WebP** or **AVIF**.  
Just **drag and drop** image files or folders onto the window to convert them.

Implemented in Rust using egui/eframe.

日本語版README → [README.ja.md](README.ja.md)

---

## Features

- **Drag & drop** image files or folders
- Convert images to **WebP / AVIF**
- **Parallel encoding** using Rayon
- **Preserves directory structure** when converting folders
- Optional **always-on-top window**
- **Language switch (English / Japanese)**

---

## Download

Prebuilt binaries are available on the **Releases page**.

Extract the downloaded ZIP archive and run `img2avifwebp.exe`.  
The `lang` folder must remain in the same directory as the executable.

---

## Platform Support

Currently **tested on Windows only**.  
macOS and Linux builds are not provided.

---

## Supported Input Formats

Recommended input formats: **jpg / jpeg / png**  
Other formats may work depending on the capabilities of the bundled encoders.

---

## Usage

1. Launch the application  
2. Select output formats (**WebP / AVIF**)  
3. Drag and drop images or folders onto the window

Encoding progress is shown in the status bar.

---

## Bundled Encoders

This application includes third-party encoders that are redistributed under their respective licenses.

- **cwebp** (WebP encoder)
- **avifenc** (AVIF encoder)

Project pages:

- https://developers.google.com/speed/webp
- https://github.com/AOMediaCodec/libavif

---

## Configuration

Language preference is stored in the following location.

| OS | Location |
|---|---|
| Windows | `%APPDATA%/img2avifwebp` |
| macOS | `~/Library/Application Support/img2avifwebp` |
| Linux | `$XDG_CONFIG_HOME/img2avifwebp` or `~/.config/img2avifwebp` |

---

## License

MIT License
