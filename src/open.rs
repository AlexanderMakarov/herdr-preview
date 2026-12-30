use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenBackend {
    FileViewer,
    Less,
}

pub fn detect_file_viewer(herdr_bin: &Path) -> bool {
    let output = match Command::new(herdr_bin).args(["plugin", "list"]).output() {
        Ok(output) => output,
        Err(_) => return false,
    };

    if !output.status.success() {
        return false;
    }

    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().any(plugin_list_line_is_file_viewer)
}

fn plugin_list_line_is_file_viewer(line: &str) -> bool {
    let trimmed = line.trim_start();
    // Plain `herdr plugin list` lines look like:
    //   - herdr-file-viewer (herdr-file-viewer) enabled
    let body = trimmed
        .strip_prefix('-')
        .map(str::trim_start)
        .unwrap_or(trimmed);
    body.split_whitespace()
        .next()
        .is_some_and(|name| name == "herdr-file-viewer")
}

fn resolve_herdr_bin() -> PathBuf {
    std::env::var_os("HERDR_BIN_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("herdr"))
}

fn browser_opener() -> &'static str {
    if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    }
}

fn less_available() -> bool {
    Command::new("less")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

pub fn open_url(url: &str) -> io::Result<()> {
    let status = Command::new(browser_opener())
        .arg(url)
        .status()
        .map_err(|err| {
            if err.kind() == io::ErrorKind::NotFound {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{} not found on PATH", browser_opener()),
                )
            } else {
                err
            }
        })?;

    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{} exited with {}",
            browser_opener(),
            status
        )))
    }
}

/// Split `path`, `path:N`, or `path:A-B` into (path, optional `:suffix`).
fn split_open_spec(open_spec: &str) -> (&str, &str) {
    if let Some((path, suffix)) = open_spec.rsplit_once(':') {
        let ok = if let Some((a, b)) = suffix.split_once('-') {
            !a.is_empty()
                && !b.is_empty()
                && a.chars().all(|c| c.is_ascii_digit())
                && b.chars().all(|c| c.is_ascii_digit())
        } else {
            !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit())
        };
        if ok {
            return (path, &open_spec[path.len()..]);
        }
    }
    (open_spec, "")
}

fn file_viewer_plugin_root(herdr_bin: &Path) -> io::Result<PathBuf> {
    let output = Command::new(herdr_bin)
        .args(["plugin", "list", "--json"])
        .output()
        .map_err(|err| {
            if err.kind() == io::ErrorKind::NotFound {
                io::Error::new(io::ErrorKind::NotFound, "herdr not found on PATH")
            } else {
                err
            }
        })?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "herdr plugin list --json exited with {}",
            output.status
        )));
    }
    let value: Value = serde_json::from_slice(&output.stdout)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let plugins = value
        .pointer("/result/plugins")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "herdr plugin list --json missing result.plugins",
            )
        })?;
    for plugin in plugins {
        let id = plugin
            .get("plugin_id")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if id == "herdr-file-viewer" {
            if let Some(root) = plugin.get("plugin_root").and_then(|v| v.as_str()) {
                if !root.is_empty() {
                    return Ok(PathBuf::from(root));
                }
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "herdr-file-viewer plugin_root not found",
    ))
}

/// Viewer binary paths under the plugin root, newest name first. FV 2.0.0 renamed
/// the binary to `file-viewer`; the plugin id and `HERDR_FILE_VIEWER_*` env vars
/// still work in both major versions.
const FILE_VIEWER_BINS: [&str; 2] = [
    "target/release/file-viewer",
    "target/release/herdr-file-viewer",
];

fn file_viewer_bin(herdr_bin: &Path) -> io::Result<PathBuf> {
    file_viewer_bin_in(&file_viewer_plugin_root(herdr_bin)?)
}

fn file_viewer_bin_in(plugin_root: &Path) -> io::Result<PathBuf> {
    FILE_VIEWER_BINS
        .iter()
        .map(|rel| plugin_root.join(rel))
        .find(|bin| bin.is_file())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "file-viewer binary missing in {} (looked for {})",
                    plugin_root.display(),
                    FILE_VIEWER_BINS.join(", ")
                ),
            )
        })
}

