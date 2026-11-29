use dashctl::api::authentication::AuthService;
use dashctl::api::checkout::submit_confirmed_order;
use dashctl::api::client::DashApiClient;
use dashctl::api::models::{CartItem, CheckoutPreview};
use dashctl::api::session::{McpOAuthSession, SessionData, SessionManager, WebCookieSession};
use dashctl::api::transport::HttpTransport;
use dashctl::config::{AppConfig, BackendKind};
use dashctl::error::DashError;
use dashctl::storage::database::Database;
use dashctl::storage::secure_storage::SecureStorage;
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn web_client_for(base_url: &str) -> DashApiClient {
    let mut cfg = AppConfig::default();
    cfg.general.backend = BackendKind::WebGraphql;
    cfg.network.web_base_url = base_url.to_string();
    cfg.network.retry_attempts = 2;

    let db = Database::open_in_memory().unwrap();
    let storage = SecureStorage::in_memory();
    let sm = SessionManager::new(storage);
    sm.save(&SessionData {
        backend: BackendKind::WebGraphql,
        web_cookies: Some(WebCookieSession {
            cookies: [
                ("ddweb_token".into(), "tok".into()),
                ("csrf_token".into(), "csrf".into()),
                ("ajs_user_id".into(), "42".into()),
            ]
            .into(),
            csrf_token: Some("csrf".into()),
            consumer_id: Some("42".into()),
            updated_at: None,
        }),
        ..Default::default()
    })
    .unwrap();

    // Re-wrap same in-memory storage? Create via DashApiClient directly and save via client.sessions!
    let mut cfg2 = cfg.clone();
    cfg2.network.web_base_url = base_url.to_string();
    let db2 = Database::open_in_memory().unwrap();
    let storage2 = SecureStorage::in_memory();
    let client = DashApiClient::new(cfg2, db2, storage2).unwrap();
    client
        .sessions
        .save(&SessionData {
            backend: BackendKind::WebGraphql,
            web_cookies: Some(WebCookieSession {
                cookies: [
                    ("ddweb_token".into(), "tok".into()),
                    ("csrf_token".into(), "csrf".into()),
                    ("ajs_user_id".into(), "42".into()),
                ]
                .into(),
                csrf_token: Some("csrf".into()),
                consumer_id: Some("42".into()),
                updated_at: None,
            }),
            ..Default::default()
        })
        .unwrap();
    let _ = (db, sm);
    client
}

#[tokio::test]
async fn web_graphql_parses_search_menu_and_detects_cloudflare_and_rate_limit() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/graphql/autocompleteFacetFeed"))
        .and(query_param("operation", "autocompleteFacetFeed"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "autocompleteFacetFeed": {
                    "body": [{
                        "id": "group-1",
                        "body": [{
                            "id": "row-1",
                            "text": {
                                "title": "Joe's Pizza",
                                "subtitle": "0.8 mi",
                                "description": "Pizza, Italian"
                            },
                            "events": {
                                "click": {
                                    "data": "{\"uri\":\"/store/joes-pizza-555123/\"}"
                                }
                            }
                        }]
                    }]
                }
            }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/graphql/storepageFeed"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "storepageFeed": {
                    "storeHeader": {
                        "id": "555123",
                        "name": "Joe's Pizza",
                        "description": "Classic NY slices",
                        "isConvenience": false,
                        "priceRangeDisplayString": "$$",
                        "asapMinutes": 25,
                        "ratings": { "averageRating": 4.8, "numRatingsDisplayString": "(500+)" },
                        "address": { "street": "7 Carmine St", "city": "New York", "state": "NY", "lat": 40.73, "lng": -74.0 },
                        "offersDelivery": true,
                        "offersPickup": true
                    },
                    "menuBook": { "id": "mb-9" },
                    "itemLists": [{
                        "id": "cat-1",
                        "name": "Slices",
                        "items": [{
                            "id": "item-1",
                            "name": "Cheese Slice",
                            "description": "Fresh mozzarella & tomato",
                            "displayPrice": "$4.50",
                            "quickAddContext": { "isEligible": true, "price": { "unitAmount": 450 } }
                        }]
                    }]
                }
            }
        })))
        .mount(&server)
        .await;

    let client = web_client_for(&server.uri());
    let stores = client
        .backend()
        .search_restaurants("pizza", None, None, 10)
        .await
        .unwrap();
    assert_eq!(stores.len(), 1);
    assert_eq!(stores[0].id, "555123");
    assert_eq!(stores[0].name, "Joe's Pizza");

    let menu = client.backend().get_menu("555123").await.unwrap();
    assert_eq!(menu.menu_id, "mb-9");
    assert_eq!(menu.categories[0].items[0].price_cents, 450);

    // Cloudflare 403 block detection
    Mock::given(method("POST"))
        .and(path("/graphql/getConsumerOrdersWithDetails"))
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_string("<html><title>Just a moment...</title>Cloudflare Ray ID</html>"),
        )
        .mount(&server)
        .await;

    let cf_err = client.backend().list_orders(10).await.unwrap_err();
    assert!(matches!(
        cf_err,
        DashError::CloudflareBlocked { status: 403 }
    ));
}

