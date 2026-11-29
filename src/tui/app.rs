use crate::api::cart::{
    add_item_validated, clear_all_carts, list_carts, remove_item, update_item_quantity,
};
use crate::api::checkout::{preview_checkout, submit_confirmed_order};
use crate::api::client::DashApiClient;
use crate::api::menu::{get_item_details, get_menu};
use crate::api::models::*;
use crate::api::orders::{list_orders, prepare_reorder};
use crate::api::restaurant::nearby_restaurants;
use crate::api::search::search_restaurants;
use crate::api::tracking::get_tracking;
use crate::utils::formatting::format_money;
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Restaurants,
    Menu,
    Customize,
    Cart,
    Checkout,
    Orders,
}

pub struct App {
    pub screen: Screen,
    pub history: Vec<Screen>,
    pub should_quit: bool,
    pub show_help: bool,
    pub search_mode: bool,
    pub search_query: String,
    pub status_message: String,
    pub error_message: Option<String>,
    pub backend_label: String,
    pub currency: String,

    // Restaurants screen
    pub restaurants: Vec<RestaurantSummary>,
    pub restaurant_idx: usize,
    pub selected_store: Option<RestaurantDetails>,

    // Menu screen
    pub menu: Option<Menu>,
    pub flat_menu_items: Vec<(String, MenuItem)>,
    pub menu_idx: usize,

    // Customize screen
    pub item_details: Option<MenuItemDetails>,
    pub customize_options: Vec<(String, MenuItemOption, bool)>,
    pub customize_idx: usize,
    pub customize_qty: u32,
    pub selected_option_ids: HashSet<String>,

    // Cart screen
    pub cart: Option<Cart>,
    pub cart_idx: usize,

    // Checkout screen
    pub checkout_preview: Option<CheckoutPreview>,
    pub tip_cents: i64,
    pub confirm_order_modal: bool,
    pub confirm_selected_yes: bool, // ALWAYS defaults to false (No)!
    pub idempotency_key: Option<String>,

    // Orders screen
    pub orders: Vec<OrderSummary>,
    pub order_idx: usize,
    pub tracking_info: Option<OrderTrackingInfo>,
}

impl App {
    pub fn new(client: &DashApiClient) -> Self {
        Self {
            screen: Screen::Restaurants,
            history: Vec::new(),
            should_quit: false,
            show_help: false,
            search_mode: false,
            search_query: String::new(),
            status_message: "Welcome to dashctl. Press `/` to search, `?` for help.".into(),
            error_message: None,
            backend_label: client.cfg.general.backend.to_string(),
            currency: client.cfg.general.currency.clone(),

            restaurants: Vec::new(),
            restaurant_idx: 0,
            selected_store: None,

            menu: None,
            flat_menu_items: Vec::new(),
            menu_idx: 0,

            item_details: None,
            customize_options: Vec::new(),
            customize_idx: 0,
            customize_qty: 1,
            selected_option_ids: HashSet::new(),

            cart: None,
            cart_idx: 0,

            checkout_preview: None,
            tip_cents: 300,
            confirm_order_modal: false,
            confirm_selected_yes: false,
            idempotency_key: None,

            orders: Vec::new(),
            order_idx: 0,
            tracking_info: None,
        }
    }

    pub async fn init(&mut self) {}

    pub async fn load_initial(&mut self, client: &DashApiClient) {
        self.error_message = None;
        match nearby_restaurants(client, 25).await {
            Ok(list) => {
                self.restaurants = list;
                self.restaurant_idx = 0;
                self.status_message = format!(
                    "Loaded {} restaurant(s). Press Enter to view menu.",
                    self.restaurants.len()
                );
            }
            Err(e) => {
                self.error_message = Some(e.to_string());
            }
        }
        if let Ok(carts) = list_carts(client).await {
            self.cart = carts.into_iter().next();
        }
    }

    pub fn push_screen(&mut self, next: Screen) {
        if self.screen != next {
            self.history.push(self.screen);
            self.screen = next;
        }
        self.confirm_order_modal = false;
        self.confirm_selected_yes = false;
        self.error_message = None;
    }

    pub fn go_back(&mut self) {
        if self.confirm_order_modal {
            self.confirm_order_modal = false;
            self.confirm_selected_yes = false;
            return;
        }
        if let Some(prev) = self.history.pop() {
            self.screen = prev;
            self.error_message = None;
        }
    }