/// herdr-managed config dir for herdr-file-viewer (`editor`, renderers, …).
///
/// `plugin pane open` injects `HERDR_PLUGIN_CONFIG_DIR` itself. The out-of-tree
/// path uses `tab create` + `pane run` on the raw binary, which does not — so
/// we must pass it or FV falls back to `~/.config/herdr-file-viewer/` and
/// misses the real config (e.g. `editor = "xed"` → "no editor configured").
fn file_viewer_config_dir(herdr_bin: &Path) -> Option<PathBuf> {
    let output = Command::new(herdr_bin)
        .args(["plugin", "config-dir", "herdr-file-viewer"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(PathBuf::from(text))
    }
}

fn parse_tab_create_pane_id(stdout: &[u8]) -> io::Result<String> {
    let value: Value = serde_json::from_slice(stdout)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    value
        .pointer("/result/root_pane/pane_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "tab create response missing result.root_pane.pane_id",
            )
        })
}

fn focus_pane(herdr_bin: &Path, pane_id: &str) -> io::Result<()> {
    // Herdr has no focus-by-id; FV's launcher uses zoom --on/--off to focus
    // without leaving the pane maximized.
    for arg in ["--on", "--off"] {
        let status = Command::new(herdr_bin)
            .args(["pane", "zoom", pane_id, arg])
            .status()
            .map_err(|err| {
                if err.kind() == io::ErrorKind::NotFound {
                    io::Error::new(io::ErrorKind::NotFound, "herdr not found on PATH")
                } else {
                    err
                }
            })?;
        if !status.success() {
            return Err(io::Error::other(format!(
                "herdr pane zoom {pane_id} {arg} exited with {status}"
            )));
        }
    }
    Ok(())
}

/// `(viewer start dir, absolute OPEN spec)` for `open_spec` resolved against `cwd`.
///
/// The start dir is the file's own directory. FV widens it to that directory's
/// git toplevel (else keeps it) and accepts an absolute OPEN under that root,
/// so we never guess FV's root — and never depend on the origin pane's cwd,
/// which for agent panes can be an MCP child's directory (`foreground_cwd`).
fn open_target_for_cwd(open_spec: &str, cwd: &Path) -> (PathBuf, String) {
    let (path_part, suffix) = split_open_spec(open_spec);
    let candidate = if Path::new(path_part).is_absolute() {
        PathBuf::from(path_part)
    } else {
        cwd.join(path_part)
    };
    let abs = candidate.canonicalize().unwrap_or(candidate);
    let start = if abs.is_dir() {
        abs.clone()
    } else {
        abs.parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| abs.clone())
    };
    (start, format!("{}{suffix}", abs.display()))
}

/// Open a path in herdr-file-viewer.
///
/// With an origin pane: `pane split <origin> --direction right --cwd <file dir>`,
/// then `pane run <new> exec <abs-viewer-bin>` and focus the new pane. Works for
/// files anywhere — FV roots at the file's own tree, not the origin pane's.
///
/// Without one: `tab create --cwd <file dir>` + `pane run <abs-viewer-bin>`.
///
/// Both pass `HERDR_FILE_VIEWER_ROOT` (FV's explicit-root override, beats any
/// inherited launch context) and an absolute `HERDR_FILE_VIEWER_OPEN`, and run
/// the absolute binary: `plugin pane open` roots FV from the plugin launch
/// context, which from the hint overlay can be the FV plugin package (issue #1).
pub fn open_file_viewer(
    open_spec: &str,
    cwd: &Path,
    origin_pane_id: Option<&str>,
) -> io::Result<()> {
    let herdr_bin = resolve_herdr_bin();
    let (start, open_target) = open_target_for_cwd(open_spec, cwd);
    let mut envs = vec![
        format!("HERDR_FILE_VIEWER_ROOT={}", start.display()),
        format!("HERDR_FILE_VIEWER_OPEN={open_target}"),
    ];
    if let Some(dir) = file_viewer_config_dir(&herdr_bin) {
        envs.push(format!("HERDR_PLUGIN_CONFIG_DIR={}", dir.display()));
    }

    match origin_pane_id.filter(|id| !id.is_empty()) {
        Some(origin) => open_file_viewer_via_split(&herdr_bin, origin, &start, &envs),
        None => open_file_viewer_via_tab(&herdr_bin, &start, &envs),
    }
}

