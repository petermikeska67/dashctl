use dashctl::api::authentication::{
    build_authorize_url, generate_pkce_pair, parse_oauth_callback_url,
};
use dashctl::api::cart::{add_item_validated, clear_all_carts, remove_item, update_item_quantity};
use dashctl::api::checkout::{preview_checkout, submit_confirmed_order};
use dashctl::api::client::{
    extract_store_id_from_uri, parse_display_price_cents, parse_mcp_envelope, DashApiClient,
    MockBackend,
};
use dashctl::api::models::*;
use dashctl::api::orders::prepare_reorder;
use dashctl::api::session::{McpOAuthSession, SessionData, WebCookieSession};
use dashctl::api::tracking::next_poll_interval;
use dashctl::config::{AppConfig, BackendKind};
use dashctl::error::{DashError, DashExitCode};
use dashctl::logging::redact_token;
use dashctl::storage::database::Database;
use dashctl::storage::secure_storage::SecureStorage;
use dashctl::utils::formatting::{format_money, summary_line};
use dashctl::utils::validation::{validate_id, validate_modifiers, validate_quantity};
use std::sync::Arc;
use tempfile::tempdir;

fn make_mock_client() -> (DashApiClient, Arc<MockBackend>) {
    let mut cfg = AppConfig::default();
    cfg.general.backend = BackendKind::Mock;
    let db = Database::open_in_memory().unwrap();
    let storage = SecureStorage::in_memory();
    let backend = Arc::new(MockBackend::new("USD".into()));
    let client = DashApiClient::with_custom_backend(cfg, db, storage, backend.clone()).unwrap();
    (client, backend)
}

#[test]
fn money_and_summary_formatting() {
    assert_eq!(format_money(2250, "USD"), "$22.50");
    assert_eq!(format_money(3164, "EUR"), "€31.64");
    assert_eq!(
        summary_line("Subtotal", "$22.50", 24),
        "Subtotal          $22.50"
    );
    assert_eq!(parse_display_price_cents("$12.49"), 1249);
    assert_eq!(
        extract_store_id_from_uri("/store/example-burger-123456/"),
        Some("123456".into())
    );
}

#[test]
fn modifier_validation_enforces_required_min_max_and_nested() {
    let groups = vec![
        MenuItemOptionGroup {
            id: Some("g1".into()),
            name: "Size".into(),
            required: true,
            min_options: 1,
            max_options: 1,
            options: vec![
                MenuItemOption {
                    id: "opt-sm".into(),
                    name: "Small".into(),
                    price_cents: 0,
                    display_price: "$0.00".into(),
                    available: true,
                    sub_groups: vec![MenuItemOptionGroup {
                        id: Some("sg1".into()),
                        name: "Dip".into(),
                        required: true,
                        min_options: 1,
                        max_options: 1,
                        options: vec![MenuItemOption {
                            id: "dip-ranch".into(),
                            name: "Ranch".into(),
                            price_cents: 50,
                            display_price: "+$0.50".into(),
                            available: true,
                            sub_groups: vec![],
                        }],
                    }],
                },
                MenuItemOption {
                    id: "opt-lg".into(),
                    name: "Large".into(),
                    price_cents: 200,
                    display_price: "+$2.00".into(),
                    available: true,
                    sub_groups: vec![],
                },
            ],
        },
        MenuItemOptionGroup {
            id: Some("g2".into()),
            name: "Toppings".into(),
            required: false,
            min_options: 0,
            max_options: 1,
            options: vec![
                MenuItemOption {
                    id: "t1".into(),
                    name: "Cheese".into(),
                    price_cents: 100,
                    display_price: "+$1.00".into(),
                    available: true,
                    sub_groups: vec![],
                },
                MenuItemOption {
                    id: "t2".into(),
                    name: "Bacon".into(),
                    price_cents: 200,
                    display_price: "+$2.00".into(),
                    available: true,
                    sub_groups: vec![],
                },
            ],
        },
    ];

    // Missing required group
    let err = validate_modifiers(&groups, &[]).unwrap_err();
    assert!(matches!(err, DashError::InvalidCustomization(_)));

    // Missing nested required subgroup
    let missing_nested = vec![SelectedOption {
        id: "opt-sm".into(),
        name: "Small".into(),
        price_cents: 0,
        quantity: 1,
        children: vec![],
    }];
    assert!(validate_modifiers(&groups, &missing_nested).is_err());

    // Valid with nested selection
    let valid = vec![SelectedOption {
        id: "opt-sm".into(),
        name: "Small".into(),
        price_cents: 0,
        quantity: 1,
        children: vec![SelectedOption {
            id: "dip-ranch".into(),
            name: "Ranch".into(),
            price_cents: 50,
            quantity: 1,
            children: vec![],
        }],
    }];
    assert!(validate_modifiers(&groups, &valid).is_ok());

    // Exceeding max_options in g2
    let too_many = vec![
        SelectedOption {
            id: "opt-lg".into(),
            name: "Large".into(),
            price_cents: 200,
            quantity: 1,
            children: vec![],
        },
        SelectedOption {
            id: "t1".into(),
            name: "Cheese".into(),
            price_cents: 100,
            quantity: 1,
            children: vec![],
        },
        SelectedOption {
            id: "t2".into(),
            name: "Bacon".into(),
            price_cents: 200,
            quantity: 1,
            children: vec![],
        },
    ];
    assert!(validate_modifiers(&groups, &too_many).is_err());
}

