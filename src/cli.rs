use crate::config::BackendKind;
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "dashctl",
    version,
    about = "Linux-native DoorDash consumer CLI and terminal UI",
    long_about = "Browse DoorDash restaurants, inspect menus, manage carts, review checkout totals, place explicitly confirmed orders, track deliveries, and reorder from the Linux terminal."
)]
pub struct Cli {
    /// Output stable JSON suitable for scripting
    #[arg(long, global = true)]
    pub json: bool,

    /// Enable verbose diagnostic logging to stderr
    #[arg(long, short, global = true)]
    pub verbose: bool,

    /// Suppress non-error informational output
    #[arg(long, short, global = true)]
    pub quiet: bool,

    /// Override configuration file path
    #[arg(long, global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,

    /// Explicitly use the local mock backend (for testing without real DoorDash requests)
    #[arg(long, global = true)]
    pub mock: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Authenticate and manage DoorDash session credentials
    Auth(AuthArgs),

    /// Discover nearby restaurants, search, or inspect store details
    Restaurants(RestaurantsArgs),

    /// Search restaurants (shortcut for `restaurants search`)
    Search {
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },

    /// Inspect a restaurant's menu and item customization options
    Menu(MenuArgs),

    /// Manage your active DoorDash shopping cart
    Cart(CartArgs),

    /// Preview checkout totals or submit an explicitly confirmed order
    Checkout(CheckoutArgs),

    /// View active orders, history, tracking, and cancellation status
    Orders(OrdersArgs),

    /// Rebuild a cart from a past order (`last` or `<order-id>`) without placing it
    Reorder {
        /// Order UUID or `last`
        order_id: String,
        /// Replace an existing cart from a different restaurant
        #[arg(long)]
        replace: bool,
    },

    /// Launch interactive terminal user interface
    Ui,

    /// View or update non-secret dashctl configuration
    Config(ConfigArgs),
}

#[derive(Debug, Args)]
pub struct AuthArgs {
    #[command(subcommand)]
    pub action: AuthAction,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliLoginMethod {
    Auto,
    Browser,
    Oauth,
    Cookies,
    PasteUrl,
}

#[derive(Debug, Subcommand)]
pub enum AuthAction {
    /// Sign into DoorDash
    Login {
        #[arg(long, value_enum, default_value_t = CliLoginMethod::Auto)]
        method: CliLoginMethod,
        /// Do not attempt to open a web browser automatically
        #[arg(long)]
        no_browser: bool,
        /// Read raw Cookie header from stdin (for scripted web-graphql setup)
        #[arg(long)]
        cookie_stdin: bool,
        /// Paste OAuth callback URL directly (for headless OAuth PKCE setup)
        #[arg(long, value_name = "URL")]
        callback_url: Option<String>,
    },
    /// Show current authentication status and secret storage backend
    Status,
    /// Clear stored session tokens and cookies
    Logout,
}

#[derive(Debug, Args)]
pub struct RestaurantsArgs {
    #[command(subcommand)]
    pub action: Option<RestaurantsAction>,
}

#[derive(Debug, Subcommand)]
pub enum RestaurantsAction {
    /// Search restaurants by name or cuisine
    Search {
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// List nearby restaurants for the active delivery address
    Nearby {
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Show detailed information about a restaurant
    Info { restaurant_id: String },
    /// List saved delivery addresses
    Addresses,
    /// Set active delivery address
    SetAddress { address_id: String },
}

#[derive(Debug, Args)]
pub struct MenuArgs {
    pub restaurant_id: String,
    /// Filter menu items by name or description
    #[arg(long)]
    pub search: Option<String>,
    /// Filter menu items by category name
    #[arg(long)]
    pub category: Option<String>,
    /// Inspect customization option groups for a specific item ID
    #[arg(long)]
    pub item: Option<String>,
}

#[derive(Debug, Args)]
pub struct CartArgs {
    #[command(subcommand)]
    pub action: Option<CartAction>,
}

#[derive(Debug, Subcommand)]
pub enum CartAction {
    /// Add an item to the cart (validating required modifiers)
    Add {
        restaurant_id: String,
        item_id: String,
        #[arg(long, short, default_value_t = 1)]
        quantity: u32,
        /// Option ID(s) to select (repeatable). Interactive prompt runs if required options are missing.
        #[arg(long = "option", short = 'o')]
        options: Vec<String>,
        #[arg(long, default_value = "")]
        instructions: String,
        /// Confirm replacing an active cart from a different restaurant
        #[arg(long)]
        replace: bool,
        /// Fail instead of prompting interactively when required options are omitted
        #[arg(long)]
        non_interactive: bool,
    },
    /// Remove an item from the active cart (by cart_item_id or menu_item_id)
    Remove { item_id: String },
    /// Update quantity for an item in the active cart
    Update {
        item_id: String,
        #[arg(long, short)]
        quantity: u32,
    },
    /// Clear the active cart
    Clear,
}

#[derive(Debug, Args)]
pub struct CheckoutArgs {
    #[command(subcommand)]
    pub action: Option<CheckoutAction>,
    /// Tip amount in cents (default 0)
    #[arg(long, default_value_t = 0)]
    pub tip_cents: i64,
}

#[derive(Debug, Subcommand)]
pub enum CheckoutAction {
    /// Preview authoritative checkout totals without placing an order
    Preview {
        #[arg(long, default_value_t = 0)]
        tip_cents: i64,
    },
}

#[derive(Debug, Args)]
pub struct OrdersArgs {
    #[command(subcommand)]
    pub action: Option<OrdersAction>,
}

#[derive(Debug, Subcommand)]
pub enum OrdersAction {
    /// Show currently active orders
    Active,
    /// Show past order history
    History {
        #[arg(long, default_value_t = 15)]
        limit: usize,
    },
    /// Show details for a specific order
    Show { order_id: String },
    /// Track an active order
    Track {
        order_id: String,
        /// Poll periodically with exponential backoff until Ctrl+C
        #[arg(long)]
        watch: bool,
    },
    /// Check cancellation availability or cancel (where supported)
    Cancel { order_id: String },
}

#[derive(Debug, Args)]
pub struct ConfigArgs {
    #[command(subcommand)]
    pub action: ConfigAction,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliBackend {
    WebGraphql,
    Mcp,
    Mock,
}

impl From<CliBackend> for BackendKind {
    fn from(b: CliBackend) -> Self {
        match b {
            CliBackend::WebGraphql => BackendKind::WebGraphql,
            CliBackend::Mcp => BackendKind::Mcp,
            CliBackend::Mock => BackendKind::Mock,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    /// Print effective configuration and file paths
    Show,
    /// Write default config file if missing
    Init,
    /// Set default delivery address ID
    SetAddress { address_id: String },
    /// Set API backend (`web-graphql`, `mcp`, or `mock`)
    SetBackend {
        #[arg(value_enum)]
        backend: CliBackend,
    },
    /// Set tracking poll interval in seconds (minimum 5)
    SetPollInterval { seconds: u64 },
}
