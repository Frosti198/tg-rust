use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub api_id: i32,
    pub api_hash: String,
    pub session_path: PathBuf,
    pub media_cache_dir: PathBuf,
}

impl Config {
    pub fn load() -> Result<Self, String> {
        let home = env::var("HOME").map_err(|_| "HOME environment variable is not set".to_string())?;
        let home_path = PathBuf::from(&home);

        let config_base = env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| home_path.join(".config"));
        let data_dir = env::var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| home_path.join(".local/share"))
            .join("tg-gui");
        let cache_dir = env::var("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| home_path.join(".cache"))
            .join("tg-gui")
            .join("media");

        let (api_id, api_hash) = Self::resolve_credentials(&config_base, &home_path)?;

        Ok(Self {
            api_id,
            api_hash,
            session_path: data_dir.join("session.json"),
            media_cache_dir: cache_dir,
        })
    }

    fn resolve_credentials(config_base: &Path, home_path: &Path) -> Result<(i32, String), String> {
        // 1. Environment variables
        if let (Ok(id_str), Ok(hash)) = (env::var("TELEGRAM_API_ID"), env::var("TELEGRAM_API_HASH")) {
            let id_str = id_str.trim();
            let hash = hash.trim();
            if !id_str.is_empty() && !hash.is_empty() {
                let api_id = id_str
                    .parse::<i32>()
                    .map_err(|e| format!("Invalid TELEGRAM_API_ID env var: {e}"))?;
                return Ok((api_id, hash.to_string()));
            }
        }

        // 2. ~/.config/tg-gui/config.toml or ~/.config/tg-tui/config.toml
        for rel in ["tg-gui/config.toml", "tg-tui/config.toml"] {
            let path = config_base.join(rel);
            if let Ok(content) = fs::read_to_string(&path)
                && let Some(creds) = parse_kv_credentials(&content)
            {
                return Ok(creds);
            }
        }

        // 3. Read-only fallback to ~/tg_agy/.env
        let tg_agy_env = home_path.join("tg_agy/.env");
        if let Ok(content) = fs::read_to_string(&tg_agy_env)
            && let Some(creds) = parse_kv_credentials(&content)
        {
            return Ok(creds);
        }

        Err(format!(
            "Telegram API credentials not found.\n\
             Set TELEGRAM_API_ID and TELEGRAM_API_HASH in env or create {}/tg-gui/config.toml",
            config_base.display()
        ))
    }
}

pub fn parse_kv_credentials(content: &str) -> Option<(i32, String)> {
    let mut api_id: Option<i32> = None;
    let mut api_hash: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim().trim_matches('"').trim_matches('\'').trim();

        match key {
            "TELEGRAM_API_ID" | "TG_ID" | "api_id" => {
                if let Ok(parsed) = val.parse::<i32>() {
                    api_id = Some(parsed);
                }
            }
            "TELEGRAM_API_HASH" | "TG_HASH" | "api_hash" => {
                if !val.is_empty() {
                    api_hash = Some(val.to_string());
                }
            }
            _ => {}
        }
    }

    Some((api_id?, api_hash?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dotenv_and_toml() {
        assert_eq!(
            parse_kv_credentials("TELEGRAM_API_ID=12345\nTELEGRAM_API_HASH=abc123\n"),
            Some((12345, "abc123".to_string()))
        );
        assert_eq!(
            parse_kv_credentials("api_id = 54321\napi_hash = \"xyz789\"\n"),
            Some((54321, "xyz789".to_string()))
        );
    }
}
