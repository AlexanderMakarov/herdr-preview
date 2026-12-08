# herdr-preview

Opening a path that appears in a Herdr pane — plans, logs, error output — takes too many steps: copy the path, leave the flow, summon a viewer, find the file, jump to the line. **herdr-preview** is a Herdr plugin that cuts that to two keystrokes: `prefix+/`, then one letter over the path you want.

![herdr-preview: prefix+/ letter hints, then open in file-viewer](assets/herdr-preview-demo.gif)

## How to use

1. Install the plugin and bind `prefix+/` (see [Install](#install)).
2. Paths in the focused pane’s recent output (bounded tail, not the whole scrollback) get letter hints in the **Preview** overlay. If nothing openable is in that tail, you get a short notice. Relative paths resolve against the pane’s cwd (the agent’s own cwd in agent panes).
3. Press a letter to open the pick:
   - **File path** → [herdr-file-viewer](https://github.com/smarzban/herdr-file-viewer) when that plugin is installed (right split rooted at the file’s repo; `q` closes it).
   - **File path, no file-viewer** → **`less`** in an overlay above the current pane ([reduced mode](#preview-file-viewer-vs-less-fallback)).
   - **Directory path** → browse overlay listing that folder. Type part of a name to jump the highlight to it (names starting with the text first, then names containing it); `↑` `↓` step through the matches, Backspace edits, Esc clears the text and a second Esc closes browse. `←` goes to the parent folder, `→` enters a folder; `Enter` or click opens a file (file-viewer or `less`) or enters a subfolder. Prefer `j` `k` `h` `l` `q`? Set `browse_keys = "vim"` ([Configuration](#configuration)).

## Install

**Released install** (once version tags are published):

```sh
herdr plugin install github:AlexanderMakarov/herdr-preview@v0.2.0
```

**Local development** (`herdr plugin link` does not run the manifest `[[build]]` step — build first):

```sh
cargo build --release
herdr plugin link /path/to/herdr-preview
```

Confirm registration with `herdr plugin list`.

### Keybinding

Add to `~/.config/herdr/config.toml`:

```toml
[[keys.command]]
key = "prefix+/"
type = "plugin_action"
command = "herdr-preview.hint"
description = "hint-pick file paths on screen"
```

Reload with `herdr server reload-config`.

## Configuration

Optional settings live in `config.toml` inside the directory printed by `herdr plugin config-dir herdr-preview` (on Linux `~/.config/herdr/plugins/config/herdr-preview/`). Start from the commented example in the plugin folder:

```sh
cp /path/to/herdr-preview/config.example.toml "$(herdr plugin config-dir herdr-preview)/config.toml"
```

The file is read on every `prefix+/`, so edits apply on the next use — no reload needed. A missing file or key means the default.

| Key | Values | Default | What it does |
| --- | --- | --- | --- |
| `browse_keys` | `"jump"`, `"vim"` | `"jump"` | Browse overlay keys. `jump`: type to jump to a name. `vim`: `j`/`k` move, `h` parent, `l` enter, `q` closes. Arrows, `Enter`, Esc and the mouse work in both. |
| `hint_lines` | integer | `200` | How many trailing lines of the focused pane are scanned for paths; clamped to 50–1000. |

An invalid file or an unknown `browse_keys` value falls back to the default and shows a short notice in the browse footer.

## Preview: file-viewer vs `less` fallback

herdr-preview does not render file content itself. It routes picks to a peer opener:

| Peer | When | What you get |
| --- | --- | --- |
| **herdr-file-viewer** | Plugin installed and listed by `herdr plugin list` | Opens via `HERDR_FILE_VIEWER_OPEN` — rendered Markdown, syntax highlighting, git-aware tree, diff view, and the viewer's normal keys. |
| **`less` overlay** | File-viewer not installed | A `less` pane above your current app — **reduced functionality** by design. |

**Reduced `less` mode** (when file-viewer is absent):

- Plain paging only — no glow/bat rendering, no git tree, no diff view.
- Line jumps when the token includes `:N` or `:A-B`.
- Directories open the same browse overlay as when file-viewer is installed; choosing a file then uses `less`.
- `q` closes the overlay and returns to the pane underneath.

Install [herdr-file-viewer](https://github.com/smarzban/herdr-file-viewer) for the full preview experience; the `less` fallback exists so hint-pick still works without it.

## Platforms

Linux and macOS for MVP. Windows later.

## License

MIT.

---

## Credits

Hint-overlay UX inspiration: [dwarvesf/herdr-quicklook](https://github.com/dwarvesf/herdr-quicklook). This is a separate MIT project, not a fork.