    pub async fn run_search(&mut self, client: &DashApiClient) {
        self.error_message = None;
        let q = self.search_query.trim().to_string();
        match self.screen {
            Screen::Restaurants => {
                let res = if q.is_empty() {
                    nearby_restaurants(client, 25).await
                } else {
                    search_restaurants(client, &q, 25).await
                };
                match res {
                    Ok(list) => {
                        self.restaurants = list;
                        self.restaurant_idx = 0;
                        self.status_message =
                            format!("Found {} restaurant(s) for `{q}`.", self.restaurants.len());
                    }
                    Err(e) => self.error_message = Some(e.to_string()),
                }
            }
            Screen::Menu => {
                if let Some(menu) = &self.menu {
                    self.flat_menu_items = crate::api::search::filter_menu_items(
                        &menu.categories,
                        if q.is_empty() { None } else { Some(&q) },
                        None,
                    );
                    self.menu_idx = 0;
                    self.status_message =
                        format!("Showing {} matching item(s).", self.flat_menu_items.len());
                }
            }
            _ => {}
        }
    }

    pub async fn open_selected_restaurant(&mut self, client: &DashApiClient) {
        let Some(store) = self.restaurants.get(self.restaurant_idx).cloned() else {
            return;
        };
        self.error_message = None;
        match get_menu(client, &store.id).await {
            Ok(menu) => {
                self.selected_store = Some(menu.store.clone());
                self.flat_menu_items = menu
                    .categories
                    .iter()
                    .flat_map(|c| c.items.iter().map(move |i| (c.name.clone(), i.clone())))
                    .collect();
                self.menu = Some(menu);
                self.menu_idx = 0;
                self.push_screen(Screen::Menu);
                self.status_message = format!("Viewing menu for {}.", store.name);
            }
            Err(e) => self.error_message = Some(e.to_string()),
        }
    }

    pub async fn open_selected_item(&mut self, client: &DashApiClient) {
        let Some((_, item)) = self.flat_menu_items.get(self.menu_idx).cloned() else {
            return;
        };
        let Some(store) = &self.selected_store else {
            return;
        };
        self.error_message = None;
        match get_item_details(client, &store.id, &item.id).await {
            Ok(details) => {
                self.customize_options.clear();
                self.selected_option_ids.clear();
                for grp in &details.option_groups {
                    for opt in &grp.options {
                        self.customize_options
                            .push((grp.name.clone(), opt.clone(), grp.required));
                    }
                }
                self.item_details = Some(details);
                self.customize_idx = 0;
                self.customize_qty = 1;
                self.push_screen(Screen::Customize);
                self.status_message =
                    "Space: toggle option | +/-: quantity | Enter: add to cart".into();
            }
            Err(e) => self.error_message = Some(e.to_string()),
        }
    }

    pub fn toggle_current_option(&mut self) {
        if let Some((_, opt, _)) = self.customize_options.get(self.customize_idx) {
            if self.selected_option_ids.contains(&opt.id) {
                self.selected_option_ids.remove(&opt.id);
            } else {
                self.selected_option_ids.insert(opt.id.clone());
            }
        }
    }

    pub async fn add_customized_to_cart(&mut self, client: &DashApiClient, replace: bool) {
        let Some(details) = self.item_details.clone() else {
            return;
        };
        let selected: Vec<SelectedOption> = details
            .option_groups
            .iter()
            .flat_map(|g| g.options.iter())
            .filter(|o| self.selected_option_ids.contains(&o.id))
            .map(|o| SelectedOption {
                id: o.id.clone(),
                name: o.name.clone(),
                price_cents: o.price_cents,
                quantity: 1,
                children: vec![],
            })
            .collect();

        self.error_message = None;
        match add_item_validated(
            client,
            &details.store_id,
            &details.item_id,
            self.customize_qty,
            selected,
            String::new(),
            replace,
        )
        .await
        {
            Ok(cart) => {
                self.cart = Some(cart);
                self.status_message =
                    format!("Added {}x {} to cart.", self.customize_qty, details.name);
                self.go_back();
            }
            Err(e) => {
                self.error_message = Some(e.to_string());
            }
        }
    }

    pub async fn open_cart(&mut self, client: &DashApiClient) {
        self.error_message = None;
        match list_carts(client).await {
            Ok(carts) => {
                self.cart = carts.into_iter().next();
                self.cart_idx = 0;
                self.push_screen(Screen::Cart);
            }
            Err(e) => self.error_message = Some(e.to_string()),
        }
    }