#[test]
fn input_validation_and_config_https_rules() {
    assert!(validate_id("store_id", "  ").is_err());
    assert!(validate_id("store_id", "123\n456").is_err());
    assert_eq!(validate_id("store_id", " 1001 ").unwrap(), "1001");
    assert!(validate_quantity(0, None).is_err());
    assert!(validate_quantity(11, Some(10)).is_err());
    assert_eq!(validate_quantity(2, Some(10)).unwrap(), 2);

    let mut cfg = AppConfig::default();
    cfg.network.web_base_url = "http://evil.example.com".into();
    assert!(cfg.validate().is_err());

    cfg.network.web_base_url = "http://127.0.0.1:8080".into();
    assert!(cfg.validate().is_ok());

    cfg.tracking.poll_interval_seconds = 2;
    assert!(cfg.validate().is_err());
}

#[test]
fn session_redacts_secrets_and_parses_cookies_and_pkce() {
    let sess = SessionData {
        backend: BackendKind::Mcp,
        mcp_oauth: Some(McpOAuthSession {
            access_token: "secret-access-token-xyz".into(),
            refresh_token: Some("secret-refresh-token-abc".into()),
            expires_at: None,
            scope: Some("mcp:consumer:write".into()),
        }),
        web_cookies: Some(WebCookieSession {
            cookies: [("ddweb_token".into(), "supersecretcookie".into())].into(),
            csrf_token: Some("secret-csrf".into()),
            consumer_id: Some("999".into()),
            updated_at: None,
        }),
        mock_active: false,
        account_hint: None,
    };

    let dbg = format!("{sess:?}");
    assert!(!dbg.contains("secret-access-token-xyz"));
    assert!(!dbg.contains("secret-refresh-token-abc"));
    assert!(!dbg.contains("supersecretcookie"));
    assert!(!dbg.contains("secret-csrf"));
    assert_eq!(redact_token("abcdef123456"), "abcd...[REDACTED]");

    let (web, _) = WebCookieSession::from_cookie_header(
        "ddweb_token=tok123; csrf_token=csrf456; ajs_user_id=\"777\"",
        None,
    )
    .unwrap();
    assert!(web.is_authenticated());
    assert_eq!(web.csrf_token.as_deref(), Some("csrf456"));
    assert_eq!(web.consumer_id.as_deref(), Some("777"));

    let (verifier, challenge) = generate_pkce_pair();
    assert!(!verifier.is_empty());
    assert_ne!(verifier, challenge);
    let url = build_authorize_url(
        "https://identity.doordash.com",
        "1862661064320741379",
        "mcp:consumer:write",
        "http://localhost:4180/oauth2/callback",
        "st123",
        &challenge,
    )
    .unwrap();
    assert!(url.contains("code_challenge_method=S256"));
    let (code, state) =
        parse_oauth_callback_url("http://localhost:4180/oauth2/callback?code=c1&state=st123")
            .unwrap();
    assert_eq!(code, "c1");
    assert_eq!(state, "st123");
}

