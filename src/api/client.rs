use crate::api::authentication::AuthService;
use crate::api::models::*;
use crate::api::queries;
use crate::api::session::{SessionData, SessionManager};
use crate::api::transport::HttpTransport;
use crate::config::{AppConfig, BackendKind};
use crate::error::{DashError, Result};
use crate::storage::cache::ResponseCache;
use crate::storage::database::Database;
use crate::storage::secure_storage::SecureStorage;
use async_trait::async_trait;
use chrono::Utc;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[async_trait]
pub trait DoorDashBackend: Send + Sync {
    fn kind(&self) -> BackendKind;

    async fn list_addresses(&self) -> Result<Vec<DeliveryAddress>>;
    async fn set_default_address(&self, address_id: &str) -> Result<()>;
    async fn list_payment_methods(&self) -> Result<Vec<PaymentMethod>>;

    async fn search_restaurants(
        &self,
        query: &str,
        lat: Option<f64>,
        lng: Option<f64>,
        limit: usize,
    ) -> Result<Vec<RestaurantSummary>>;

    async fn nearby_restaurants(
        &self,
        lat: Option<f64>,
        lng: Option<f64>,
        limit: usize,
    ) -> Result<Vec<RestaurantSummary>>;

    async fn get_restaurant_details(&self, store_id: &str) -> Result<RestaurantDetails>;
    async fn get_menu(&self, store_id: &str) -> Result<Menu>;
    async fn get_item_details(&self, store_id: &str, item_id: &str) -> Result<MenuItemDetails>;

    async fn list_carts(&self) -> Result<Vec<Cart>>;
    async fn add_to_cart(&self, req: &AddToCartRequest) -> Result<Cart>;
    async fn update_cart_item_quantity(
        &self,
        cart_id: &str,
        cart_item_id: &str,
        quantity: u32,
    ) -> Result<Cart>;
    async fn remove_cart_item(&self, cart_id: &str, cart_item_id: &str) -> Result<()>;
    async fn clear_cart(&self, cart_id: &str) -> Result<()>;

    async fn preview_checkout(&self, cart_id: &str, tip_cents: i64) -> Result<CheckoutPreview>;
    async fn submit_order(&self, req: &SubmitOrderRequest) -> Result<OrderSubmission>;

    async fn list_orders(&self, limit: usize) -> Result<Vec<OrderSummary>>;
    async fn get_order_tracking(&self, order_uuid: &str) -> Result<OrderTrackingInfo>;
    async fn cancel_order(&self, order_uuid: &str) -> Result<CancellationInfo>;
    async fn reorder(&self, order_uuid: &str) -> Result<Cart>;
}

pub struct DashApiClient {
    pub cfg: AppConfig,
    pub db: Database,
    pub cache: ResponseCache,
    pub sessions: Arc<SessionManager>,
    pub transport: HttpTransport,
    backend: Arc<dyn DoorDashBackend>,
}

impl DashApiClient {
    pub fn new(cfg: AppConfig, db: Database, storage: SecureStorage) -> Result<Self> {
        let transport = HttpTransport::new(&cfg.network)?;
        let sessions = Arc::new(SessionManager::new(storage));
        let cache = ResponseCache::new(db.clone());

        let backend: Arc<dyn DoorDashBackend> = match cfg.general.backend {
            BackendKind::WebGraphql => Arc::new(WebGraphqlBackend::new(
                cfg.clone(),
                transport.clone(),
                sessions.clone(),
            )),
            BackendKind::Mcp => Arc::new(McpGatewayBackend::new(
                cfg.clone(),
                transport.clone(),
                sessions.clone(),
            )),
            BackendKind::Mock => Arc::new(MockBackend::new(cfg.general.currency.clone())),
        };

        Ok(Self {
            cfg,
            db,
            cache,
            sessions,
            transport,
            backend,
        })
    }

    pub fn with_custom_backend(
        cfg: AppConfig,
        db: Database,
        storage: SecureStorage,
        backend: Arc<dyn DoorDashBackend>,
    ) -> Result<Self> {
        let transport = HttpTransport::new(&cfg.network)?;
        let sessions = Arc::new(SessionManager::new(storage));
        let cache = ResponseCache::new(db.clone());
        Ok(Self {
            cfg,
            db,
            cache,
            sessions,
            transport,
            backend,
        })
    }

    pub fn auth(&self) -> AuthService<'_> {
        AuthService::new(&self.cfg, &self.transport, &self.sessions)
    }

    pub fn backend(&self) -> &dyn DoorDashBackend {
        self.backend.as_ref()
    }
}

// ============================================================================
// 1. Web GraphQL Backend (`https://www.doordash.com/graphql/<Op>?operation=<Op>`)
// ============================================================================

pub struct WebGraphqlBackend {
    cfg: AppConfig,
    transport: HttpTransport,
    sessions: Arc<SessionManager>,
}

impl WebGraphqlBackend {
    pub fn new(cfg: AppConfig, transport: HttpTransport, sessions: Arc<SessionManager>) -> Self {
        Self {
            cfg,
            transport,
            sessions,
        }
    }

    fn require_web_session(&self) -> Result<SessionData> {
        let sess = self.sessions.load()?.ok_or(DashError::NotAuthenticated)?;
        let web = sess
            .web_cookies
            .as_ref()
            .ok_or(DashError::NotAuthenticated)?;
        if !web.is_authenticated() {
            return Err(DashError::SessionExpired);
        }
        Ok(sess)
    }

    async fn graphql(
        &self,
        operation: &str,
        variables: Value,
        query: &str,
        idempotent: bool,
    ) -> Result<Value> {
        let sess = self.require_web_session()?;
        let web = sess
            .web_cookies
            .as_ref()
            .ok_or(DashError::NotAuthenticated)?;

        let url = format!(
            "{}/graphql/{operation}?operation={operation}",
            self.cfg.network.web_base_url.trim_end_matches('/')
        );
        let cookie_header = web.cookie_header();
        let csrf = web.csrf_token.clone().unwrap_or_default();
        let origin = self.cfg.network.web_base_url.trim_end_matches('/');
        let referer = format!("{origin}/");

        let headers = [
            ("Origin", origin),
            ("Referer", referer.as_str()),
            ("Cookie", cookie_header.as_str()),
            ("x-csrftoken", csrf.as_str()),
            ("x-channel-id", "marketplace"),
            ("x-experience-id", "doordash"),
            (
                "apollographql-client-name",
                "@doordash/app-consumer-production-ssr-client",
            ),
            ("apollographql-client-version", "3.0"),
        ];

        let payload = json!({
            "operationName": operation,
            "variables": variables,
            "query": query,
        });

        let resp = if idempotent {
            self.transport
                .post_json_idempotent(&url, &headers, &payload)
                .await?
        } else {
            self.transport
                .post_json_once(&url, &headers, &payload)
                .await?
        };

        if resp.status == 401 {
            return Err(DashError::SessionExpired);
        }
        if resp.status == 403 {
            let lower = resp.body.to_ascii_lowercase();
            if lower.contains("cloudflare")
                || lower.contains("cf-ray")
                || lower.contains("just a moment")
            {
                return Err(DashError::CloudflareBlocked {
                    status: resp.status,
                });
            }
            return Err(DashError::SessionExpired);
        }

        let parsed: Value = serde_json::from_str(&resp.body).map_err(|e| {
            let lower = resp.body.to_ascii_lowercase();
            if lower.contains("cloudflare") || lower.contains("<html") {
                DashError::CloudflareBlocked {
                    status: resp.status,
                }
            } else {
                DashError::SchemaMismatch {
                    operation: operation.into(),
                    detail: format!("HTTP {}: invalid JSON ({e})", resp.status),
                }
            }
        })?;

        if let Some(errors) = parsed.get("errors").and_then(|v| v.as_array()) {
            if !errors.is_empty() {
                let msg = errors
                    .iter()
                    .filter_map(|e| e.get("message").and_then(|m| m.as_str()))
                    .collect::<Vec<_>>()
                    .join("; ");
                if msg.to_ascii_lowercase().contains("unauthor")
                    || msg.to_ascii_lowercase().contains("login")
                {
                    return Err(DashError::SessionExpired);
                }
                return Err(DashError::Upstream {
                    code: format!("graphql_{operation}"),
                    message: if msg.is_empty() {
                        "GraphQL error".into()
                    } else {
                        msg
                    },
                });
            }
        }

        Ok(parsed.get("data").cloned().unwrap_or(Value::Null))
    }
}

