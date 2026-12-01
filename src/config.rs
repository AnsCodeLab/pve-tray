use std::path::PathBuf;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Config {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    /// `user@realm!tokenname`
    pub token_id: String,
    pub token_secret: String,
    #[serde(default = "default_interval")]
    pub interval_secs: u64,
    /// Percent at which a bar turns amber.
    #[serde(default = "default_warn")]
    pub warn: f64,
}

fn default_port() -> u16 {
    8006
}
fn default_interval() -> u64 {
    10
}
fn default_warn() -> f64 {
    80.0
}

impl Config {
    pub fn path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("pve-tray").join("config.toml")
    }

    pub fn load() -> Result<Self, String> {
        let path = Self::path();
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| format!("invalid {}: {e}", path.display()))
    }

    pub fn web_url(&self) -> String {
        format!("https://{}:{}/", self.host, self.port)
    }
}