fn push_envs(cmd: &mut Command, envs: &[String]) {
    for env in envs {
        cmd.args(["--env", env]);
    }
}

fn herdr_not_found(err: io::Error) -> io::Error {
    if err.kind() == io::ErrorKind::NotFound {
        io::Error::new(io::ErrorKind::NotFound, "herdr not found on PATH")
    } else {
        err
    }
}

fn open_file_viewer_via_split(
    herdr_bin: &Path,
    origin: &str,
    start: &Path,
    envs: &[String],
) -> io::Result<()> {
    let viewer = file_viewer_bin(herdr_bin)?;
    let mut cmd = Command::new(herdr_bin);
    cmd.args([
        "pane",
        "split",
        origin,
        "--direction",
        "right",
        "--cwd",
        &start.to_string_lossy(),
    ]);
    push_envs(&mut cmd, envs);
    let split = cmd.output().map_err(herdr_not_found)?;
    if !split.status.success() {
        return Err(io::Error::other(format!(
            "herdr pane split exited with {}",
            split.status
        )));
    }
    let pane_id = parse_pane_split_pane_id(&split.stdout)?;

    // `exec` replaces the split's shell, so the pane closes when FV quits
    // (matching a plugin pane) instead of leaving an idle shell behind.
    let status = Command::new(herdr_bin)
        .args(["pane", "run", &pane_id, "exec"])
        .arg(&viewer)
        .status()
        .map_err(herdr_not_found)?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "herdr pane run exited with {status}"
        )));
    }

    focus_pane(herdr_bin, &pane_id)
}

fn parse_pane_split_pane_id(stdout: &[u8]) -> io::Result<String> {
    let value: Value = serde_json::from_slice(stdout)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    value
        .pointer("/result/pane/pane_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "pane split response missing result.pane.pane_id",
            )
        })
}

fn open_file_viewer_via_tab(herdr_bin: &Path, start: &Path, envs: &[String]) -> io::Result<()> {
    let viewer = file_viewer_bin(herdr_bin)?;
    let mut cmd = Command::new(herdr_bin);
    cmd.args([
        "tab",
        "create",
        "--cwd",
        &start.to_string_lossy(),
        "--focus",
    ]);
    push_envs(&mut cmd, envs);
    let create = cmd.output().map_err(herdr_not_found)?;
    if !create.status.success() {
        return Err(io::Error::other(format!(
            "herdr tab create exited with {}",
            create.status
        )));
    }
    let pane_id = parse_tab_create_pane_id(&create.stdout)?;

    let status = Command::new(herdr_bin)
        .args(["pane", "run", &pane_id])
        .arg(&viewer)
        .status()
        .map_err(herdr_not_found)?;

    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "herdr pane run exited with {status}"
        )))
    }
}

pub fn open_less(path: &Path, line: Option<u32>, herdr_bin: &Path) -> io::Result<()> {
    if path.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "less cannot open a directory",
        ));
    }

    if !less_available() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "less not found on PATH",
        ));
    }

    let file_env = format!("HERDR_PREVIEW_LESS_FILE={}", path.display());
    let mut cmd = Command::new(herdr_bin);
    cmd.args([
        "plugin",
        "pane",
        "open",
        "--plugin",
        "herdr-preview",
        "--entrypoint",
        "less",
        "--placement",
        "overlay",
        "--focus",
        "--env",
        &file_env,
    ]);

    if let Some(line) = line {
        let line_env = format!("HERDR_PREVIEW_LESS_LINE={line}");
        cmd.args(["--env", &line_env]);
    }

    let status = cmd.status().map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            io::Error::new(io::ErrorKind::NotFound, "herdr not found on PATH")
        } else {
            err
        }
    })?;

    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "herdr plugin pane open exited with {status}"
        )))
    }
}