#[async_trait]
impl DoorDashBackend for WebGraphqlBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::WebGraphql
    }

    async fn list_addresses(&self) -> Result<Vec<DeliveryAddress>> {
        let data = self
            .graphql(
                "getAvailableAddresses",
                json!({}),
                queries::GET_AVAILABLE_ADDRESSES,
                true,
            )
            .await?;
        let arr = data
            .get("getAvailableAddresses")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(arr
            .into_iter()
            .map(|a| {
                let street = a
                    .get("street")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let city = a
                    .get("city")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let state = a
                    .get("state")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let zip_code = a
                    .get("zipCode")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let printable = format!("{street}, {city}, {state} {zip_code}")
                    .trim()
                    .to_string();
                DeliveryAddress {
                    id: val_to_id(a.get("id")),
                    address_link_id: None,
                    label: None,
                    printable,
                    street,
                    city,
                    state,
                    zip_code,
                    lat: a.get("lat").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    lng: a.get("lng").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    is_default: false,
                }
            })
            .collect())
    }

    async fn set_default_address(&self, address_id: &str) -> Result<()> {
        self.graphql(
            "updateConsumerDefaultAddress",
            json!({ "defaultAddressId": address_id }),
            queries::UPDATE_CONSUMER_DEFAULT_ADDRESS,
            false,
        )
        .await?;
        Ok(())
    }

    async fn list_payment_methods(&self) -> Result<Vec<PaymentMethod>> {
        let data = self
            .graphql(
                "getPaymentMethodList",
                json!({}),
                queries::GET_PAYMENT_METHOD_LIST,
                true,
            )
            .await?;
        let arr = data
            .get("getPaymentMethodList")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(arr
            .into_iter()
            .map(|c| {
                let card = c.get("card");
                PaymentMethod {
                    id: val_to_id(c.get("id")),
                    brand: card
                        .and_then(|x| x.get("brand"))
                        .or_else(|| c.get("type"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("Card")
                        .to_string(),
                    last4: card
                        .and_then(|x| x.get("last4"))
                        .or_else(|| c.get("last4"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("????")
                        .to_string(),
                    exp_month: card
                        .and_then(|x| x.get("expMonth"))
                        .or_else(|| c.get("expMonth"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as u32,
                    exp_year: card
                        .and_then(|x| x.get("expYear"))
                        .or_else(|| c.get("expYear"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as u32,
                    is_default: c
                        .get("isDefault")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    method_type: c
                        .get("type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("CARD")
                        .to_string(),
                }
            })
            .collect())
    }

    async fn search_restaurants(
        &self,
        query: &str,
        _lat: Option<f64>,
        _lng: Option<f64>,
        limit: usize,
    ) -> Result<Vec<RestaurantSummary>> {
        let data = self
            .graphql(
                "autocompleteFacetFeed",
                json!({ "query": query }),
                queries::AUTOCOMPLETE_FACET_FEED,
                true,
            )
            .await?;

        let items = data
            .pointer("/autocompleteFacetFeed/body/0/body")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut results = Vec::new();
        for item in items {
            let name = item
                .pointer("/text/title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if name.is_empty() {
                continue;
            }
            let click_raw = item
                .pointer("/events/click/data")
                .and_then(|v| v.as_str())
                .unwrap_or("{}");
            let click_json: Value = serde_json::from_str(click_raw).unwrap_or(Value::Null);
            let uri = click_json.get("uri").and_then(|v| v.as_str()).unwrap_or("");
            let Some(store_id) = extract_store_id_from_uri(uri) else {
                continue;
            };
            let distance = item
                .pointer("/text/subtitle")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty());
            let cuisine_raw = item
                .pointer("/text/description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let cuisines = cuisine_raw
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();

            results.push(RestaurantSummary {
                id: store_id,
                name: name.to_string(),
                cuisines,
                rating: None,
                num_ratings: None,
                delivery_fee_cents: None,
                delivery_fee_display: None,
                min_order_cents: None,
                eta_minutes: None,
                distance,
                price_range: None,
                is_open: None,
                available_at_address: Some(true),
                is_convenience: false,
            });
            if results.len() >= limit {
                break;
            }
        }
        Ok(results)
    }

    async fn nearby_restaurants(
        &self,
        lat: Option<f64>,
        lng: Option<f64>,
        limit: usize,
    ) -> Result<Vec<RestaurantSummary>> {
        // `autocompleteFacetFeed` does not have a dedicated empty-query nearby feed;
        // query a broad term or return documented limitation if empty.
        self.search_restaurants("restaurant", lat, lng, limit).await
    }

    async fn get_restaurant_details(&self, store_id: &str) -> Result<RestaurantDetails> {
        let menu = self.get_menu(store_id).await?;
        Ok(menu.store)
    }

    async fn get_menu(&self, store_id: &str) -> Result<Menu> {
        let data = self
            .graphql(
                "storepageFeed",
                json!({ "storeId": store_id, "isMerchantPreview": false }),
                queries::STOREPAGE_FEED,
                true,
            )
            .await?;

        let feed = data
            .get("storepageFeed")
            .ok_or_else(|| DashError::RestaurantUnavailable {
                restaurant_id: store_id.into(),
                reason: " (storepageFeed returned null)".into(),
            })?;
        let header = feed
            .get("storeHeader")
            .ok_or_else(|| DashError::SchemaMismatch {
                operation: "storepageFeed".into(),
                detail: "Missing storeHeader".into(),
            })?;

        let menu_id = val_to_id(feed.pointer("/menuBook/id"));
        let addr_obj = header.get("address");
        let address = addr_obj
            .map(|a| {
                format!(
                    "{}, {}, {}",
                    a.get("street").and_then(|v| v.as_str()).unwrap_or(""),
                    a.get("city").and_then(|v| v.as_str()).unwrap_or(""),
                    a.get("state").and_then(|v| v.as_str()).unwrap_or("")
                )
                .trim_matches(|c| c == ',' || c == ' ')
                .to_string()
            })
            .unwrap_or_default();

        let store = RestaurantDetails {
            id: val_to_id(header.get("id")),
            name: header
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown Restaurant")
                .to_string(),
            description: header
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            address,
            cuisines: vec![],
            rating: header
                .pointer("/ratings/averageRating")
                .and_then(|v| v.as_f64()),
            num_ratings: header
                .pointer("/ratings/numRatingsDisplayString")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            eta_minutes: header
                .get("asapMinutes")
                .and_then(|v| v.as_u64())
                .map(|n| n as u32),
            delivery_fee_cents: None,
            delivery_fee_display: None,
            min_order_cents: None,
            price_range: header
                .get("priceRangeDisplayString")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            is_open: Some(
                header
                    .get("offersDelivery")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                    || header
                        .get("offersPickup")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
            ),
            offers_delivery: header
                .get("offersDelivery")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            offers_pickup: header
                .get("offersPickup")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            is_convenience: header
                .get("isConvenience")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            menu_id: if menu_id.is_empty() {
                None
            } else {
                Some(menu_id.clone())
            },
        };

        let mut categories = Vec::new();
        if let Some(lists) = feed.get("itemLists").and_then(|v| v.as_array()) {
            for cat in lists {
                let mut items = Vec::new();
                if let Some(raw_items) = cat.get("items").and_then(|v| v.as_array()) {
                    for it in raw_items {
                        let display_price = it
                            .get("displayPrice")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let quick_price = it
                            .pointer("/quickAddContext/price/unitAmount")
                            .and_then(|v| v.as_i64())
                            .unwrap_or_else(|| parse_display_price_cents(&display_price));
                        items.push(MenuItem {
                            id: val_to_id(it.get("id")),
                            name: it
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Unnamed Item")
                                .to_string(),
                            description: it
                                .get("description")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            price_cents: quick_price,
                            display_price,
                            available: true,
                            quick_add_eligible: it
                                .pointer("/quickAddContext/isEligible")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false),
                            option_groups: vec![],
                        });
                    }
                }
                categories.push(MenuCategory {
                    id: cat.get("id").map(|v| val_to_id(Some(v))),
                    name: cat
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Menu")
                        .to_string(),
                    items,
                });
            }
        }

        Ok(Menu {
            store,
            menu_id,
            categories,
        })
    }

    async fn get_item_details(&self, store_id: &str, item_id: &str) -> Result<MenuItemDetails> {
        let data = self
            .graphql(
                "itemPage",
                json!({
                    "storeId": store_id,
                    "itemId": item_id,
                    "isMerchantPreview": false,
                    "isNested": false,
                    "fulfillmentType": "Delivery"
                }),
                queries::ITEM_PAGE,
                true,
            )
            .await?;

        let page = data
            .get("itemPage")
            .ok_or_else(|| DashError::ItemUnavailable {
                item: item_id.into(),
            })?;
        let header = page.get("itemHeader").unwrap_or(&Value::Null);
        let unit_amount = header
            .get("unitAmount")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let option_groups = page
            .get("optionLists")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().map(parse_gql_option_group).collect())
            .unwrap_or_default();

        let dietary_tags = header
            .get("dietaryTagsList")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.get("fullTagDisplayString").and_then(|s| s.as_str()))
                    .map(|s| s.to_string())
                    .collect()
            })
            .unwrap_or_default();

        Ok(MenuItemDetails {
            store_id: store_id.into(),
            item_id: item_id.into(),
            name: header
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Item")
                .to_string(),
            description: header
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            price_cents: unit_amount,
            display_price: crate::utils::formatting::format_money(
                unit_amount,
                &self.cfg.general.currency,
            ),
            calories: header
                .get("caloricInfoDisplayString")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty()),
            quantity_limit: header
                .get("quantityLimit")
                .and_then(|v| v.as_u64())
                .map(|n| n as u32)
                .filter(|&n| n > 0),
            dietary_tags,
            available: true,
            option_groups,
        })
    }

    async fn list_carts(&self) -> Result<Vec<Cart>> {
        let data = self
            .graphql(
                "listCarts",
                json!({
                    "input": {
                        "cartContextFilter": {
                            "experienceCase": "MULTI_CART_EXPERIENCE_CONTEXT",
                            "multiCartExperienceContext": {}
                        },
                        "cartFilter": { "shouldIncludeSubmitted": false }
                    }
                }),
                queries::LIST_CARTS,
                true,
            )
            .await?;

        let arr = data
            .get("listCarts")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(arr
            .into_iter()
            .map(|c| parse_gql_cart(&c, &self.cfg.general.currency))
            .collect())
    }

    async fn add_to_cart(&self, req: &AddToCartRequest) -> Result<Cart> {
        let nested_options = build_gql_nested_options(&req.selected_options);
        let nested_str = serde_json::to_string(&nested_options).unwrap_or_else(|_| "[]".into());

        let existing = self.list_carts().await?;
        let existing_for_store = existing.iter().find(|c| c.store_id == req.store_id);
        let cart_id = existing_for_store.map(|c| c.id.clone()).unwrap_or_default();

        self.graphql(
            "addCartItem",
            json!({
                "addCartItemInput": {
                    "storeId": req.store_id,
                    "menuId": req.menu_id.clone().unwrap_or_default(),
                    "itemId": req.item_id,
                    "itemName": req.item_name,
                    "itemDescription": "",
                    "currency": self.cfg.general.currency,
                    "quantity": req.quantity,
                    "nestedOptions": nested_str,
                    "specialInstructions": req.special_instructions,
                    "substitutionPreference": "contact",
                    "unitPrice": req.unit_price_cents,
                    "cartId": cart_id,
                    "isBundle": false,
                    "bundleType": null
                },
                "fulfillmentContext": {
                    "shouldUpdateFulfillment": false,
                    "fulfillmentType": "Delivery"
                },
                "monitoringContext": { "isGroup": false },
                "cartContext": { "isBundle": false },
                "returnCartFromOrderService": false,
                "shouldKeepOnlyOneActiveCart": false,
                "lowPriorityBatchAddCartItemInput": []
            }),
            queries::ADD_CART_ITEM,
            false,
        )
        .await?;

        let carts = self.list_carts().await?;
        carts
            .into_iter()
            .find(|c| c.store_id == req.store_id)
            .ok_or_else(|| DashError::CartNotFound(" after adding item".into()))
    }

    async fn update_cart_item_quantity(
        &self,
        cart_id: &str,
        cart_item_id: &str,
        quantity: u32,
    ) -> Result<Cart> {
        // As observed in open-source DoorDash implementations (`ashah360/doordash-mcp`),
        // `updateCartItemV2` has upstream instability; safely read-remove-readd.
        let carts = self.list_carts().await?;
        let cart = carts
            .into_iter()
            .find(|c| c.id == cart_id)
            .ok_or_else(|| DashError::CartNotFound(format!(" (`{cart_id}`)")))?;
        let item = cart
            .items
            .iter()
            .find(|i| i.cart_item_id == cart_item_id || i.menu_item_id == cart_item_id)
            .cloned()
            .ok_or_else(|| DashError::ItemUnavailable {
                item: cart_item_id.into(),
            })?;

        self.remove_cart_item(cart_id, &item.cart_item_id).await?;
        self.add_to_cart(&AddToCartRequest {
            store_id: cart.store_id,
            store_name: Some(cart.store_name),
            menu_id: cart.menu_id,
            item_id: item.menu_item_id,
            item_name: item.name,
            unit_price_cents: item.unit_price_cents,
            quantity,
            selected_options: item.selected_options,
            special_instructions: item.special_instructions,
            replace_existing_cart: false,
        })
        .await
    }

    async fn remove_cart_item(&self, cart_id: &str, cart_item_id: &str) -> Result<()> {
        self.graphql(
            "removeCartItemV2",
            json!({ "cartId": cart_id, "itemId": cart_item_id }),
            queries::REMOVE_CART_ITEM_V2,
            false,
        )
        .await?;
        Ok(())
    }

    async fn clear_cart(&self, cart_id: &str) -> Result<()> {
        self.graphql(
            "deleteCart",
            json!({ "cartId": cart_id }),
            queries::DELETE_CART,
            false,
        )
        .await?;
        Ok(())
    }

    async fn preview_checkout(&self, cart_id: &str, tip_cents: i64) -> Result<CheckoutPreview> {
        let sess = self.require_web_session()?;
        let consumer_id = sess
            .web_cookies
            .as_ref()
            .and_then(|w| w.consumer_id.clone())
            .unwrap_or_default();

        let carts = self.list_carts().await?;
        let cart = carts
            .into_iter()
            .find(|c| c.id == cart_id)
            .ok_or_else(|| DashError::CartNotFound(format!(" (`{cart_id}`)")))?;

        let data = self
            .graphql(
                "totalFeeTally",
                json!({ "cartId": cart_id, "consumerId": consumer_id }),
                queries::TOTAL_FEE_TALLY,
                true,
            )
            .await?;

        let tally = data.get("totalFeeTally").unwrap_or(&Value::Null);
        let mut line_items = Vec::new();
        let mut delivery_fee_cents = 0;
        let mut service_fee_cents = 0;
        let mut tax_cents = 0;
        let mut discount_cents = 0;
        let mut credits_cents = 0;

        if let Some(groups) = tally.get("lineItemGroups").and_then(|v| v.as_array()) {
            for g in groups {
                if let Some(items) = g.get("lineItems").and_then(|v| v.as_array()) {
                    for li in items {
                        let label = li
                            .get("label")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Fee")
                            .to_string();
                        let cents = li
                            .pointer("/finalMoney/unitAmount")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0);
                        let display = li
                            .pointer("/finalMoney/displayString")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();

                        let lower = label.to_ascii_lowercase();
                        if lower.contains("delivery") {
                            delivery_fee_cents += cents;
                        } else if lower.contains("service") {
                            service_fee_cents += cents;
                        } else if lower.contains("tax") {
                            tax_cents += cents;
                        } else if lower.contains("credit") {
                            credits_cents += cents.abs();
                        } else if lower.contains("discount") || lower.contains("promo") {
                            discount_cents += cents.abs();
                        }
                        line_items.push(FeeLineItem {
                            label,
                            amount_cents: cents,
                            display_amount: display,
                        });
                    }
                }
            }
        }

        let pre_tip_total = tally
            .pointer("/totalBeforeTaxes/unitAmount")
            .and_then(|v| v.as_i64())
            .unwrap_or(
                cart.subtotal_cents + delivery_fee_cents + service_fee_cents + tax_cents
                    - discount_cents
                    - credits_cents,
            );

        let addresses = self.list_addresses().await.unwrap_or_default();
        let delivery_address = addresses
            .first()
            .map(|a| a.printable.clone())
            .unwrap_or_else(|| "Account default delivery address".into());

        let payments = self.list_payment_methods().await.unwrap_or_default();
        let default_pm = payments.iter().find(|p| p.is_default).or(payments.first());

        Ok(CheckoutPreview {
            cart_id: cart.id,
            store_id: cart.store_id,
            store_name: cart.store_name,
            delivery_address,
            items: cart.items,
            subtotal_cents: cart.subtotal_cents,
            delivery_fee_cents,
            service_fee_cents,
            tax_cents,
            discount_cents,
            credits_cents,
            tip_cents,
            total_cents: pre_tip_total + tip_cents,
            currency: self.cfg.general.currency.clone(),
            eta_display: "30-45 min".into(),
            payment_summary: default_pm
                .map(|p| format!("{} •••• {}", p.brand, p.last4))
                .unwrap_or_else(|| "Default payment method".into()),
            payment_method_id: default_pm.map(|p| p.id.clone()),
            extra_line_items: line_items,
        })
    }

    async fn submit_order(&self, req: &SubmitOrderRequest) -> Result<OrderSubmission> {
        let pm_int = req
            .payment_method_id
            .as_deref()
            .and_then(|s| s.parse::<i64>().ok());

        let data = self
            .graphql(
                "createOrderFromCart",
                json!({
                    "cartId": req.cart_id,
                    "total": req.expected_total_cents,
                    "sosDeliveryFee": 0,
                    "storeId": req.store_id,
                    "isPickupOrder": false,
                    "verifiedAgeRequirement": false,
                    "deliveryTime": "ASAP",
                    "deliveryOptionType": "NOT_SET",
                    "tipAmounts": [{ "tipRecipient": "DASHER", "amount": req.tip_cents }],
                    "paymentMethod": pm_int,
                    "isCardPayment": pm_int.is_some(),
                    "membershipId": "",
                    "programId": "",
                    "attributionData": "{}",
                    "fulfillsOwnDeliveries": false,
                    "menuOptions": null,
                    "teamId": null,
                    "budgetId": null,
                    "giftOptions": null,
                    "recipientShippingDetails": null,
                    "workOrderOptions": null
                }),
                queries::CREATE_ORDER_FROM_CART,
                false,
            )
            .await
            .map_err(|e| match e {
                DashError::Network(msg) => DashError::OrderAmbiguous(msg),
                other => other,
            })?;

        let order_uuid = data
            .pointer("/createOrderFromCart/orderUuid")
            .and_then(|v| v.as_str())
            .ok_or_else(|| {
                DashError::OrderAmbiguous("createOrderFromCart did not return orderUuid".into())
            })?
            .to_string();

        let status_data = self
            .graphql(
                "pollOrderPaymentStatus",
                json!({ "orderId": order_uuid }),
                queries::POLL_ORDER_PAYMENT_STATUS,
                true,
            )
            .await
            .unwrap_or(Value::Null);

        let ps = status_data
            .pointer("/pollOrderPaymentStatus/paymentStatus")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let payment_status = match ps {
            1 => "paid".to_string(),
            2 => {
                let msg = status_data
                    .pointer("/pollOrderPaymentStatus/errorMessage")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Payment declined");
                return Err(DashError::PaymentFailed(msg.to_string()));
            }
            _ => "pending".to_string(),
        };

        Ok(OrderSubmission {
            tracking_url: format!(
                "{}/orders/{order_uuid}",
                self.cfg.network.web_base_url.trim_end_matches('/')
            ),
            order_uuid,
            store_name: String::new(),
            total_cents: req.expected_total_cents,
            tip_cents: req.tip_cents,
            currency: self.cfg.general.currency.clone(),
            payment_status,
        })
    }

    async fn list_orders(&self, limit: usize) -> Result<Vec<OrderSummary>> {
        let data = self
            .graphql(
                "getConsumerOrdersWithDetails",
                json!({}),
                queries::GET_CONSUMER_ORDERS_WITH_DETAILS,
                true,
            )
            .await?;

        let arr = data
            .pointer("/getConsumerOrdersWithDetails/orderDetails")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(arr
            .into_iter()
            .take(limit)
            .map(|o| {
                let status = o
                    .get("deliveryStatus")
                    .or_else(|| o.get("orderStatus"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown")
                    .to_string();
                let is_active = !matches!(
                    status.to_ascii_lowercase().as_str(),
                    "delivered" | "cancelled" | "canceled" | "completed"
                );
                let total_display = o
                    .pointer("/grandTotal/displayString")
                    .or_else(|| o.pointer("/totalCharged/displayString"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let total_cents = o
                    .pointer("/grandTotal/unitAmount")
                    .or_else(|| o.pointer("/totalCharged/unitAmount"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or_else(|| parse_display_price_cents(&total_display));
                let items = o
                    .get("orderItems")
                    .and_then(|v| v.as_array())
                    .map(|items| {
                        items
                            .iter()
                            .map(|it| OrderItemSummary {
                                item_id: it.get("id").map(|v| val_to_id(Some(v))),
                                name: it
                                    .get("name")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("Item")
                                    .to_string(),
                                quantity: it.get("quantity").and_then(|v| v.as_u64()).unwrap_or(1)
                                    as u32,
                                price_cents: None,
                                selected_options: vec![],
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                OrderSummary {
                    order_uuid: val_to_id(o.get("orderUuid")),
                    store_id: val_to_id(o.get("storeId")),
                    store_name: o
                        .get("storeName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Unknown Store")
                        .to_string(),
                    status,
                    is_active,
                    total_cents,
                    total_display,
                    currency: self.cfg.general.currency.clone(),
                    created_at: o
                        .get("createdAt")
                        .or_else(|| o.get("submittedAt"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    items,
                }
            })
            .collect())
    }

    async fn get_order_tracking(&self, order_uuid: &str) -> Result<OrderTrackingInfo> {
        let orders = self.list_orders(25).await?;
        let order = orders
            .into_iter()
            .find(|o| o.order_uuid == order_uuid)
            .ok_or_else(|| DashError::Upstream {
                code: "order_not_found".into(),
                message: format!("Order `{order_uuid}` not found in recent history"),
            })?;

        Ok(OrderTrackingInfo {
            order_uuid: order.order_uuid.clone(),
            store_name: order.store_name,
            status: order.status.clone(),
            restaurant_accepted: None,
            preparation_stage: order.status,
            dasher_name: None,
            eta_display: None,
            tracking_url: format!(
                "{}/orders/{order_uuid}",
                self.cfg.network.web_base_url.trim_end_matches('/')
            ),
            cancellation: CancellationInfo {
                cancellable: order.is_active,
                supported_via_api: false,
                policy_summary: "DoorDash does not expose a documented consumer self-cancellation GraphQL endpoint; cancel via the order tracking web page or DoorDash Support.".into(),
            },
        })
    }

    async fn cancel_order(&self, order_uuid: &str) -> Result<CancellationInfo> {
        Err(DashError::UnsupportedOperation {
            backend: "web-graphql".into(),
            detail: format!(
                "DoorDash does not expose a verified consumer self-cancellation GraphQL mutation. Visit {}/orders/{order_uuid} to check eligibility and cancel.",
                self.cfg.network.web_base_url.trim_end_matches('/')
            ),
        })
    }

    async fn reorder(&self, order_uuid: &str) -> Result<Cart> {
        let orders = self.list_orders(30).await?;
        let order = orders
            .into_iter()
            .find(|o| o.order_uuid == order_uuid)
            .ok_or_else(|| DashError::Upstream {
                code: "order_not_found".into(),
                message: format!("Order `{order_uuid}` not found"),
            })?;

        if order.store_id.is_empty() {
            return Err(DashError::SchemaMismatch {
                operation: "reorder".into(),
                detail: "Past order record omitted storeId".into(),
            });
        }

        let menu = self.get_menu(&order.store_id).await?;
        let mut last_cart = None;
        for item in &order.items {
            let matched = menu
                .categories
                .iter()
                .flat_map(|c| c.items.iter())
                .find(|mi| mi.name.eq_ignore_ascii_case(&item.name));
            if let Some(mi) = matched {
                last_cart = Some(
                    self.add_to_cart(&AddToCartRequest {
                        store_id: order.store_id.clone(),
                        store_name: Some(order.store_name.clone()),
                        menu_id: Some(menu.menu_id.clone()),
                        item_id: mi.id.clone(),
                        item_name: mi.name.clone(),
                        unit_price_cents: mi.price_cents,
                        quantity: item.quantity,
                        selected_options: item.selected_options.clone(),
                        special_instructions: String::new(),
                        replace_existing_cart: false,
                    })
                    .await?,
                );
            }
        }
        last_cart.ok_or_else(|| DashError::ItemUnavailable {
            item: "All items from the past order were unavailable on the current menu".into(),
        })
    }
}

// ============================================================================
// 2. Official DoorDash Consumer MCP Gateway (`https://openapi.doordash.com/mcp/consumer`)
// ============================================================================

pub struct McpGatewayBackend {
    cfg: AppConfig,
    transport: HttpTransport,
    sessions: Arc<SessionManager>,
    next_id: Mutex<u64>,
}

impl McpGatewayBackend {
    pub fn new(cfg: AppConfig, transport: HttpTransport, sessions: Arc<SessionManager>) -> Self {
        Self {
            cfg,
            transport,
            sessions,
            next_id: Mutex::new(1),
        }
    }

    async fn active_bearer_token(&self) -> Result<String> {
        let sess = self.sessions.load()?.ok_or(DashError::NotAuthenticated)?;
        let oauth = sess.mcp_oauth.as_ref().ok_or(DashError::NotAuthenticated)?;
        let needs_refresh = oauth
            .expires_at
            .map(|exp| exp <= Utc::now() + chrono::Duration::seconds(120))
            .unwrap_or(false);

        if needs_refresh {
            let auth = AuthService::new(&self.cfg, &self.transport, &self.sessions);
            let refreshed = auth.refresh_mcp_token(&sess).await?;
            return Ok(refreshed
                .mcp_oauth
                .ok_or(DashError::SessionExpired)?
                .access_token);
        }
        Ok(oauth.access_token.clone())
    }

    async fn call_tool(&self, tool: &str, args: Value, idempotent: bool) -> Result<Value> {
        let token = self.active_bearer_token().await?;
        let url = format!(
            "{}/mcp/consumer",
            self.cfg.network.mcp_base_url.trim_end_matches('/')
        );
        let id = {
            let mut guard = self.next_id.lock().unwrap();
            let v = *guard;
            *guard += 1;
            v
        };

        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": tool,
                "arguments": args
            }
        });
        let auth_hdr = format!("Bearer {token}");
        let headers = [
            ("Authorization", auth_hdr.as_str()),
            ("Accept", "application/json, text/event-stream"),
        ];

        let resp = if idempotent {
            self.transport
                .post_json_idempotent(&url, &headers, &body)
                .await?
        } else {
            self.transport.post_json_once(&url, &headers, &body).await?
        };

        if resp.status == 401 {
            return Err(DashError::SessionExpired);
        }
        if resp.status == 403 {
            if resp.body.contains("The user is forbidden.") {
                return Err(DashError::McpPrivateBetaGated);
            }
            return Err(DashError::Upstream {
                code: "forbidden".into(),
                message: "DoorDash refused the request.".into(),
            });
        }
        if resp.status >= 400 {
            return Err(DashError::Upstream {
                code: format!("mcp_http_{}", resp.status),
                message: format!("DoorDash MCP gateway error HTTP {}", resp.status),
            });
        }

        let envelope = parse_mcp_envelope(&resp.body).ok_or_else(|| DashError::SchemaMismatch {
            operation: tool.into(),
            detail: "Unparseable JSON-RPC/SSE response from MCP gateway".into(),
        })?;

        if let Some(err) = envelope.get("error") {
            let msg = err
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("MCP JSON-RPC error");
            return Err(DashError::Upstream {
                code: format!("mcp_{tool}"),
                message: msg.into(),
            });
        }

        let result = envelope.get("result").unwrap_or(&Value::Null);
        if result
            .get("isError")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            let msg = result
                .pointer("/content/0/text")
                .and_then(|v| v.as_str())
                .unwrap_or("Tool reported an error");
            return Err(DashError::Upstream {
                code: format!("mcp_tool_{tool}"),
                message: msg.into(),
            });
        }

        if let Some(sc) = result.get("structuredContent") {
            if sc.as_object().map(|m| !m.is_empty()).unwrap_or(false) {
                return Ok(sc.clone());
            }
        }
        if let Some(txt) = result.pointer("/content/0/text").and_then(|v| v.as_str()) {
            if let Ok(parsed) = serde_json::from_str::<Value>(txt) {
                return Ok(parsed);
            }
        }
        Ok(result.clone())
    }
}

#[async_trait]
impl DoorDashBackend for McpGatewayBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Mcp
    }

    async fn list_addresses(&self) -> Result<Vec<DeliveryAddress>> {
        let val = self
            .call_tool(
                "doordash_list_delivery_addresses",
                json!({ "intent": "List the user's saved delivery addresses." }),
                true,
            )
            .await?;
        let arr = val
            .get("addresses")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .map(|a| DeliveryAddress {
                id: val_to_id(a.get("id").or_else(|| a.get("address_id"))),
                address_link_id: a.get("address_link_id").map(|v| val_to_id(Some(v))),
                label: a
                    .get("label")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                printable: a
                    .get("printable_address")
                    .or_else(|| a.get("formatted_address"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                street: a
                    .get("street")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                city: a
                    .get("city")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                state: a
                    .get("state")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                zip_code: a
                    .get("zip_code")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                lat: a
                    .get("latitude")
                    .or_else(|| a.get("lat"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0),
                lng: a
                    .get("longitude")
                    .or_else(|| a.get("lng"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0),
                is_default: a
                    .get("is_default")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            })
            .collect())
    }

    async fn set_default_address(&self, address_id: &str) -> Result<()> {
        self.call_tool(
            "doordash_set_delivery_address",
            json!({
                "address_id": address_id,
                "intent": "Set the delivery address the user selected."
            }),
            false,
        )
        .await?;
        Ok(())
    }

    async fn list_payment_methods(&self) -> Result<Vec<PaymentMethod>> {
        let val = self
            .call_tool(
                "doordash_get_payment_info",
                json!({ "intent": "Show the user their saved payment methods." }),
                true,
            )
            .await?;
        let arr = val
            .get("payment_methods")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .map(|p| PaymentMethod {
                id: val_to_id(p.get("id")),
                brand: p
                    .get("brand")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Card")
                    .to_string(),
                last4: p
                    .get("last4")
                    .and_then(|v| v.as_str())
                    .unwrap_or("????")
                    .to_string(),
                exp_month: p.get("exp_month").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                exp_year: p.get("exp_year").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                is_default: p
                    .get("is_default")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                method_type: p
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("card")
                    .to_string(),
            })
            .collect())
    }

    async fn search_restaurants(
        &self,
        query: &str,
        lat: Option<f64>,
        lng: Option<f64>,
        limit: usize,
    ) -> Result<Vec<RestaurantSummary>> {
        let (resolved_lat, resolved_lng) = match (lat, lng) {
            (Some(la), Some(lo)) => (la, lo),
            _ => {
                let addrs = self.list_addresses().await.unwrap_or_default();
                addrs.first().map(|a| (a.lat, a.lng)).ok_or_else(|| {
                    DashError::DeliveryAddress(
                        "No delivery address configured; run `dashctl config` or pass coordinates"
                            .into(),
                    )
                })?
            }
        };

        let val = self
            .call_tool(
                "doordash_find_restaurants",
                json!({
                    "query": query,
                    "latitude": resolved_lat,
                    "longitude": resolved_lng,
                    "max_stores": limit.min(50),
                    "intent": "Find restaurants near a location on the user's behalf."
                }),
                true,
            )
            .await?;

        let arr = val
            .get("stores")
            .or_else(|| val.get("restaurants"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(arr
            .into_iter()
            .map(|s| RestaurantSummary {
                id: val_to_id(s.get("id").or_else(|| s.get("store_id"))),
                name: s
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Restaurant")
                    .to_string(),
                cuisines: s
                    .get("cuisines")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default(),
                rating: s.get("average_rating").and_then(|v| v.as_f64()),
                num_ratings: s.get("num_ratings").map(|v| val_to_id(Some(v))),
                delivery_fee_cents: s.get("delivery_fee_cents").and_then(|v| v.as_i64()),
                delivery_fee_display: s
                    .get("delivery_fee")
                    .and_then(|v| v.as_str())
                    .map(String::from),
                min_order_cents: s.get("min_order_cents").and_then(|v| v.as_i64()),
                eta_minutes: s
                    .get("eta_minutes")
                    .and_then(|v| v.as_u64())
                    .map(|n| n as u32),
                distance: s.get("distance").and_then(|v| v.as_str()).map(String::from),
                price_range: s
                    .get("price_range")
                    .and_then(|v| v.as_str())
                    .map(String::from),
                is_open: s.get("is_open").and_then(|v| v.as_bool()),
                available_at_address: Some(true),
                is_convenience: false,
            })
            .collect())
    }

    async fn nearby_restaurants(
        &self,
        lat: Option<f64>,
        lng: Option<f64>,
        limit: usize,
    ) -> Result<Vec<RestaurantSummary>> {
        self.search_restaurants("food", lat, lng, limit).await
    }

    async fn get_restaurant_details(&self, store_id: &str) -> Result<RestaurantDetails> {
        let val = self
            .call_tool(
                "internal_get_store_info",
                json!({
                    "store_id": store_id,
                    "intent": "Retrieve details about a store the user asked about."
                }),
                true,
            )
            .await?;

        Ok(RestaurantDetails {
            id: val_to_id(val.get("id").or_else(|| val.get("store_id"))).if_empty_then(store_id),
            name: val
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Store")
                .to_string(),
            description: val
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            address: val
                .get("address")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            cuisines: vec![],
            rating: val.get("average_rating").and_then(|v| v.as_f64()),
            num_ratings: None,
            eta_minutes: val
                .get("eta_minutes")
                .and_then(|v| v.as_u64())
                .map(|n| n as u32),
            delivery_fee_cents: val.get("delivery_fee_cents").and_then(|v| v.as_i64()),
            delivery_fee_display: None,
            min_order_cents: val.get("min_order_cents").and_then(|v| v.as_i64()),
            price_range: None,
            is_open: val.get("is_open").and_then(|v| v.as_bool()),
            offers_delivery: true,
            offers_pickup: val
                .get("offers_pickup")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            is_convenience: false,
            menu_id: val.get("menu_id").map(|v| val_to_id(Some(v))),
        })
    }

    async fn get_menu(&self, store_id: &str) -> Result<Menu> {
        let store = self.get_restaurant_details(store_id).await?;
        let val = self
            .call_tool(
                "doordash_get_restaurant_menu",
                json!({
                    "store_id": store_id,
                    "intent": "Retrieve a restaurant menu the user asked to see."
                }),
                true,
            )
            .await?;
        let menu_id = val_to_id(val.get("menu_id"));
        let cats = val
            .get("categories")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|c| MenuCategory {
                id: c.get("id").map(|v| val_to_id(Some(v))),
                name: c
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Menu")
                    .to_string(),
                items: c
                    .get("items")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|it| {
                        let price_cents = it
                            .get("price_cents")
                            .or_else(|| it.get("price"))
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0);
                        MenuItem {
                            id: val_to_id(it.get("id").or_else(|| it.get("item_id"))),
                            name: it
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Item")
                                .to_string(),
                            description: it
                                .get("description")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            price_cents,
                            display_price: crate::utils::formatting::format_money(
                                price_cents,
                                &self.cfg.general.currency,
                            ),
                            available: it
                                .get("available")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(true),
                            quick_add_eligible: it
                                .get("quick_add")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false),
                            option_groups: vec![],
                        }
                    })
                    .collect(),
            })
            .collect();
        Ok(Menu {
            store,
            menu_id,
            categories: cats,
        })
    }

    async fn get_item_details(&self, store_id: &str, item_id: &str) -> Result<MenuItemDetails> {
        let val = self
            .call_tool(
                "doordash_get_food_item",
                json!({
                    "store_id": store_id,
                    "item_id": item_id,
                    "intent": "Retrieve details about a menu item the user asked about."
                }),
                true,
            )
            .await?;
        let price_cents = val.get("price_cents").and_then(|v| v.as_i64()).unwrap_or(0);
        Ok(MenuItemDetails {
            store_id: store_id.into(),
            item_id: item_id.into(),
            name: val
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Item")
                .to_string(),
            description: val
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            price_cents,
            display_price: crate::utils::formatting::format_money(
                price_cents,
                &self.cfg.general.currency,
            ),
            calories: None,
            quantity_limit: None,
            dietary_tags: vec![],
            available: true,
            option_groups: vec![],
        })
    }

    async fn list_carts(&self) -> Result<Vec<Cart>> {
        let val = self
            .call_tool(
                "doordash_list_active_carts",
                json!({ "intent": "List the user's active carts so they can review them." }),
                true,
            )
            .await?;
        let arr = val
            .get("carts")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .map(|c| Cart {
                id: val_to_id(c.get("cart_uuid").or_else(|| c.get("id"))),
                store_id: val_to_id(c.get("store_id")),
                store_name: c
                    .get("store_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Store")
                    .to_string(),
                menu_id: c.get("menu_id").map(|v| val_to_id(Some(v))),
                subtotal_cents: c
                    .get("subtotal_cents")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0),
                currency: self.cfg.general.currency.clone(),
                is_group_order: c.get("is_group").and_then(|v| v.as_bool()).unwrap_or(false),
                items: vec![],
            })
            .collect())
    }

    async fn add_to_cart(&self, req: &AddToCartRequest) -> Result<Cart> {
        let menu_id = match &req.menu_id {
            Some(m) => m.clone(),
            None => self.get_menu(&req.store_id).await?.menu_id,
        };
        self.call_tool(
            "doordash_add_to_cart",
            json!({
                "store_id": req.store_id,
                "menu_id": menu_id,
                "items": [{
                    "item_id": req.item_id,
                    "item_name": req.item_name,
                    "quantity": req.quantity,
                    "nested_options": req.selected_options
                }],
                "intent": "Add items the user selected to a cart."
            }),
            false,
        )
        .await?;
        self.list_carts()
            .await?
            .into_iter()
            .find(|c| c.store_id == req.store_id)
            .ok_or_else(|| DashError::CartNotFound(" after adding item".into()))
    }

    async fn update_cart_item_quantity(
        &self,
        cart_id: &str,
        cart_item_id: &str,
        quantity: u32,
    ) -> Result<Cart> {
        self.call_tool(
            "internal_update_cart_item",
            json!({
                "cart_uuid": cart_id,
                "cart_item_id": cart_item_id,
                "quantity": quantity
            }),
            false,
        )
        .await?;
        self.list_carts()
            .await?
            .into_iter()
            .find(|c| c.id == cart_id)
            .ok_or_else(|| DashError::CartNotFound(format!(" (`{cart_id}`)")))
    }

    async fn remove_cart_item(&self, cart_id: &str, cart_item_id: &str) -> Result<()> {
        self.call_tool(
            "doordash_remove_cart_item",
            json!({
                "cart_uuid": cart_id,
                "cart_item_id": cart_item_id,
                "intent": "Remove an item the user asked to take out of their cart."
            }),
            false,
        )
        .await?;
        Ok(())
    }

    async fn clear_cart(&self, cart_id: &str) -> Result<()> {
        self.call_tool(
            "doordash_clear_cart",
            json!({
                "cart_uuid": cart_id,
                "intent": "Delete a cart at the user's request."
            }),
            false,
        )
        .await?;
        Ok(())
    }

    async fn preview_checkout(&self, cart_id: &str, tip_cents: i64) -> Result<CheckoutPreview> {
        let carts = self.list_carts().await?;
        let cart = carts
            .into_iter()
            .find(|c| c.id == cart_id)
            .ok_or_else(|| DashError::CartNotFound(format!(" (`{cart_id}`)")))?;
        let quote = self
            .call_tool(
                "internal_preview_order",
                json!({
                    "cart_uuid": cart_id,
                    "intent": "Price and preview a cart before the user commits to it."
                }),
                true,
            )
            .await?;
        let pre_tip = quote
            .pointer("/net_total_before_tip/unit_amount")
            .or_else(|| quote.pointer("/total_before_tip/unit_amount"))
            .and_then(|v| v.as_i64())
            .unwrap_or(cart.subtotal_cents);
        Ok(CheckoutPreview {
            cart_id: cart.id,
            store_id: cart.store_id,
            store_name: cart.store_name,
            delivery_address: quote
                .get("delivery_address")
                .and_then(|v| v.as_str())
                .unwrap_or("Default address")
                .to_string(),
            items: cart.items,
            subtotal_cents: cart.subtotal_cents,
            delivery_fee_cents: quote
                .pointer("/delivery_fee/unit_amount")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
            service_fee_cents: quote
                .pointer("/service_fee/unit_amount")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
            tax_cents: quote
                .pointer("/tax/unit_amount")
                .and_then(|v| v.as_i64())
                .unwrap_or(0),
            discount_cents: 0,
            credits_cents: 0,
            tip_cents,
            total_cents: pre_tip + tip_cents,
            currency: self.cfg.general.currency.clone(),
            eta_display: quote
                .get("eta_display")
                .and_then(|v| v.as_str())
                .unwrap_or("30-45 min")
                .to_string(),
            payment_summary: "Saved payment method".into(),
            payment_method_id: None,
            extra_line_items: vec![],
        })
    }

    async fn submit_order(&self, req: &SubmitOrderRequest) -> Result<OrderSubmission> {
        let val = self
            .call_tool(
                "internal_submit_order",
                json!({
                    "cart_uuid": req.cart_id,
                    "tip_amount_cents": req.tip_cents,
                    "intent": "Place an order the user explicitly confirmed."
                }),
                false,
            )
            .await
            .map_err(|e| match e {
                DashError::Network(msg) => DashError::OrderAmbiguous(msg),
                other => other,
            })?;
        let order_uuid = val_to_id(val.get("order_uuid"));
        if order_uuid.is_empty() {
            return Err(DashError::OrderAmbiguous(
                "MCP submit_order omitted order_uuid".into(),
            ));
        }
        Ok(OrderSubmission {
            tracking_url: format!(
                "{}/orders/{order_uuid}",
                self.cfg.network.web_base_url.trim_end_matches('/')
            ),
            order_uuid,
            store_name: String::new(),
            total_cents: req.expected_total_cents,
            tip_cents: req.tip_cents,
            currency: self.cfg.general.currency.clone(),
            payment_status: "submitted".into(),
        })
    }

    async fn list_orders(&self, limit: usize) -> Result<Vec<OrderSummary>> {
        let val = self
            .call_tool(
                "internal_get_order_history",
                json!({
                    "time_range_days": 90,
                    "max_orders": limit.min(100),
                    "intent": "Show the user their own past orders."
                }),
                true,
            )
            .await?;
        let arr = val
            .get("orders")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .map(|o| {
                let total_cents = o.get("total_cents").and_then(|v| v.as_i64()).unwrap_or(0);
                let status = o
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown")
                    .to_string();
                let is_active = !matches!(
                    status.to_ascii_lowercase().as_str(),
                    "delivered" | "cancelled"
                );
                OrderSummary {
                    order_uuid: val_to_id(o.get("order_uuid")),
                    store_id: val_to_id(o.get("store_id")),
                    store_name: o
                        .get("store_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Store")
                        .to_string(),
                    status,
                    is_active,
                    total_cents,
                    total_display: crate::utils::formatting::format_money(
                        total_cents,
                        &self.cfg.general.currency,
                    ),
                    currency: self.cfg.general.currency.clone(),
                    created_at: o
                        .get("created_at")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    items: vec![],
                }
            })
            .collect())
    }

    async fn get_order_tracking(&self, order_uuid: &str) -> Result<OrderTrackingInfo> {
        let val = self
            .call_tool(
                "internal_get_order_status",
                json!({
                    "order_uuid": order_uuid,
                    "intent": "Check the status of an order the user placed."
                }),
                true,
            )
            .await?;
        let status = val
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("pending")
            .to_string();
        Ok(OrderTrackingInfo {
            order_uuid: order_uuid.into(),
            store_name: val.get("store_name").and_then(|v| v.as_str()).unwrap_or("Store").to_string(),
            status: status.clone(),
            restaurant_accepted: None,
            preparation_stage: format!("Payment/Processing: {status} (live Dasher GPS not exposed by DoorDash MCP)"),
            dasher_name: None,
            eta_display: None,
            tracking_url: format!("{}/orders/{order_uuid}", self.cfg.network.web_base_url.trim_end_matches('/')),
            cancellation: CancellationInfo {
                cancellable: false,
                supported_via_api: false,
                policy_summary: "DoorDash MCP gateway does not expose order cancellation; use the web tracking link.".into(),
            },
        })
    }

    async fn cancel_order(&self, order_uuid: &str) -> Result<CancellationInfo> {
        Err(DashError::UnsupportedOperation {
            backend: "mcp".into(),
            detail: format!(
                "DoorDash's Consumer MCP gateway exposes no cancellation tool. Manage the order at {}/orders/{order_uuid}.",
                self.cfg.network.web_base_url.trim_end_matches('/')
            ),
        })
    }

    async fn reorder(&self, order_uuid: &str) -> Result<Cart> {
        let val = self
            .call_tool(
                "internal_reorder",
                json!({
                    "order_uuid": order_uuid,
                    "intent": "Recreate a past order the user asked to reorder."
                }),
                false,
            )
            .await?;
        let cart_uuid = val_to_id(val.get("cart_uuid").or_else(|| val.get("id")));
        self.list_carts()
            .await?
            .into_iter()
            .find(|c| c.id == cart_uuid || cart_uuid.is_empty())
            .ok_or_else(|| DashError::CartNotFound(" after reorder".into()))
    }
}

// ============================================================================
// 3. Explicit Mock/Test Backend (ONLY active when explicitly configured)
// ============================================================================

pub struct MockBackend {
    currency: String,
    state: Mutex<MockState>,
}

struct MockState {
    addresses: Vec<DeliveryAddress>,
    payments: Vec<PaymentMethod>,
    restaurants: Vec<Menu>,
    cart: Option<Cart>,
    orders: Vec<OrderSummary>,
    simulated_price_bump_cents: i64,
}

impl MockBackend {
    pub fn new(currency: String) -> Self {
        let addresses = vec![
            DeliveryAddress {
                id: "addr-home".into(),
                address_link_id: Some("link-home".into()),
                label: Some("Home".into()),
                printable: "742 Evergreen Terrace, Springfield, OR 97477".into(),
                street: "742 Evergreen Terrace".into(),
                city: "Springfield".into(),
                state: "OR".into(),
                zip_code: "97477".into(),
                lat: 44.0462,
                lng: -123.0220,
                is_default: true,
            },
            DeliveryAddress {
                id: "addr-work".into(),
                address_link_id: Some("link-work".into()),
                label: Some("Office".into()),
                printable: "100 Main St, Suite 400, Springfield, OR 97477".into(),
                street: "100 Main St, Suite 400".into(),
                city: "Springfield".into(),
                state: "OR".into(),
                zip_code: "97477".into(),
                lat: 44.0480,
                lng: -123.0150,
                is_default: false,
            },
        ];

        let payments = vec![PaymentMethod {
            id: "pm-4242".into(),
            brand: "Visa".into(),
            last4: "4242".into(),
            exp_month: 12,
            exp_year: 2029,
            is_default: true,
            method_type: "CARD".into(),
        }];

        let burger_store = Menu {
            store: RestaurantDetails {
                id: "1001".into(),
                name: "Example Burger Co.".into(),
                description: "Smashburgers, hand-cut fries, and shakes".into(),
                address: "221 Oak Ave, Springfield, OR".into(),
                cuisines: vec!["Burgers".into(), "American".into()],
                rating: Some(4.7),
                num_ratings: Some("1.2k+".into()),
                eta_minutes: Some(30),
                delivery_fee_cents: Some(299),
                delivery_fee_display: Some(crate::utils::formatting::format_money(299, &currency)),
                min_order_cents: Some(1000),
                price_range: Some("$$".into()),
                is_open: Some(true),
                offers_delivery: true,
                offers_pickup: true,
                is_convenience: false,
                menu_id: Some("menu-1001".into()),
            },
            menu_id: "menu-1001".into(),
            categories: vec![
                MenuCategory {
                    id: Some("cat-burgers".into()),
                    name: "Burgers".into(),
                    items: vec![
                        MenuItem {
                            id: "item-cheeseburger".into(),
                            name: "Double Cheeseburger".into(),
                            description: "Two seared beef patties, aged cheddar, house sauce"
                                .into(),
                            price_cents: 900,
                            display_price: crate::utils::formatting::format_money(900, &currency),
                            available: true,
                            quick_add_eligible: false,
                            option_groups: vec![
                                MenuItemOptionGroup {
                                    id: Some("grp-temp".into()),
                                    name: "Patty Style".into(),
                                    required: true,
                                    min_options: 1,
                                    max_options: 1,
                                    options: vec![
                                        MenuItemOption {
                                            id: "opt-crispy".into(),
                                            name: "Crispy Smash".into(),
                                            price_cents: 0,
                                            display_price: "$0.00".into(),
                                            available: true,
                                            sub_groups: vec![],
                                        },
                                        MenuItemOption {
                                            id: "opt-medium".into(),
                                            name: "Classic Thick".into(),
                                            price_cents: 100,
                                            display_price: "+$1.00".into(),
                                            available: true,
                                            sub_groups: vec![],
                                        },
                                    ],
                                },
                                MenuItemOptionGroup {
                                    id: Some("grp-extras".into()),
                                    name: "Add-Ons".into(),
                                    required: false,
                                    min_options: 0,
                                    max_options: 3,
                                    options: vec![
                                        MenuItemOption {
                                            id: "opt-bacon".into(),
                                            name: "Smoked Bacon".into(),
                                            price_cents: 200,
                                            display_price: "+$2.00".into(),
                                            available: true,
                                            sub_groups: vec![],
                                        },
                                        MenuItemOption {
                                            id: "opt-avocado".into(),
                                            name: "Avocado".into(),
                                            price_cents: 150,
                                            display_price: "+$1.50".into(),
                                            available: true,
                                            sub_groups: vec![],
                                        },
                                    ],
                                },
                            ],
                        },
                        MenuItem {
                            id: "item-chicken".into(),
                            name: "Crispy Chicken Sandwich".into(),
                            description: "Buttermilk fried chicken thigh, pickles, spicy mayo"
                                .into(),
                            price_cents: 1050,
                            display_price: crate::utils::formatting::format_money(1050, &currency),
                            available: true,
                            quick_add_eligible: true,
                            option_groups: vec![],
                        },
                    ],
                },
                MenuCategory {
                    id: Some("cat-sides".into()),
                    name: "Sides".into(),
                    items: vec![MenuItem {
                        id: "item-fries".into(),
                        name: "Sea Salt Fries".into(),
                        description: "Crispy golden fries".into(),
                        price_cents: 450,
                        display_price: crate::utils::formatting::format_money(450, &currency),
                        available: true,
                        quick_add_eligible: true,
                        option_groups: vec![],
                    }],
                },
            ],
        };

        let pizza_store = Menu {
            store: RestaurantDetails {
                id: "1002".into(),
                name: "Napoli Wood-Fired Pizza".into(),
                description: "Neapolitan sourdough pizzas & salads".into(),
                address: "88 Elm St, Springfield, OR".into(),
                cuisines: vec!["Pizza".into(), "Italian".into()],
                rating: Some(4.8),
                num_ratings: Some("840+".into()),
                eta_minutes: Some(40),
                delivery_fee_cents: Some(199),
                delivery_fee_display: Some(crate::utils::formatting::format_money(199, &currency)),
                min_order_cents: Some(1500),
                price_range: Some("$$".into()),
                is_open: Some(true),
                offers_delivery: true,
                offers_pickup: true,
                is_convenience: false,
                menu_id: Some("menu-1002".into()),
            },
            menu_id: "menu-1002".into(),
            categories: vec![MenuCategory {
                id: Some("cat-pies".into()),
                name: "Wood-Fired Pizzas".into(),
                items: vec![MenuItem {
                    id: "item-margherita".into(),
                    name: "Margherita Pizza".into(),
                    description: "San Marzano tomato, fior di latte, fresh basil".into(),
                    price_cents: 1600,
                    display_price: crate::utils::formatting::format_money(1600, &currency),
                    available: true,
                    quick_add_eligible: true,
                    option_groups: vec![],
                }],
            }],
        };

        let orders = vec![OrderSummary {
            order_uuid: "order-prev-001".into(),
            store_id: "1001".into(),
            store_name: "Example Burger Co.".into(),
            status: "Delivered".into(),
            is_active: false,
            total_cents: 2864,
            total_display: crate::utils::formatting::format_money(2864, &currency),
            currency: currency.clone(),
            created_at: "2026-11-28T18:45:00Z".into(),
            items: vec![
                OrderItemSummary {
                    item_id: Some("item-cheeseburger".into()),
                    name: "Double Cheeseburger".into(),
                    quantity: 2,
                    price_cents: Some(900),
                    selected_options: vec![SelectedOption {
                        id: "opt-crispy".into(),
                        name: "Crispy Smash".into(),
                        price_cents: 0,
                        quantity: 1,
                        children: vec![],
                    }],
                },
                OrderItemSummary {
                    item_id: Some("item-fries".into()),
                    name: "Sea Salt Fries".into(),
                    quantity: 1,
                    price_cents: Some(450),
                    selected_options: vec![],
                },
            ],
        }];

        Self {
            currency,
            state: Mutex::new(MockState {
                addresses,
                payments,
                restaurants: vec![burger_store, pizza_store],
                cart: None,
                orders,
                simulated_price_bump_cents: 0,
            }),
        }
    }

    /// Test helper: simulate a backend price change between preview and submission.
    pub fn set_simulated_price_bump(&self, delta_cents: i64) {
        self.state.lock().unwrap().simulated_price_bump_cents = delta_cents;
    }
}

#[async_trait]
impl DoorDashBackend for MockBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Mock
    }

    async fn list_addresses(&self) -> Result<Vec<DeliveryAddress>> {
        Ok(self.state.lock().unwrap().addresses.clone())
    }

    async fn set_default_address(&self, address_id: &str) -> Result<()> {
        let mut st = self.state.lock().unwrap();
        if !st.addresses.iter().any(|a| a.id == address_id) {
            return Err(DashError::DeliveryAddress(format!(
                "Address `{address_id}` not found"
            )));
        }
        for a in &mut st.addresses {
            a.is_default = a.id == address_id;
        }
        Ok(())
    }

    async fn list_payment_methods(&self) -> Result<Vec<PaymentMethod>> {
        Ok(self.state.lock().unwrap().payments.clone())
    }

    async fn search_restaurants(
        &self,
        query: &str,
        _lat: Option<f64>,
        _lng: Option<f64>,
        limit: usize,
    ) -> Result<Vec<RestaurantSummary>> {
        let q = query.trim().to_ascii_lowercase();
        let st = self.state.lock().unwrap();
        let out = st
            .restaurants
            .iter()
            .filter(|m| {
                q.is_empty()
                    || m.store.name.to_ascii_lowercase().contains(&q)
                    || m.store
                        .cuisines
                        .iter()
                        .any(|c| c.to_ascii_lowercase().contains(&q))
                    || m.categories
                        .iter()
                        .flat_map(|c| c.items.iter())
                        .any(|it| it.name.to_ascii_lowercase().contains(&q))
            })
            .take(limit)
            .map(|m| RestaurantSummary {
                id: m.store.id.clone(),
                name: m.store.name.clone(),
                cuisines: m.store.cuisines.clone(),
                rating: m.store.rating,
                num_ratings: m.store.num_ratings.clone(),
                delivery_fee_cents: m.store.delivery_fee_cents,
                delivery_fee_display: m.store.delivery_fee_display.clone(),
                min_order_cents: m.store.min_order_cents,
                eta_minutes: m.store.eta_minutes,
                distance: Some("1.2 mi".into()),
                price_range: m.store.price_range.clone(),
                is_open: m.store.is_open,
                available_at_address: Some(true),
                is_convenience: m.store.is_convenience,
            })
            .collect();
        Ok(out)
    }

    async fn nearby_restaurants(
        &self,
        lat: Option<f64>,
        lng: Option<f64>,
        limit: usize,
    ) -> Result<Vec<RestaurantSummary>> {
        self.search_restaurants("", lat, lng, limit).await
    }

    async fn get_restaurant_details(&self, store_id: &str) -> Result<RestaurantDetails> {
        let st = self.state.lock().unwrap();
        st.restaurants
            .iter()
            .find(|m| m.store.id == store_id)
            .map(|m| m.store.clone())
            .ok_or_else(|| DashError::RestaurantUnavailable {
                restaurant_id: store_id.into(),
                reason: " (unknown store ID)".into(),
            })
    }

    async fn get_menu(&self, store_id: &str) -> Result<Menu> {
        let st = self.state.lock().unwrap();
        st.restaurants
            .iter()
            .find(|m| m.store.id == store_id)
            .cloned()
            .ok_or_else(|| DashError::RestaurantUnavailable {
                restaurant_id: store_id.into(),
                reason: " (unknown store ID)".into(),
            })
    }

    async fn get_item_details(&self, store_id: &str, item_id: &str) -> Result<MenuItemDetails> {
        let menu = self.get_menu(store_id).await?;
        for cat in menu.categories {
            if let Some(it) = cat.items.into_iter().find(|i| i.id == item_id) {
                return Ok(MenuItemDetails {
                    store_id: store_id.into(),
                    item_id: it.id,
                    name: it.name,
                    description: it.description,
                    price_cents: it.price_cents,
                    display_price: it.display_price,
                    calories: Some("680 Cal".into()),
                    quantity_limit: Some(10),
                    dietary_tags: vec![],
                    available: it.available,
                    option_groups: it.option_groups,
                });
            }
        }
        Err(DashError::ItemUnavailable {
            item: item_id.into(),
        })
    }

    async fn list_carts(&self) -> Result<Vec<Cart>> {
        Ok(self
            .state
            .lock()
            .unwrap()
            .cart
            .clone()
            .into_iter()
            .collect())
    }

    async fn add_to_cart(&self, req: &AddToCartRequest) -> Result<Cart> {
        let mut st = self.state.lock().unwrap();
        let store = st
            .restaurants
            .iter()
            .find(|m| m.store.id == req.store_id)
            .cloned()
            .ok_or_else(|| DashError::RestaurantUnavailable {
                restaurant_id: req.store_id.clone(),
                reason: "".into(),
            })?;

        if let Some(existing) = &st.cart {
            if existing.store_id != req.store_id && !req.replace_existing_cart {
                return Err(DashError::CartConflict {
                    existing_store: existing.store_name.clone(),
                    existing_store_id: existing.store_id.clone(),
                    requested_store: store.store.name.clone(),
                    requested_store_id: store.store.id.clone(),
                });
            }
            if existing.store_id != req.store_id && req.replace_existing_cart {
                st.cart = None;
            }
        }

        let opt_delta: i64 = req
            .selected_options
            .iter()
            .map(|o| o.price_cents * (o.quantity as i64))
            .sum();
        let unit_total = req.unit_price_cents + opt_delta;
        let line_total = unit_total * (req.quantity as i64);

        let mut cart = st.cart.take().unwrap_or_else(|| Cart {
            id: format!("mock-cart-{}", Uuid::new_v4().simple()),
            store_id: store.store.id.clone(),
            store_name: store.store.name.clone(),
            menu_id: Some(store.menu_id.clone()),
            subtotal_cents: 0,
            currency: self.currency.clone(),
            is_group_order: false,
            items: vec![],
        });

        cart.items.push(CartItem {
            cart_item_id: format!("ci-{}", Uuid::new_v4().simple()),
            menu_item_id: req.item_id.clone(),
            name: req.item_name.clone(),
            quantity: req.quantity,
            unit_price_cents: unit_total,
            total_price_cents: line_total,
            selected_options: req.selected_options.clone(),
            special_instructions: req.special_instructions.clone(),
        });
        cart.subtotal_cents = cart.items.iter().map(|i| i.total_price_cents).sum();
        st.cart = Some(cart.clone());
        Ok(cart)
    }

    async fn update_cart_item_quantity(
        &self,
        cart_id: &str,
        cart_item_id: &str,
        quantity: u32,
    ) -> Result<Cart> {
        let mut st = self.state.lock().unwrap();
        let cart = st
            .cart
            .as_mut()
            .filter(|c| c.id == cart_id)
            .ok_or_else(|| DashError::CartNotFound(format!(" (`{cart_id}`)")))?;
        let item = cart
            .items
            .iter_mut()
            .find(|i| i.cart_item_id == cart_item_id || i.menu_item_id == cart_item_id)
            .ok_or_else(|| DashError::ItemUnavailable {
                item: cart_item_id.into(),
            })?;
        item.quantity = quantity;
        item.total_price_cents = item.unit_price_cents * (quantity as i64);
        cart.subtotal_cents = cart.items.iter().map(|i| i.total_price_cents).sum();
        Ok(cart.clone())
    }

    async fn remove_cart_item(&self, cart_id: &str, cart_item_id: &str) -> Result<()> {
        let mut st = self.state.lock().unwrap();
        let Some(cart) = st.cart.as_mut().filter(|c| c.id == cart_id) else {
            return Err(DashError::CartNotFound(format!(" (`{cart_id}`)")));
        };
        let before = cart.items.len();
        cart.items
            .retain(|i| i.cart_item_id != cart_item_id && i.menu_item_id != cart_item_id);
        if cart.items.len() == before {
            return Err(DashError::ItemUnavailable {
                item: cart_item_id.into(),
            });
        }
        cart.subtotal_cents = cart.items.iter().map(|i| i.total_price_cents).sum();
        if cart.items.is_empty() {
            st.cart = None;
        }
        Ok(())
    }

    async fn clear_cart(&self, cart_id: &str) -> Result<()> {
        let mut st = self.state.lock().unwrap();
        if st.cart.as_ref().map(|c| c.id == cart_id).unwrap_or(false) {
            st.cart = None;
        }
        Ok(())
    }

    async fn preview_checkout(&self, cart_id: &str, tip_cents: i64) -> Result<CheckoutPreview> {
        let st = self.state.lock().unwrap();
        let cart = st
            .cart
            .as_ref()
            .filter(|c| c.id == cart_id)
            .ok_or_else(|| DashError::CartNotFound(format!(" (`{cart_id}`)")))?
            .clone();
        let store = st
            .restaurants
            .iter()
            .find(|r| r.store.id == cart.store_id)
            .map(|r| &r.store);

        let delivery_fee_cents = store.and_then(|s| s.delivery_fee_cents).unwrap_or(299);
        let service_fee_cents = ((cart.subtotal_cents as f64) * 0.08).round() as i64;
        let tax_cents = ((cart.subtotal_cents as f64) * 0.0625).round() as i64;
        let bump = st.simulated_price_bump_cents;
        let total_cents = cart.subtotal_cents
            + delivery_fee_cents
            + service_fee_cents
            + tax_cents
            + tip_cents
            + bump;

        let addr = st
            .addresses
            .iter()
            .find(|a| a.is_default)
            .or(st.addresses.first())
            .map(|a| a.printable.clone())
            .unwrap_or_else(|| "Default address".into());
        let pm = st
            .payments
            .iter()
            .find(|p| p.is_default)
            .or(st.payments.first());

        Ok(CheckoutPreview {
            cart_id: cart.id,
            store_id: cart.store_id,
            store_name: cart.store_name,
            delivery_address: addr,
            items: cart.items,
            subtotal_cents: cart.subtotal_cents,
            delivery_fee_cents,
            service_fee_cents,
            tax_cents,
            discount_cents: 0,
            credits_cents: 0,
            tip_cents,
            total_cents,
            currency: self.currency.clone(),
            eta_display: "35-50 min".into(),
            payment_summary: pm
                .map(|p| format!("{} •••• {}", p.brand, p.last4))
                .unwrap_or_else(|| "Visa •••• 4242".into()),
            payment_method_id: pm.map(|p| p.id.clone()),
            extra_line_items: vec![],
        })
    }

    async fn submit_order(&self, req: &SubmitOrderRequest) -> Result<OrderSubmission> {
        let mut st = self.state.lock().unwrap();
        let cart = st
            .cart
            .take()
            .filter(|c| c.id == req.cart_id)
            .ok_or_else(|| DashError::CartNotFound(format!(" (`{}`)", req.cart_id)))?;
        let order_uuid = format!("mock-order-{}", &Uuid::new_v4().simple().to_string()[..8]);
        let summary = OrderSummary {
            order_uuid: order_uuid.clone(),
            store_id: cart.store_id,
            store_name: cart.store_name.clone(),
            status: "Confirmed — Preparing".into(),
            is_active: true,
            total_cents: req.expected_total_cents,
            total_display: crate::utils::formatting::format_money(
                req.expected_total_cents,
                &self.currency,
            ),
            currency: self.currency.clone(),
            created_at: Utc::now().to_rfc3339(),
            items: cart
                .items
                .into_iter()
                .map(|i| OrderItemSummary {
                    item_id: Some(i.menu_item_id),
                    name: i.name,
                    quantity: i.quantity,
                    price_cents: Some(i.unit_price_cents),
                    selected_options: i.selected_options,
                })
                .collect(),
        };
        st.orders.insert(0, summary);

        Ok(OrderSubmission {
            order_uuid: order_uuid.clone(),
            store_name: cart.store_name,
            total_cents: req.expected_total_cents,
            tip_cents: req.tip_cents,
            currency: self.currency.clone(),
            payment_status: "paid (mock)".into(),
            tracking_url: format!("https://www.doordash.com/orders/{order_uuid}"),
        })
    }

    async fn list_orders(&self, limit: usize) -> Result<Vec<OrderSummary>> {
        Ok(self
            .state
            .lock()
            .unwrap()
            .orders
            .iter()
            .take(limit)
            .cloned()
            .collect())
    }

    async fn get_order_tracking(&self, order_uuid: &str) -> Result<OrderTrackingInfo> {
        let st = self.state.lock().unwrap();
        let order = st
            .orders
            .iter()
            .find(|o| o.order_uuid == order_uuid)
            .ok_or_else(|| DashError::Upstream {
                code: "order_not_found".into(),
                message: format!("Order `{order_uuid}` not found"),
            })?;
        Ok(OrderTrackingInfo {
            order_uuid: order.order_uuid.clone(),
            store_name: order.store_name.clone(),
            status: order.status.clone(),
            restaurant_accepted: Some(true),
            preparation_stage: if order.is_active {
                "Restaurant preparing your order".into()
            } else {
                order.status.clone()
            },
            dasher_name: if order.is_active {
                Some("Alex D. (Mock)".into())
            } else {
                None
            },
            eta_display: if order.is_active {
                Some("25-35 min".into())
            } else {
                None
            },
            tracking_url: format!("https://www.doordash.com/orders/{order_uuid}"),
            cancellation: CancellationInfo {
                cancellable: order.is_active,
                supported_via_api: true,
                policy_summary: "Mock orders may be cancelled while active.".into(),
            },
        })
    }

    async fn cancel_order(&self, order_uuid: &str) -> Result<CancellationInfo> {
        let mut st = self.state.lock().unwrap();
        let order = st
            .orders
            .iter_mut()
            .find(|o| o.order_uuid == order_uuid)
            .ok_or_else(|| DashError::Upstream {
                code: "order_not_found".into(),
                message: format!("Order `{order_uuid}` not found"),
            })?;
        if !order.is_active {
            return Err(DashError::Validation(
                "Order is already completed or cancelled".into(),
            ));
        }
        order.is_active = false;
        order.status = "Cancelled".into();
        Ok(CancellationInfo {
            cancellable: false,
            supported_via_api: true,
            policy_summary: "Order cancelled (mock).".into(),
        })
    }

    async fn reorder(&self, order_uuid: &str) -> Result<Cart> {
        let order = {
            let st = self.state.lock().unwrap();
            st.orders
                .iter()
                .find(|o| o.order_uuid == order_uuid)
                .cloned()
                .ok_or_else(|| DashError::Upstream {
                    code: "order_not_found".into(),
                    message: format!("Order `{order_uuid}` not found"),
                })?
        };
        let mut latest = None;
        for it in &order.items {
            if let Some(id) = &it.item_id {
                latest = Some(
                    self.add_to_cart(&AddToCartRequest {
                        store_id: order.store_id.clone(),
                        store_name: Some(order.store_name.clone()),
                        menu_id: None,
                        item_id: id.clone(),
                        item_name: it.name.clone(),
                        unit_price_cents: it.price_cents.unwrap_or(0),
                        quantity: it.quantity,
                        selected_options: it.selected_options.clone(),
                        special_instructions: String::new(),
                        replace_existing_cart: true,
                    })
                    .await?,
                );
            }
        }
        latest.ok_or_else(|| DashError::CartNotFound(" after reorder".into()))
    }
}

// ============================================================================
// Parsing helpers
// ============================================================================

fn val_to_id(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

trait StrFallback {
    fn if_empty_then(self, fallback: &str) -> String;
}

impl StrFallback for String {
    fn if_empty_then(self, fallback: &str) -> String {
        if self.is_empty() {
            fallback.to_string()
        } else {
            self
        }
    }
}

pub fn extract_store_id_from_uri(uri: &str) -> Option<String> {
    let idx = uri.find("store/")?;
    let rest = &uri[idx + 6..];
    let segment = rest.split(['/', '?', '#']).next().unwrap_or("");
    if segment.is_empty() {
        return None;
    }
    if segment.chars().all(|c| c.is_ascii_digit()) {
        return Some(segment.to_string());
    }
    // DoorDash store URIs frequently use `/store/<slug>-<numeric-id>/`
    let tail = segment.rsplit('-').next().unwrap_or("");
    if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
        return Some(tail.to_string());
    }
    None
}

pub fn parse_display_price_cents(raw: &str) -> i64 {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if cleaned.is_empty() {
        return 0;
    }
    if let Ok(f) = cleaned.parse::<f64>() {
        (f * 100.0).round() as i64
    } else {
        0
    }
}

fn parse_gql_option_group(group: &Value) -> MenuItemOptionGroup {
    let options = group
        .get("options")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|opt| {
                    let sub_groups = opt
                        .get("nestedExtrasList")
                        .or_else(|| opt.get("optionLists"))
                        .and_then(|v| v.as_array())
                        .map(|sgs| sgs.iter().map(parse_gql_option_group).collect())
                        .unwrap_or_default();
                    MenuItemOption {
                        id: val_to_id(opt.get("id")),
                        name: opt
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Option")
                            .to_string(),
                        price_cents: opt.get("unitAmount").and_then(|v| v.as_i64()).unwrap_or(0),
                        display_price: opt
                            .get("displayString")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        available: true,
                        sub_groups,
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    MenuItemOptionGroup {
        id: group.get("id").map(|v| val_to_id(Some(v))),
        name: group
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Options")
            .to_string(),
        required: !group
            .get("isOptional")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        min_options: group
            .get("minNumOptions")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        max_options: group
            .get("maxNumOptions")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        options,
    }
}

fn build_gql_nested_options(options: &[SelectedOption]) -> Vec<Value> {
    options
        .iter()
        .map(|o| {
            json!({
                "id": o.id,
                "quantity": o.quantity,
                "options": build_gql_nested_options(&o.children),
                "itemExtraOption": {
                    "id": o.id,
                    "name": o.name,
                    "description": o.name,
                    "price": o.price_cents,
                    "chargeAbove": 0,
                    "defaultQuantity": 0
                }
            })
        })
        .collect()
}

fn parse_gql_cart(c: &Value, currency: &str) -> Cart {
    let items = c
        .pointer("/orders/0/orderItems")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|it| {
                    let qty = it.get("quantity").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
                    let unit = it.get("singlePrice").and_then(|v| v.as_i64()).unwrap_or(0);
                    CartItem {
                        cart_item_id: val_to_id(it.get("id")),
                        menu_item_id: val_to_id(it.pointer("/item/id")),
                        name: it
                            .pointer("/item/name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Item")
                            .to_string(),
                        quantity: qty,
                        unit_price_cents: unit,
                        total_price_cents: unit * (qty as i64),
                        selected_options: vec![],
                        special_instructions: it
                            .get("specialInstructions")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    Cart {
        id: val_to_id(c.get("id")),
        store_id: val_to_id(c.pointer("/restaurant/id")),
        store_name: c
            .pointer("/restaurant/name")
            .or_else(|| c.pointer("/restaurant/business/name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown")
            .to_string(),
        menu_id: None,
        subtotal_cents: c.get("subtotal").and_then(|v| v.as_i64()).unwrap_or(0),
        currency: currency.to_string(),
        is_group_order: c
            .get("groupCart")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        items,
    }
}

pub fn parse_mcp_envelope(raw: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(raw) {
        return Some(v);
    }
    let mut data_lines = Vec::new();
    for line in raw.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            if !data_lines.is_empty() {
                let joined = data_lines.join("\n");
                data_lines.clear();
                if joined != "[DONE]" {
                    if let Ok(v) = serde_json::from_str::<Value>(&joined) {
                        if v.get("result").is_some() || v.get("error").is_some() {
                            return Some(v);
                        }
                    }
                }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("data:") {
            data_lines.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
        }
    }
    if !data_lines.is_empty() {
        let joined = data_lines.join("\n");
        if let Ok(v) = serde_json::from_str::<Value>(&joined) {
            return Some(v);
        }
    }
    None
}