#[test]
fn error_exit_codes_and_backoff() {
    assert_eq!(
        DashError::SessionExpired.exit_code(),
        DashExitCode::AuthRequired
    );
    assert_eq!(
        DashError::rate_limited(Some(10)).exit_code(),
        DashExitCode::NetworkOrRateLimit
    );
    assert_eq!(
        DashError::OrderAmbiguous("timeout".into()).exit_code(),
        DashExitCode::OrderAmbiguous
    );
    assert_eq!(
        DashError::UserCancelled.exit_code(),
        DashExitCode::UserCancelled
    );

    assert_eq!(next_poll_interval(30, 120, 0).as_secs(), 30);
    assert_eq!(next_poll_interval(30, 120, 1).as_secs(), 60);
    assert_eq!(next_poll_interval(30, 120, 4).as_secs(), 120);
}

#[test]
fn sse_mcp_envelope_parsing() {
    let sse = "event: progress\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notify\"}\n\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"structuredContent\":{\"ok\":true}}}\n\n";
    let env = parse_mcp_envelope(sse).unwrap();
    assert_eq!(env["result"]["structuredContent"]["ok"], true);
}

#[tokio::test]
async fn cart_conflict_checkout_price_change_idempotency_and_reorder() {
    let (client, backend) = make_mock_client();

    // Missing required modifier is rejected before cart add
    let bad = add_item_validated(
        &client,
        "1001",
        "item-cheeseburger",
        1,
        vec![],
        String::new(),
        false,
    )
    .await;
    assert!(matches!(bad, Err(DashError::InvalidCustomization(_))));

    // Valid add to store 1001
    let cart = add_item_validated(
        &client,
        "1001",
        "item-cheeseburger",
        2,
        vec![SelectedOption {
            id: "opt-crispy".into(),
            name: "Crispy Smash".into(),
            price_cents: 0,
            quantity: 1,
            children: vec![],
        }],
        "no pickles".into(),
        false,
    )
    .await
    .unwrap();
    assert_eq!(cart.subtotal_cents, 1800);

    // Single-restaurant cart conflict enforced when adding from store 1002
    let conflict = add_item_validated(
        &client,
        "1002",
        "item-margherita",
        1,
        vec![],
        String::new(),
        false,
    )
    .await;
    assert!(matches!(conflict, Err(DashError::CartConflict { .. })));

    // Update quantity & verify recalculation
    let item_cid = cart.items[0].cart_item_id.clone();
    let updated = update_item_quantity(&client, &item_cid, 3).await.unwrap();
    assert_eq!(updated.subtotal_cents, 2700);

    // Preview checkout
    let preview = preview_checkout(&client, 300).await.unwrap();
    assert_eq!(preview.subtotal_cents, 2700);
    assert!(preview.total_cents > preview.subtotal_cents);

    // Simulate server price change before confirmation submission -> must abort!
    backend.set_simulated_price_bump(150);
    let price_err = submit_confirmed_order(&client, &preview, "idem-1").await;
    assert!(matches!(price_err, Err(DashError::PriceChanged { .. })));

    // Re-preview and submit cleanly with idempotency
    let refreshed = preview_checkout(&client, 300).await.unwrap();
    let sub = submit_confirmed_order(&client, &refreshed, "idem-2")
        .await
        .unwrap();
    assert!(sub.order_uuid.starts_with("mock-order-"));

    // Replay same idempotency key -> returns original submission without creating a second order!
    let replay = submit_confirmed_order(&client, &refreshed, "idem-2")
        .await
        .unwrap();
    assert_eq!(replay.order_uuid, sub.order_uuid);

    // Prepare reorder from previous order -> builds cart + preview without submitting
    let report = prepare_reorder(&client, "last", true).await.unwrap();
    assert!(!report.added_items.is_empty());
    assert!(report.preview.total_cents > 0);

    // Remove & clear
    let first_cid = report.cart.items[0].cart_item_id.clone();
    remove_item(&client, &first_cid).await.unwrap();
    clear_all_carts(&client).await.unwrap();
}

#[test]
fn restricted_file_storage_persists_session_safely() {
    let dir = tempdir().unwrap();
    let secret_path = dir.path().join("session.secret.json");
    let store = SecureStorage::restricted_file(secret_path.clone());
    assert!(store.load_session_json().unwrap().is_none());
    store.save_session_json("{\"ok\":true}").unwrap();
    assert_eq!(
        store.load_session_json().unwrap().as_deref(),
        Some("{\"ok\":true}")
    );
    store.clear_session().unwrap();
    assert!(store.load_session_json().unwrap().is_none());
}
