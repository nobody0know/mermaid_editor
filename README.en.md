# Mermaid Editor

[简体中文](README.md) · **English**

Mermaid Editor is a desktop app written in Rust. Open Mermaid blocks in Markdown, edit diagrams on a canvas, or work directly with the Mermaid source. The app uses egui/eframe and a Rust renderer and runs offline.

## Screenshots

These screenshots show the English interface with the Library reservations demo. See the [Chinese README](README.md) for screenshots of the Simplified Chinese interface.

### Flowchart

![The flowchart canvas with Copy available? selected and its label and shape controls visible on the right](assets/screenshots/en/flowchart.png)

### Sequence diagram

![A sequence diagram with Reader, Reservation service, and Catalog, with the selected branch condition open for editing](assets/screenshots/en/sequence.png)

### State diagram

![A book availability state diagram with the Reserve copy transition selected for label editing](assets/screenshots/en/state.png)

### Settings

![The Settings dialog showing language, theme, flowchart routing, element spacing, and companion layout file options](assets/screenshots/en/settings.png)

## Getting started

Use Rust 1.91 or later. On Linux, the app needs an X11 or Wayland desktop, an OpenGL driver, and `xdg-desktop-portal` for file dialogs. Previews and image exports prefer system fonts. The bundled font covers common Latin characters. Install a Chinese font on your system to display Chinese labels.

```sh
cargo run --locked
```

You can also open a document at startup.

```sh
cargo run --locked -- path/to/document.md
```

Build the release executable with `cargo build --release --locked`. It appears at `target/release/mermaid-editor`, with an `.exe` extension on Windows.

The app saves settings in `mermaid-editor.conf` alongside the executable. The executable’s directory must be writable. If the file is missing, the app reads any settings from the previous per-user location and writes them to the new location the next time you apply a settings change.

On Linux, you can install the included desktop launcher and icon for the current user. The desktop session’s `PATH` must include `~/.local/bin`.

```sh
install -Dm755 target/release/mermaid-editor "$HOME/.local/bin/mermaid-editor"
install -Dm644 assets/mermaid-editor.png "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps/mermaid-editor.png"
install -Dm644 assets/mermaid-editor.desktop "${XDG_DATA_HOME:-$HOME/.local/share}/applications/mermaid-editor.desktop"
```

## Portable Windows build

Extract the ZIP to a writable directory and run `mermaid-editor.exe`. You can also drop a Markdown file onto the app window. The portable build targets Windows 10 and 11 on x64 and requires an OpenGL driver.

To cross-compile from Linux, install the x64 MinGW-w64 compiler and binutils, including `windres` and `ar`.

```sh
rustup target add x86_64-pc-windows-gnu
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  cargo build --release --locked --target x86_64-pc-windows-gnu
```

The executable is at `target/x86_64-pc-windows-gnu/release/mermaid-editor.exe`.

## GitHub Actions packages

