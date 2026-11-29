use std::process::ExitCode;
use thiserror::Error;

/// Exit codes used by `dashctl` for reliable shell scripting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DashExitCode {
    Success = 0,
    GeneralError = 1,
    UsageOrValidation = 2,
    AuthRequired = 3,
    NetworkOrRateLimit = 4,
    Conflict = 5,
    Unavailable = 6,
    OrderAmbiguous = 7,
    UserCancelled = 130,
}

impl From<DashExitCode> for ExitCode {
    fn from(code: DashExitCode) -> Self {
        ExitCode::from(code as u8)
    }
}

/// Application error type with sanitized, human-readable messages.
#[derive(Debug, Error)]
pub enum DashError {
    #[error("Not authenticated.\n\nRun:\n    dashctl auth login")]
    NotAuthenticated,

    #[error("Your session has expired.\n\nRun:\n    dashctl auth login")]
    SessionExpired,

    #[error("DoorDash account is not enrolled in the Consumer MCP private beta.\n\nSwitch to the web-graphql backend or request access on the DoorDash waitlist.")]
    McpPrivateBetaGated,

    #[error("Blocked by Cloudflare bot protection (HTTP {status}).\n\nDoorDash's web GraphQL API requires browser-matched TLS/cookies.\nProvide fresh browser cookies via `dashctl auth login --method cookies` or use the `mcp` backend if enrolled.")]
    CloudflareBlocked { status: u16 },

    #[error("DoorDash is rate-limiting requests.{retry_hint}")]
    RateLimited {
        retry_after_secs: Option<u64>,
        retry_hint: String,
    },

    #[error("Network error: {0}")]
    Network(String),

    #[error("API schema or unexpected response error for `{operation}`: {detail}")]
    SchemaMismatch { operation: String, detail: String },

    #[error("Upstream API error ({code}): {message}")]
    Upstream { code: String, message: String },

    #[error("Restaurant `{restaurant_id}` is currently unavailable{reason}.")]
    RestaurantUnavailable {
        restaurant_id: String,
        reason: String,
    },

    #[error("Menu item `{item}` is currently unavailable.")]
    ItemUnavailable { item: String },

    #[error("Invalid item customization: {0}")]
    InvalidCustomization(String),

    #[error("Cart conflict: active cart belongs to `{existing_store}` ({existing_store_id}), not `{requested_store}` ({requested_store_id}).\nDoorDash only allows one restaurant per cart. Clear the existing cart first or pass `--replace` to confirm clearing it.")]
    CartConflict {
        existing_store: String,
        existing_store_id: String,
        requested_store: String,
        requested_store_id: String,
    },

    #[error("No active cart found{0}.")]
    CartNotFound(String),

    #[error("Delivery address error: {0}")]
    DeliveryAddress(String),

    #[error("Order price changed from {expected} to {actual}. Please review the updated summary and confirm again.")]
    PriceChanged { expected: String, actual: String },

    #[error("Checkout failed: {0}")]
    CheckoutFailed(String),

    #[error("Payment failed: {0}")]
    PaymentFailed(String),

    #[error("Order submission status is ambiguous ({0}).\nDo NOT retry blindly! Check `dashctl orders` or `dashctl orders history` before attempting again.")]
    OrderAmbiguous(String),

    #[error("Duplicate order prevented by idempotency guard: {0}")]
    DuplicateOrderPrevented(String),

    #[error("Order cancelled by user before submission.")]
    UserCancelled,

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Local storage error: {0}")]
    Storage(String),

    #[error("Secure storage error: {0}")]
    SecureStorage(String),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Unsupported operation on `{backend}` backend: {detail}")]
    UnsupportedOperation { backend: String, detail: String },

    #[error("Terminal or I/O error: {0}")]
    General(#[from] std::io::Error),
}

impl DashError {
    pub fn rate_limited(retry_after_secs: Option<u64>) -> Self {
        let retry_hint = match retry_after_secs {
            Some(secs) => format!(" Retry after {secs} seconds."),
            None => " Please wait a moment and try again.".to_string(),
        };
        Self::RateLimited {
            retry_after_secs,
            retry_hint,
        }
    }

    pub fn exit_code(&self) -> DashExitCode {
        match self {
            Self::NotAuthenticated | Self::SessionExpired | Self::McpPrivateBetaGated => {
                DashExitCode::AuthRequired
            }
            Self::RateLimited { .. } | Self::Network(_) | Self::CloudflareBlocked { .. } => {
                DashExitCode::NetworkOrRateLimit
            }
            Self::CartConflict { .. }
            | Self::PriceChanged { .. }
            | Self::DuplicateOrderPrevented(_) => DashExitCode::Conflict,
            Self::RestaurantUnavailable { .. } | Self::ItemUnavailable { .. } => {
                DashExitCode::Unavailable
            }
            Self::OrderAmbiguous(_) => DashExitCode::OrderAmbiguous,
            Self::UserCancelled => DashExitCode::UserCancelled,
            Self::InvalidCustomization(_) | Self::Validation(_) | Self::Config(_) => {
                DashExitCode::UsageOrValidation
            }
            _ => DashExitCode::GeneralError,
        }
    }
}

pub type Result<T> = std::result::Result<T, DashError>;
