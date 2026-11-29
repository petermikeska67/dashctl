# DoorDash Consumer API Research

This document separates **confirmed, observed API capabilities** (from public DoorDash documentation and open-source implementations) from **unknowns, gating restrictions, and anti-bot constraints**. Nothing in this document or in `dashctl` relies on invented endpoints.

## 1. Sources Inspected

1. **`doordash-oss/doordash-cli` (`dd-cli`)** — DoorDash's official waitlist-gated consumer CLI.
2. **`LarveyOfficial/ddREST`** — Independent open-source TypeScript wrapper around DoorDash's official Consumer MCP Gateway and OAuth 2.0 PKCE flow.
3. **`ashah360/doordash-mcp` (MIT License)** — Open-source TypeScript MCP server containing captured `.graphql` operations from authenticated `www.doordash.com` browser sessions.
4. **`markswendsen-code/mcp-doordash`** — Open-source Playwright/Patchright stealth browser wrapper over `www.doordash.com`.
5. **Public Reverse-Engineering Writeups** — e.g. *Chowline* (`tgrcode.com`, Nov 2025) documenting Cloudflare TLS/JA3 fingerprinting and `storepageFeed` / `pickupMapPage`.
6. **Official DoorDash Essential Cookie Documentation** — Confirming `dd_session_id`, `ddweb_session_id`, `dd_device_id`, `dd_login_id`, and `identity.doordash.com` SSO/OAuth.

---

## 2. Two Real Consumer API Surfaces

DoorDash has **no unauthenticated public consumer REST API** (their official B2B APIs on `openapi.doordash.com/drive/*` and `/marketplace/*` are for merchants and delivery logistics, not consumer accounts). For consumer ordering, two distinct API surfaces exist:

### Surface A: Official DoorDash Consumer MCP Gateway (`mcp` backend)

- **Gateway URL:** `https://openapi.doordash.com/mcp/consumer`
- **Protocol:** JSON-RPC 2.0 (`tools/call`, `tools/list`) over HTTPS POST, responding with `text/event-stream` (SSE `data:` frames) or `application/json`.
- **OAuth 2.0 + PKCE (`S256`):**
  - Authorize endpoint: `https://identity.doordash.com/authorize`
  - Client ID (public CLI client): `1862661064320741379`
  - Scopes: `mcp:consumer:write consumer:addresses:read`
  - Redirect URI constraint: Loopback only (`http://localhost:4180/oauth2/callback`, ports `4180`–`4184`).
  - Token endpoint: `POST https://unified-gateway.doordash.com/identity-bff/v1/oauth2/token`
  - **Refresh token rotation:** Immediate rotation with zero grace period — the new `refresh_token` must be persisted immediately before the previous token is discarded.
- **Confirmed Tools:**
  - Discovery: `doordash_find_restaurants`, `internal_find_nearby_stores`, `internal_get_store_info`, `doordash_get_restaurant_menu`, `doordash_get_food_item`, `internal_get_item_details`, `internal_find_items_in_store`, `internal_get_nearby_offers`, `internal_get_store_deals`
  - Cart: `doordash_list_active_carts`, `doordash_add_to_cart`, `doordash_get_cart`, `doordash_remove_cart_item`, `doordash_clear_cart`, `internal_update_cart_item`, `doordash_update_delivery_option`
  - Checkout & Orders: `internal_preview_order`, `internal_submit_order`, `doordash_get_checkout_url`, `internal_get_order_history`, `internal_get_order_receipt`, `internal_get_order_status`, `internal_reorder`
  - Account: `doordash_list_delivery_addresses`, `doordash_set_delivery_address`, `doordash_address_autocomplete`, `doordash_select_address`, `doordash_get_payment_info`
- **Confirmed Limitations / Blockers:**
  - **Waitlist / Private Beta Gated:** Authenticated accounts that are not enrolled in DoorDash's private beta receive HTTP `403` (`{"error": "The user is forbidden."}`).
  - **No live Dasher GPS/prep tracking:** `internal_get_order_status` only reports payment/processing clearing (`pending`, `successful`, `action_required`, `failed`). Live Dasher tracking is only on the web URL `https://www.doordash.com/orders/<order_uuid>`.
  - **No order cancellation tool:** Not exposed by the MCP gateway.

