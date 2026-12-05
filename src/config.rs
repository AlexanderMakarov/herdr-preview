//! User settings from `$HERDR_PLUGIN_CONFIG_DIR/config.toml`.
//!
//! Read fresh on every invocation (each `prefix+/` spawns a new process), so
//! edits apply on the next open. A missing file or key means defaults.

use std::io;
use std::path::PathBuf;
use std::process::Command;

/// Key scheme for the browse overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BrowseKeys {
    /// Typed characters jump the highlight to a matching name.
    #[default]
    Jump,
    /// `j`/`k`/`h`/`l` move, `q` quits.
    Vim,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Config {
    pub browse_keys: BrowseKeys,
    /// Raw `hint_lines` value; the hint scan clamps it.
    pub hint_lines: Option<i64>,
}

/// Parse `config.toml` text. The second item is a short notice for the
/// browse footer when the file or `browse_keys` is invalid.
pub fn parse_config(text: &str) -> (Config, Option<String>) {
    let table = match toml::from_str::<toml::Table>(text) {
        Ok(table) => table,
        Err(_) => {
            return (
                Config::default(),
                Some("config: invalid config.toml, using jump".into()),
            )
        }
    };

    let mut config = Config::default();
    let mut notice = None;
    match table.get("browse_keys") {
        None => {}
        Some(toml::Value::String(value)) => match value.as_str() {
            "jump" => config.browse_keys = BrowseKeys::Jump,
            "vim" => config.browse_keys = BrowseKeys::Vim,
            other => {
                notice = Some(format!(
                    "config: unknown browse_keys \"{other}\", using jump"
                ))
            }
        },
        Some(_) => notice = Some("config: browse_keys must be a string, using jump".into()),
    }
    config.hint_lines = table.get("hint_lines").and_then(toml::Value::as_integer);
    (config, notice)
}

/// Load and parse the plugin's `config.toml`. Unreadable location or a
/// missing file yields defaults without a notice.
pub fn load_config() -> (Config, Option<String>) {
    let Some(dir) = config_dir() else {
        return (Config::default(), None);
    };
    match std::fs::read_to_string(dir.join("config.toml")) {
        Ok(text) => parse_config(&text),
        Err(err) if err.kind() == io::ErrorKind::NotFound => (Config::default(), None),
        Err(_) => (
            Config::default(),
            Some("config: cannot read config.toml, using jump".into()),
        ),
    }
}

fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("HERDR_PLUGIN_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let herdr = std::env::var_os("HERDR_BIN_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("herdr"));
    let output = Command::new(herdr)
        .args(["plugin", "config-dir", "herdr-preview"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let dir = String::from_utf8(output.stdout).ok()?;
    let dir = PathBuf::from(dir.trim());
    // Config is trusted input; never resolve it relative to the cwd.
    dir.is_absolute().then_some(dir)
}
