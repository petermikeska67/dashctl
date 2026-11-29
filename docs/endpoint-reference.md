# Endpoint Reference

## Web GraphQL (`https://www.doordash.com/graphql/<Operation>?operation=<Operation>`)

| Feature | Operation | Type | Notes |
|---|---|---|---|
| Restaurant search | `autocompleteFacetFeed` | Query | Returns store name, distance, cuisine, `store/<id>` URI |
| Store details & menu | `storepageFeed` | Query | Returns `storeHeader`, `menuBook.id`, `itemLists` |
| Item modifiers | `itemPage` | Query | Recursive `optionLists` & `nestedExtrasList` |
| Retail/convenience search | `convenienceSearchQuery` | Query | Searches convenience/grocery catalog |
| List active carts | `listCarts` | Query | Cart ID, store info, subtotal, items |
| Add to cart | `addCartItem` (`addCartItemV2`) | Mutation | Supports `nestedOptions` and `specialInstructions` |
| Remove cart item | `removeCartItemV2` | Mutation | Used for removal and quantity-update workaround |
| Clear cart | `deleteCart` | Mutation | Deletes active cart |
| Checkout pricing | `totalFeeTally` | Query | Server-authoritative fee/tax/credit breakdown |
| Submit order | `createOrderFromCart` | Mutation | **Requires explicit user confirmation first** |
| Payment polling | `pollOrderPaymentStatus` | Query | Checks `paid` / `paymentStatus` (`1`=paid, `2`=failed) |
| Order history | `getConsumerOrdersWithDetails` | Query | Returns order UUIDs, totals, statuses, items |
| Saved addresses | `getAvailableAddresses` | Query | Street, city, state, zip, lat/lng |
| Set default address | `updateConsumerDefaultAddress` | Mutation | Updates account default address |
| Payment methods | `getPaymentMethodList` | Query | Card brand, last4, expiry, default flag |

## Official Consumer MCP (`https://openapi.doordash.com/mcp/consumer`)

JSON-RPC 2.0 `tools/call` over HTTPS (Bearer token from OAuth 2.0 PKCE):

- `doordash_find_restaurants`, `internal_get_store_info`, `doordash_get_restaurant_menu`, `doordash_get_food_item`
- `doordash_list_active_carts`, `doordash_add_to_cart`, `doordash_remove_cart_item`, `doordash_clear_cart`, `internal_update_cart_item`
- `internal_preview_order`, `internal_submit_order`, `doordash_get_checkout_url`
- `internal_get_order_history`, `internal_get_order_status`, `internal_reorder`
- `doordash_list_delivery_addresses`, `doordash_set_delivery_address`, `doordash_get_payment_info`