### Surface B: DoorDash Web Consumer GraphQL API (`web-graphql` backend)

- **Endpoint pattern:** `POST https://www.doordash.com/graphql/<OperationName>?operation=<OperationName>`
- **Required Headers:**
  - `Origin: https://www.doordash.com`
  - `Referer: https://www.doordash.com/`
  - `x-csrftoken: <csrf_token cookie>`
  - `x-channel-id: marketplace`
  - `x-experience-id: doordash`
  - `apollographql-client-name: @doordash/app-consumer-production-ssr-client`
  - `apollographql-client-version: 3.0`
- **Authentication Cookies:** `ddweb_token`, `ddweb_session_id`, `csrf_token`, `ajs_user_id` / `consumerId`.
- **Confirmed GraphQL Operations (captured in `ashah360/doordash-mcp`):**
  - `autocompleteFacetFeed` — restaurant search (`query`), returns store title, distance, cuisine, and `store/<id>` click URI.
  - `storepageFeed` — store header (`name`, `ratings`, `asapMinutes`, `priceRangeDisplayString`, `address`, `offersDelivery`, `offersPickup`, `isConvenience`), `menuBook.id`, and `itemLists` categories/items.
  - `itemPage` — item details (`unitAmount`, `caloricInfoDisplayString`, `quantityLimit`, `dietaryTagsList`) and recursive `optionLists` / `nestedExtrasList` (`isOptional`, `minNumOptions`, `maxNumOptions`).
  - `convenienceSearchQuery` — retail/grocery search inside convenience stores.
  - `listCarts` / `consumerOrderCart` — active cart state, subtotal, restaurant metadata, line items.
  - `addCartItem` (`addCartItemV2`) — add item with `nestedOptions` tree and `specialInstructions`.
  - `removeCartItemV2` / `deleteCart` — remove cart line item or delete cart.
  - `totalFeeTally` — authoritative server fee breakdown (`lineItemGroups`, `totalBeforeTaxes`).
  - `createOrderFromCart` + `pollOrderPaymentStatus` — submit order & poll payment settlement (`paymentStatus`: `1` = paid, `2` = failed).
  - `getConsumerOrdersWithDetails` — order history (`orderUuid`, `storeId`, `storeName`, `grandTotal`, `deliveryStatus`, `orderStatus`, `orderItems`).
  - `getAvailableAddresses`, `updateConsumerDefaultAddress`, `addConsumerAddressV2`, `validateConsumerAddressWithAddressLinkId`, `getPaymentMethodList`.
- **Confirmed Limitations / Unknowns:**
  - **Cloudflare Bot Protection (JA3/JA4 TLS fingerprinting):** Direct non-browser HTTP clients (including `reqwest` with `rustls`) may be blocked with Cloudflare `403`/challenge pages on `www.doordash.com/graphql`. Passing requires browser-matched TLS fingerprints or fresh browser session cookies (`cf_clearance` / `__cf_bm` + User-Agent).
  - **Broken `updateCartItemV2`:** Observed upstream failures when updating cart item quantity directly (`ashah360/doordash-mcp`); `dashctl` works around this via `removeCartItemV2` + `addCartItem`.
  - **No documented empty-query nearby feed in `autocompleteFacetFeed`:** `restaurants nearby` on `web-graphql` queries a broad term (`"restaurant"`) rather than an undocumented homepage feed schema (`homePageFacetFeed` schemas vary rapidly across web deployments).
  - **Order cancellation & live Dasher GPS coordinates:** Not reliably exposed in documented open-source GraphQL captures; `dashctl` surfaces the web tracking URL (`https://www.doordash.com/orders/<order_uuid>`) and clearly reports cancellation unavailability rather than guessing private endpoints.
