use crate::error::{DashError, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OutputFormat {
    #[default]
    Table,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BackendKind {
    /// DoorDash Consumer Web GraphQL API (`www.doordash.com/graphql`)
    #[default]
    WebGraphql,
    /// Official DoorDash Consumer MCP Gateway (`openapi.doordash.com/mcp/consumer`)
    Mcp,
    /// Explicit local mock transport for testing & offline UI evaluation
    Mock,
}

impl std::fmt::Display for BackendKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WebGraphql => write!(f, "web-graphql"),
            Self::Mcp => write!(f, "mcp"),
            Self::Mock => write!(f, "mock"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub default_output: OutputFormat,
    pub use_tui: bool,
    pub backend: BackendKind,
    pub currency: String,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            default_output: OutputFormat::Table,
            use_tui: false,
            backend: BackendKind::WebGraphql,
            currency: "USD".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LocationConfig {
    pub default_address_id: String,
    pub default_latitude: Option<f64>,
    pub default_longitude: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    pub timeout_seconds: u64,
    pub retry_attempts: u32,
    pub web_base_url: String,
    pub identity_base_url: String,
    pub token_base_url: String,
    pub mcp_base_url: String,
    pub user_agent: String,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            timeout_seconds: 30,
            retry_attempts: 3,
            web_base_url: "https://www.doordash.com".to_string(),
            identity_base_url: "https://identity.doordash.com".to_string(),
            token_base_url: "https://unified-gateway.doordash.com".to_string(),
            mcp_base_url: "https://openapi.doordash.com".to_string(),
            user_agent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackingConfig {
    pub poll_interval_seconds: u64,
    pub max_poll_interval_seconds: u64,
}

impl Default for TrackingConfig {
    fn default() -> Self {
        Self {
            poll_interval_seconds: 30,
            max_poll_interval_seconds: 120,
        }
    }
}

/// Non-secret user configuration. Credentials, cookies, and tokens are NEVER stored here.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub location: LocationConfig,
    pub network: NetworkConfig,
    pub tracking: TrackingConfig,
}

impl AppConfig {
    pub fn default_config_path() -> Result<PathBuf> {
        if let Ok(p) = std::env::var("DASHCTL_CONFIG") {
            if !p.trim().is_empty() {
                return Ok(PathBuf::from(p));
            }
        }
        let dirs = ProjectDirs::from("org", "dashctl", "dashctl")
            .ok_or_else(|| DashError::Config("Could not determine XDG config directory".into()))?;
        Ok(dirs.config_dir().join("config.toml"))
    }

    pub fn default_data_dir() -> Result<PathBuf> {
        if let Ok(p) = std::env::var("DASHCTL_DATA_DIR") {
            if !p.trim().is_empty() {
                return Ok(PathBuf::from(p));
            }
        }
        let dirs = ProjectDirs::from("org", "dashctl", "dashctl")
            .ok_or_else(|| DashError::Config("Could not determine XDG data directory".into()))?;
        Ok(dirs.data_local_dir().to_path_buf())
    }

    pub fn load(path_override: Option<&Path>) -> Result<(Self, PathBuf)> {
        let path = match path_override {
            Some(p) => p.to_path_buf(),
            None => Self::default_config_path()?,
        };

        let mut cfg = if path.exists() {
            let raw = fs::read_to_string(&path).map_err(|e| {
                DashError::Config(format!("Failed to read {}: {e}", path.display()))
            })?;
            toml::from_str::<AppConfig>(&raw).map_err(|e| {
                DashError::Config(format!("Invalid TOML in {}: {e}", path.display()))
            })?
        } else {
            AppConfig::default()
        };

        // Allow explicit environment override for testing or scripted usage
        if let Ok(backend) = std::env::var("DASHCTL_BACKEND") {
            match backend.trim().to_ascii_lowercase().as_str() {
                "web-graphql" | "graphql" => cfg.general.backend = BackendKind::WebGraphql,
                "mcp" => cfg.general.backend = BackendKind::Mcp,
                "mock" => cfg.general.backend = BackendKind::Mock,
                other => {
                    return Err(DashError::Config(format!(
                        "Invalid DASHCTL_BACKEND value `{other}` (expected web-graphql, mcp, or mock)"
                    )));
                }
            }
        }

        cfg.validate()?;
        Ok((cfg, path))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| DashError::Config(format!("Failed to create config dir: {e}")))?;
        }
        let serialized = toml::to_string_pretty(self)
            .map_err(|e| DashError::Config(format!("Failed to serialize config: {e}")))?;
        fs::write(path, serialized)
            .map_err(|e| DashError::Config(format!("Failed to write {}: {e}", path.display())))?;
        restrict_file_permissions(path)?;
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        if self.network.timeout_seconds == 0 || self.network.timeout_seconds > 300 {
            return Err(DashError::Config(
                "network.timeout_seconds must be between 1 and 300".into(),
            ));
        }
        if self.network.retry_attempts > 10 {
            return Err(DashError::Config(
                "network.retry_attempts must be at most 10".into(),
            ));
        }
        if self.tracking.poll_interval_seconds < 5 {
            return Err(DashError::Config(
                "tracking.poll_interval_seconds must be at least 5 seconds to avoid aggressive polling".into(),
            ));
        }
        if self.tracking.max_poll_interval_seconds < self.tracking.poll_interval_seconds {
            return Err(DashError::Config(
                "tracking.max_poll_interval_seconds must be >= poll_interval_seconds".into(),
            ));
        }

        for (name, url_str) in [
            ("network.web_base_url", &self.network.web_base_url),
            ("network.identity_base_url", &self.network.identity_base_url),
            ("network.token_base_url", &self.network.token_base_url),
            ("network.mcp_base_url", &self.network.mcp_base_url),
        ] {
            validate_endpoint_url(name, url_str)?;
        }

        if let Some(lat) = self.location.default_latitude {
            if !(-90.0..=90.0).contains(&lat) {
                return Err(DashError::Config(
                    "location.default_latitude must be between -90 and 90".into(),
                ));
            }
        }
        if let Some(lng) = self.location.default_longitude {
            if !(-180.0..=180.0).contains(&lng) {
                return Err(DashError::Config(
                    "location.default_longitude must be between -180 and 180".into(),
                ));
            }
        }

        Ok(())
    }
}

fn validate_endpoint_url(field: &str, raw: &str) -> Result<()> {
    let parsed = Url::parse(raw)
        .map_err(|e| DashError::Config(format!("{field} is not a valid URL: {e}")))?;
    let host = parsed.host_str().unwrap_or("");
    let is_loopback = matches!(host, "127.0.0.1" | "localhost" | "::1");
    if parsed.scheme() != "https" && !is_loopback {
        return Err(DashError::Config(format!(
            "{field} must use https:// (http:// is only permitted for loopback test servers)"
        )));
    }
    Ok(())
}

pub fn restrict_file_permissions(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o600);
        fs::set_permissions(path, perms).map_err(|e| {
            DashError::Storage(format!(
                "Failed to set 0600 permissions on {}: {e}",
                path.display()
            ))
        })?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

pub fn restrict_dir_permissions(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o700);
        fs::set_permissions(path, perms).map_err(|e| {
            DashError::Storage(format!(
                "Failed to set 0700 permissions on {}: {e}",
                path.display()
            ))
        })?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}