pub fn open_browse(
    start: &Path,
    origin_pane_id: Option<&str>,
    origin_cwd: &Path,
) -> io::Result<()> {
    let herdr_bin = resolve_herdr_bin();
    let start_env = format!("HERDR_PREVIEW_BROWSE_START={}", start.display());
    let cwd_env = format!("HERDR_PREVIEW_BROWSE_CWD={}", origin_cwd.display());

    let mut cmd = Command::new(&herdr_bin);
    cmd.args([
        "plugin",
        "pane",
        "open",
        "--plugin",
        "herdr-preview",
        "--entrypoint",
        "browse",
        "--placement",
        "overlay",
        "--focus",
        "--env",
        &start_env,
        "--env",
        &cwd_env,
    ]);

    if let Some(origin) = origin_pane_id.filter(|id| !id.is_empty()) {
        let origin_env = format!("HERDR_PREVIEW_BROWSE_ORIGIN={origin}");
        cmd.args(["--env", &origin_env]);
    }

    let status = cmd.status().map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            io::Error::new(io::ErrorKind::NotFound, "herdr not found on PATH")
        } else {
            err
        }
    })?;

    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "herdr plugin pane open exited with {status}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::{file_viewer_bin_in, plugin_list_line_is_file_viewer, split_open_spec};
    use std::fs;
    use std::io;
    use std::path::PathBuf;

    fn plugin_root_with_bins(name: &str, bins: &[&str]) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "herdr-preview-fv-bin-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let release = root.join("target/release");
        fs::create_dir_all(&release).unwrap();
        for bin in bins {
            fs::write(release.join(bin), "").unwrap();
        }
        root
    }

    #[test]
    fn viewer_bin_found_under_v2_name() {
        let root = plugin_root_with_bins("v2", &["file-viewer"]);
        assert_eq!(
            file_viewer_bin_in(&root).unwrap(),
            root.join("target/release/file-viewer")
        );
    }

    #[test]
    fn viewer_bin_found_under_v1_name() {
        let root = plugin_root_with_bins("v1", &["herdr-file-viewer"]);
        assert_eq!(
            file_viewer_bin_in(&root).unwrap(),
            root.join("target/release/herdr-file-viewer")
        );
    }

    #[test]
    fn viewer_bin_prefers_v2_name_when_both_exist() {
        let root = plugin_root_with_bins("both", &["file-viewer", "herdr-file-viewer"]);
        assert_eq!(
            file_viewer_bin_in(&root).unwrap(),
            root.join("target/release/file-viewer")
        );
    }

    #[test]
    fn viewer_bin_missing_is_not_found() {
        let root = plugin_root_with_bins("none", &[]);
        let err = file_viewer_bin_in(&root).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn split_open_spec_keeps_line_and_range() {
        assert_eq!(split_open_spec("src/a.rs:42"), ("src/a.rs", ":42"));
        assert_eq!(split_open_spec("src/a.rs:10-20"), ("src/a.rs", ":10-20"));
        assert_eq!(split_open_spec("src/a.rs"), ("src/a.rs", ""));
        assert_eq!(split_open_spec("/tmp/x:note"), ("/tmp/x:note", ""));
    }

    #[test]
    fn plugin_list_detection_accepts_common_list_shapes() {
        assert!(plugin_list_line_is_file_viewer(
            "- herdr-file-viewer (herdr-file-viewer) enabled"
        ));
        assert!(plugin_list_line_is_file_viewer(
            "  - herdr-file-viewer (herdr-file-viewer) enabled"
        ));
        assert!(plugin_list_line_is_file_viewer(
            "- herdr-file-viewer (file-viewer) enabled [github:smarzban/file-viewer@v2.0.0]"
        ));
        assert!(!plugin_list_line_is_file_viewer(
            "- other-plugin (other) enabled"
        ));
        assert!(!plugin_list_line_is_file_viewer(
            "note: see herdr-file-viewer docs"
        ));
    }
}
