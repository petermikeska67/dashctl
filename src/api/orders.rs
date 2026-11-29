use crate::api::cart::add_item_validated;
use crate::api::checkout::preview_checkout;
use crate::api::client::DashApiClient;
use crate::api::menu::{get_item_details, get_menu};
use crate::api::models::{CancellationInfo, OrderSummary, ReorderReport};
use crate::error::{DashError, Result};
use crate::utils::validation::validate_modifiers;

pub async fn list_orders(client: &DashApiClient, limit: usize) -> Result<Vec<OrderSummary>> {
    let orders = client.backend().list_orders(limit).await?;
    let _ = client.db.upsert_orders(&orders);
    Ok(orders)
}

pub async fn list_active_orders(client: &DashApiClient) -> Result<Vec<OrderSummary>> {
    let orders = list_orders(client, 30).await?;
    Ok(orders.into_iter().filter(|o| o.is_active).collect())
}

pub async fn get_order(client: &DashApiClient, order_uuid: &str) -> Result<OrderSummary> {
    let orders = list_orders(client, 50).await?;
    orders
        .into_iter()
        .find(|o| o.order_uuid == order_uuid)
        .ok_or_else(|| DashError::Upstream {
            code: "order_not_found".into(),
            message: format!("Order `{order_uuid}` not found in recent history"),
        })
}

pub async fn cancel_order(client: &DashApiClient, order_uuid: &str) -> Result<CancellationInfo> {
    client.backend().cancel_order(order_uuid).await
}

/// Safely rebuild a cart from a past order WITHOUT ever submitting it automatically.
/// Checks restaurant availability, item availability, modifier validity, and retrieves current pricing.
pub async fn prepare_reorder(
    client: &DashApiClient,
    order_id_or_last: &str,
    replace_existing_cart: bool,
) -> Result<ReorderReport> {
    let orders = list_orders(client, 30).await?;
    let source = if order_id_or_last.eq_ignore_ascii_case("last") {
        orders
            .into_iter()
            .next()
            .ok_or_else(|| DashError::Upstream {
                code: "no_orders".into(),
                message: "No past orders found to reorder".into(),
            })?
    } else {
        orders
            .into_iter()
            .find(|o| o.order_uuid == order_id_or_last)
            .ok_or_else(|| DashError::Upstream {
                code: "order_not_found".into(),
                message: format!("Order `{order_id_or_last}` not found"),
            })?
    };

    if source.store_id.is_empty() {
        return Err(DashError::SchemaMismatch {
            operation: "reorder".into(),
            detail: "Original order record does not contain store_id".into(),
        });
    }

    let menu = get_menu(client, &source.store_id).await?;
    if menu.store.is_open == Some(false) {
        return Err(DashError::RestaurantUnavailable {
            restaurant_id: source.store_id.clone(),
            reason: " (restaurant is currently closed)".into(),
        });
    }

    let mut added_items = Vec::new();
    let mut unavailable_items = Vec::new();
    let mut option_warnings = Vec::new();
    let mut latest_cart = None;

    for (idx, item) in source.items.iter().enumerate() {
        let matched = menu
            .categories
            .iter()
            .flat_map(|c| c.items.iter())
            .find(|mi| {
                item.item_id
                    .as_deref()
                    .map(|id| id == mi.id)
                    .unwrap_or(false)
                    || mi.name.eq_ignore_ascii_case(&item.name)
            });

        let Some(mi) = matched else {
            unavailable_items.push(item.name.clone());
            continue;
        };

        if !mi.available {
            unavailable_items.push(item.name.clone());
            continue;
        }

        let details = get_item_details(client, &source.store_id, &mi.id).await?;
        if let Err(e) = validate_modifiers(&details.option_groups, &item.selected_options) {
            option_warnings.push(format!("{}: {e}", item.name));
            unavailable_items.push(format!("{} (requires updated customization)", item.name));
            continue;
        }

        let should_replace = idx == 0 && replace_existing_cart;
        match add_item_validated(
            client,
            &source.store_id,
            &mi.id,
            item.quantity,
            item.selected_options.clone(),
            String::new(),
            should_replace,
        )
        .await
        {
            Ok(cart) => {
                added_items.push(format!("{}x {}", item.quantity, mi.name));
                latest_cart = Some(cart);
            }
            Err(e) => {
                option_warnings.push(format!("{}: {e}", item.name));
                unavailable_items.push(item.name.clone());
            }
        }
    }

    let cart = latest_cart.ok_or_else(|| DashError::ItemUnavailable {
        item: "No items from that order could be re-added cleanly".into(),
    })?;
    let preview = preview_checkout(client, 0).await?;

    Ok(ReorderReport {
        source_order_uuid: source.order_uuid,
        store_id: source.store_id,
        store_name: source.store_name,
        added_items,
        unavailable_items,
        option_warnings,
        cart,
        preview,
    })
}
