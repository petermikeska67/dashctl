use crate::config::BackendKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthStatus {
    pub authenticated: bool,
    pub backend: BackendKind,
    pub storage_kind: String,
    pub account_hint: Option<String>,
    pub expires_at: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryAddress {
    pub id: String,
    pub address_link_id: Option<String>,
    pub label: Option<String>,
    pub printable: String,
    pub street: String,
    pub city: String,
    pub state: String,
    pub zip_code: String,
    pub lat: f64,
    pub lng: f64,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentMethod {
    pub id: String,
    pub brand: String,
    pub last4: String,
    pub exp_month: u32,
    pub exp_year: u32,
    pub is_default: bool,
    pub method_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestaurantSummary {
    pub id: String,
    pub name: String,
    pub cuisines: Vec<String>,
    pub rating: Option<f64>,
    pub num_ratings: Option<String>,
    pub delivery_fee_cents: Option<i64>,
    pub delivery_fee_display: Option<String>,
    pub min_order_cents: Option<i64>,
    pub eta_minutes: Option<u32>,
    pub distance: Option<String>,
    pub price_range: Option<String>,
    pub is_open: Option<bool>,
    pub available_at_address: Option<bool>,
    pub is_convenience: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestaurantDetails {
    pub id: String,
    pub name: String,
    pub description: String,
    pub address: String,
    pub cuisines: Vec<String>,
    pub rating: Option<f64>,
    pub num_ratings: Option<String>,
    pub eta_minutes: Option<u32>,
    pub delivery_fee_cents: Option<i64>,
    pub delivery_fee_display: Option<String>,
    pub min_order_cents: Option<i64>,
    pub price_range: Option<String>,
    pub is_open: Option<bool>,
    pub offers_delivery: bool,
    pub offers_pickup: bool,
    pub is_convenience: bool,
    pub menu_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Menu {
    pub store: RestaurantDetails,
    pub menu_id: String,
    pub categories: Vec<MenuCategory>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuCategory {
    pub id: Option<String>,
    pub name: String,
    pub items: Vec<MenuItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub price_cents: i64,
    pub display_price: String,
    pub available: bool,
    pub quick_add_eligible: bool,
    pub option_groups: Vec<MenuItemOptionGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuItemDetails {
    pub store_id: String,
    pub item_id: String,
    pub name: String,
    pub description: String,
    pub price_cents: i64,
    pub display_price: String,
    pub calories: Option<String>,
    pub quantity_limit: Option<u32>,
    pub dietary_tags: Vec<String>,
    pub available: bool,
    pub option_groups: Vec<MenuItemOptionGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuItemOptionGroup {
    pub id: Option<String>,
    pub name: String,
    pub required: bool,
    pub min_options: u32,
    pub max_options: u32,
    pub options: Vec<MenuItemOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuItemOption {
    pub id: String,
    pub name: String,
    pub price_cents: i64,
    pub display_price: String,
    pub available: bool,
    pub sub_groups: Vec<MenuItemOptionGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SelectedOption {
    pub id: String,
    pub name: String,
    pub price_cents: i64,
    pub quantity: u32,
    #[serde(default)]
    pub children: Vec<SelectedOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddToCartRequest {
    pub store_id: String,
    pub store_name: Option<String>,
    pub menu_id: Option<String>,
    pub item_id: String,
    pub item_name: String,
    pub unit_price_cents: i64,
    pub quantity: u32,
    pub selected_options: Vec<SelectedOption>,
    pub special_instructions: String,
    pub replace_existing_cart: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CartItem {
    pub cart_item_id: String,
    pub menu_item_id: String,
    pub name: String,
    pub quantity: u32,
    pub unit_price_cents: i64,
    pub total_price_cents: i64,
    pub selected_options: Vec<SelectedOption>,
    pub special_instructions: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cart {
    pub id: String,
    pub store_id: String,
    pub store_name: String,
    pub menu_id: Option<String>,
    pub subtotal_cents: i64,
    pub currency: String,
    pub is_group_order: bool,
    pub items: Vec<CartItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeeLineItem {
    pub label: String,
    pub amount_cents: i64,
    pub display_amount: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckoutPreview {
    pub cart_id: String,
    pub store_id: String,
    pub store_name: String,
    pub delivery_address: String,
    pub items: Vec<CartItem>,
    pub subtotal_cents: i64,
    pub delivery_fee_cents: i64,
    pub service_fee_cents: i64,
    pub tax_cents: i64,
    pub discount_cents: i64,
    pub credits_cents: i64,
    pub tip_cents: i64,
    pub total_cents: i64,
    pub currency: String,
    pub eta_display: String,
    pub payment_summary: String,
    pub payment_method_id: Option<String>,
    pub extra_line_items: Vec<FeeLineItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitOrderRequest {
    pub cart_id: String,
    pub store_id: String,
    pub expected_total_cents: i64,
    pub tip_cents: i64,
    pub payment_method_id: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderSubmission {
    pub order_uuid: String,
    pub store_name: String,
    pub total_cents: i64,
    pub tip_cents: i64,
    pub currency: String,
    pub payment_status: String,
    pub tracking_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderItemSummary {
    pub item_id: Option<String>,
    pub name: String,
    pub quantity: u32,
    pub price_cents: Option<i64>,
    pub selected_options: Vec<SelectedOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderSummary {
    pub order_uuid: String,
    pub store_id: String,
    pub store_name: String,
    pub status: String,
    pub is_active: bool,
    pub total_cents: i64,
    pub total_display: String,
    pub currency: String,
    pub created_at: String,
    pub items: Vec<OrderItemSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderTrackingInfo {
    pub order_uuid: String,
    pub store_name: String,
    pub status: String,
    pub restaurant_accepted: Option<bool>,
    pub preparation_stage: String,
    pub dasher_name: Option<String>,
    pub eta_display: Option<String>,
    pub tracking_url: String,
    pub cancellation: CancellationInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CancellationInfo {
    pub cancellable: bool,
    pub supported_via_api: bool,
    pub policy_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReorderReport {
    pub source_order_uuid: String,
    pub store_id: String,
    pub store_name: String,
    pub added_items: Vec<String>,
    pub unavailable_items: Vec<String>,
    pub option_warnings: Vec<String>,
    pub cart: Cart,
    pub preview: CheckoutPreview,
}