    pub async fn cart_adjust_qty(&mut self, client: &DashApiClient, delta: i32) {
        let Some(cart) = &self.cart else { return };
        let Some(item) = cart.items.get(self.cart_idx).cloned() else {
            return;
        };
        let new_qty = (item.quantity as i32) + delta;
        self.error_message = None;
        if new_qty <= 0 {
            match remove_item(client, &item.cart_item_id).await {
                Ok(()) => {
                    self.cart = list_carts(client)
                        .await
                        .ok()
                        .and_then(|v| v.into_iter().next());
                    self.cart_idx = 0;
                }
                Err(e) => self.error_message = Some(e.to_string()),
            }
        } else {
            match update_item_quantity(client, &item.cart_item_id, new_qty as u32).await {
                Ok(c) => self.cart = Some(c),
                Err(e) => self.error_message = Some(e.to_string()),
            }
        }
    }

    pub async fn cart_clear(&mut self, client: &DashApiClient) {
        self.error_message = None;
        match clear_all_carts(client).await {
            Ok(()) => {
                self.cart = None;
                self.cart_idx = 0;
                self.status_message = "Cart cleared.".into();
            }
            Err(e) => self.error_message = Some(e.to_string()),
        }
    }

    pub async fn open_checkout_preview(&mut self, client: &DashApiClient) {
        self.error_message = None;
        match preview_checkout(client, self.tip_cents).await {
            Ok(preview) => {
                self.checkout_preview = Some(preview);
                self.confirm_order_modal = false;
                self.confirm_selected_yes = false;
                self.idempotency_key = Some(format!("dashctl-tui-{}", Uuid::new_v4()));
                self.push_screen(Screen::Checkout);
                self.status_message =
                    "Review totals. Press `Enter` to open confirmation prompt (default: No)."
                        .into();
            }
            Err(e) => self.error_message = Some(e.to_string()),
        }
    }

    pub async fn submit_confirmed_from_modal(&mut self, client: &DashApiClient) {
        if !self.confirm_selected_yes {
            self.confirm_order_modal = false;
            self.status_message = "Order cancelled (default No).".into();
            return;
        }
        let Some(preview) = self.checkout_preview.clone() else {
            return;
        };
        let key = self
            .idempotency_key
            .clone()
            .unwrap_or_else(|| format!("dashctl-tui-{}", Uuid::new_v4()));

        self.confirm_order_modal = false;
        self.confirm_selected_yes = false;
        self.error_message = None;

        match submit_confirmed_order(client, &preview, &key).await {
            Ok(sub) => {
                self.cart = None;
                self.checkout_preview = None;
                self.status_message = format!(
                    "Order placed: {} ({})",
                    sub.order_uuid,
                    format_money(sub.total_cents, &sub.currency)
                );
                self.open_orders(client).await;
            }
            Err(crate::error::DashError::PriceChanged { expected, actual }) => {
                self.error_message = Some(format!(
                    "Price changed from {expected} to {actual}! Preview refreshed — confirm again."
                ));
                if let Ok(new_preview) = preview_checkout(client, self.tip_cents).await {
                    self.checkout_preview = Some(new_preview);
                }
            }
            Err(e) => {
                self.error_message = Some(e.to_string());
            }
        }
    }

    pub async fn open_orders(&mut self, client: &DashApiClient) {
        self.error_message = None;
        match list_orders(client, 20).await {
            Ok(list) => {
                self.orders = list;
                self.order_idx = 0;
                self.tracking_info = None;
                if let Some(first) = self.orders.first() {
                    self.tracking_info = get_tracking(client, &first.order_uuid).await.ok();
                }
                self.push_screen(Screen::Orders);
            }
            Err(e) => self.error_message = Some(e.to_string()),
        }
    }

    pub async fn refresh_selected_order_tracking(&mut self, client: &DashApiClient) {
        if let Some(ord) = self.orders.get(self.order_idx) {
            self.tracking_info = get_tracking(client, &ord.order_uuid).await.ok();
        }
    }

    pub async fn reorder_selected(&mut self, client: &DashApiClient) {
        let Some(ord) = self.orders.get(self.order_idx).cloned() else {
            return;
        };
        self.error_message = None;
        match prepare_reorder(client, &ord.order_uuid, true).await {
            Ok(report) => {
                self.cart = Some(report.cart);
                self.checkout_preview = Some(report.preview);
                self.confirm_order_modal = false;
                self.confirm_selected_yes = false;
                self.idempotency_key = Some(format!("dashctl-tui-{}", Uuid::new_v4()));
                self.status_message = format!(
                    "Reorder prepared ({} added, {} unavailable). Review before confirming.",
                    report.added_items.len(),
                    report.unavailable_items.len()
                );
                self.push_screen(Screen::Checkout);
            }
            Err(e) => self.error_message = Some(e.to_string()),
        }
    }
}