Pushes to `main`, pull requests targeting `main`, tags starting with `v` or `V`, published GitHub Releases, and manual runs of **Build packages** build Linux and Windows x64 release binaries. Download `mermaid-editor-linux-x64.tar.gz` or `mermaid-editor-windows-x64.zip` from the run’s **Artifacts** section. Each build job lists the SHA-256 checksum in its summary. The Linux package is built on Ubuntu 24.04 and includes the launcher and icon. [Build history](https://github.com/nobody0know/mermaid_editor/actions/workflows/build.yml)

Publishing a Release also attaches both packages to its **Assets** section. To fill in missing assets for an existing Release, run **Build packages** manually from `main` and enter its tag in `release_tag`. The workflow builds from that tag and uploads the missing files. [Releases](https://github.com/nobody0know/mermaid_editor/releases)

## Editing and exporting

1. Click **Open…** or drop a UTF-8 Markdown file onto the window. The sidebar lists Mermaid blocks and their line numbers. Launching the app without a document opens the built-in example.
2. In **Canvas**, drag nodes, double-click the background to add a node, drag the background to pan, and scroll to zoom. Right-click a node to add and connect a next or previous node, connect to an existing node, or delete the current node. Select a node to edit its label or shape, or select a connection to edit its label or line style or to delete it. **Auto layout** arranges nodes in the current direction.
3. Use **Source** to edit the current Mermaid block and **Preview** to see the render. **Undo** and **Redo** apply to the current diagram.
4. Click **Save Markdown** to write changes to the original file, or **Save as…** to save a copy. The app preserves the surrounding Markdown and untouched blocks. The **Export** menu can save the active diagram as `.mmd`, `.svg`, or `.png` and copy its Mermaid source to the clipboard.

In **Settings**, choose English or Simplified Chinese, a Light, Dark, or Blueprint theme, and Compact, Comfortable, or Spacious element spacing. Changes take effect when you click **Apply** and persist across restarts. The theme applies to the app, canvas, preview, and image exports. Explicit node colors in Mermaid still apply. Spacing updates the automatic flowchart layout and keeps manually pinned coordinates. Diagram text comes from the Markdown source.

The flowchart canvas supports common `flowchart` and `graph` syntax, including directions, nine node shapes, standard line styles, edge labels, and chained links. Use `<br/>` for line breaks in imported labels. Annotations styled with `classDef` and applied with `:::className` support hexadecimal colors, border widths, and dashed borders. Canvas edits preserve single-line `init` directives in the source. The canvas uses the app’s layout.

For complex flowcharts, the router gives return links space away from the main flow and leaves room for links that span multiple levels and for their labels. Large diagrams open at the entry point. Click **Fit canvas** to view the full diagram.

Under **Settings → Flowchart routing**, choose **Smooth curves**, **Right-angle routes**, or **Straight lines**. The default favors a single smooth curve. All three modes prioritize clearing nodes and compare routes along both sides of the diagram to reduce crossings on long and return links. The canvas, preview, and SVG and PNG exports use the selected mode.

`stateDiagram`, `stateDiagram-v2`, and `sequenceDiagram` open directly in **Canvas**. Select an element, edit its label in the right panel, and click **Apply label**. In sequence diagrams, you can edit participants, messages, branch conditions, notes, and participant group titles. To add a conditional fragment, select its first message, click **Add condition…**, then choose the fragment type, its last message, and the condition text. To split an existing fragment, select the first message of the new branch and use **Add else before message…** or the corresponding `and` or `option` action. Click a fragment header to edit the first condition, or click the left end of a separator to add text to an unlabeled branch.

In state diagrams, dragging a state or an initial or final marker updates its arrows and labels as you move it. You can drag a transition label along its arrow and offset it slightly to either side. Select a manually positioned element and click **Reset position** to return it to automatic placement. Items inside composite states use automatic layout. Class diagrams and complex flowcharts with subgraphs can be edited in **Source**. Preview and export depend on renderer support.

On the state diagram canvas, select a state and click **Delete state** or press Delete or Backspace to remove the state and its transitions. **Undo** restores them in one step.

By default, dragged positions are stored in Mermaid comments. Enable **Settings → Save positions in a companion file** to store manual positions for `example.md` in `example.md.mermaid-layout` in the same directory. Changes to nodes, links, labels, and conditions still go into the Markdown file. Moving elements alone updates only the layout file. Existing position comments move to the companion file on the next save. Disable the option and save again to return to inline storage. Reopening the Markdown loads the companion file automatically, and **Save as…** saves a separate layout for the new document. Include the companion file when moving or sharing a document if you want to preserve the layout. After an external source edit, positions are restored for Mermaid blocks that still match. SVG and PNG exports use canvas coordinates. Other Mermaid renderers apply their own layout to `.mmd` and Markdown files.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| Ctrl/⌘+O | Open Markdown |
| Ctrl/⌘+S | Save Markdown |
| Ctrl/⌘+Shift+S | Save as |
| Ctrl/⌘+Z | Undo |
| Ctrl/⌘+Shift+Z | Redo |
| N | Add a node on the canvas |
| Delete / Backspace | Delete the selected flowchart node or connection, or the selected state |
| Esc | Clear the selection or cancel a connection |

Interaction reference [Mermaid Visual Editor](https://github.com/saketkattu/mermaid-visual-editor).