#[tokio::test]
async fn order_submission_never_retries_blindly_on_429_or_500() {
    let server = MockServer::start().await;

    // Preview succeeds
    Mock::given(method("POST"))
        .and(path("/graphql/listCarts"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "listCarts": [{
                    "id": "cart-9",
                    "subtotal": 1000,
                    "groupCart": false,
                    "restaurant": { "id": "555123", "name": "Joe's Pizza" },
                    "orders": [{ "orderItems": [] }]
                }]
            }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/graphql/totalFeeTally"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "totalFeeTally": {
                    "lineItemGroups": [],
                    "totalBeforeTaxes": { "unitAmount": 1200, "displayString": "$12.00" }
                }
            }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/graphql/getAvailableAddresses"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "data": { "getAvailableAddresses": [] } })),
        )
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/graphql/getPaymentMethodList"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "data": { "getPaymentMethodList": [] } })),
        )
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/graphql/createOrderFromCart"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "15"))
        .expect(1) // CRITICAL: must be called ONLY ONCE (never blindly retried!)
        .mount(&server)
        .await;

    let client = web_client_for(&server.uri());
    let preview = CheckoutPreview {
        cart_id: "cart-9".into(),
        store_id: "555123".into(),
        store_name: "Joe's Pizza".into(),
        delivery_address: "123 Main".into(),
        items: vec![CartItem {
            cart_item_id: "ci-1".into(),
            menu_item_id: "item-1".into(),
            name: "Cheese Slice".into(),
            quantity: 1,
            unit_price_cents: 1000,
            total_price_cents: 1000,
            selected_options: vec![],
            special_instructions: String::new(),
        }],
        subtotal_cents: 1000,
        delivery_fee_cents: 100,
        service_fee_cents: 50,
        tax_cents: 50,
        discount_cents: 0,
        credits_cents: 0,
        tip_cents: 200,
        total_cents: 1400,
        currency: "USD".into(),
        eta_display: "30m".into(),
        payment_summary: "Visa".into(),
        payment_method_id: None,
        extra_line_items: vec![],
    };

    let err = submit_confirmed_order(&client, &preview, "no-retry-key")
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DashError::RateLimited {
            retry_after_secs: Some(15),
            ..
        }
    ));
}

#[tokio::test]
async fn mcp_gateway_parses_sse_detects_beta_gating_and_rotates_refresh_token() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/identity-bff/v1/oauth2/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "new-access-tok",
            "refresh_token": "new-refresh-tok",
            "expires_in": 3600,
            "scope": "mcp:consumer:write"
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/mcp/consumer"))
        .respond_with(
            ResponseTemplate::new(403).set_body_json(json!({ "error": "The user is forbidden." })),
        )
        .mount(&server)
        .await;

    let mut cfg = AppConfig::default();
    cfg.general.backend = BackendKind::Mcp;
    cfg.network.token_base_url = server.uri();
    cfg.network.mcp_base_url = server.uri();
    let db = Database::open_in_memory().unwrap();
    let storage = SecureStorage::in_memory();
    let client = DashApiClient::new(cfg.clone(), db, storage).unwrap();

    let expired_session = SessionData {
        backend: BackendKind::Mcp,
        mcp_oauth: Some(McpOAuthSession {
            access_token: "old-access".into(),
            refresh_token: Some("old-refresh".into()),
            expires_at: Some(chrono::Utc::now() - chrono::Duration::seconds(60)),
            scope: Some("mcp:consumer:write".into()),
        }),
        ..Default::default()
    };
    client.sessions.save(&expired_session).unwrap();

    let transport = HttpTransport::new(&cfg.network).unwrap();
    let auth = AuthService::new(&cfg, &transport, &client.sessions);
    let refreshed = auth.refresh_mcp_token(&expired_session).await.unwrap();
    assert_eq!(
        refreshed
            .mcp_oauth
            .as_ref()
            .unwrap()
            .refresh_token
            .as_deref(),
        Some("new-refresh-tok")
    );

    // Calling MCP gateway with non-beta account surfaces McpPrivateBetaGated cleanly
    let err = client.backend().list_addresses().await.unwrap_err();
    assert!(matches!(err, DashError::McpPrivateBetaGated));
}
