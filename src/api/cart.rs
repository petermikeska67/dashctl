use crate::api::client::DashApiClient;
use crate::api::menu::{get_item_details, get_menu};
use crate::api::models::{AddToCartRequest, Cart, SelectedOption};
use crate::error::{DashError, Result};
use crate::utils::validation::{validate_modifiers, validate_quantity};

pub async fn list_carts(client: &DashApiClient) -> Result<Vec<Cart>> {
    client.backend().list_carts().await
}

pub async fn get_primary_cart(client: &DashApiClient) -> Result<Cart> {
    client
        .backend()
        .list_carts()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| DashError::CartNotFound(String::new()))
}

#[allow(clippy::too_many_arguments)]
pub async fn add_item_validated(
    client: &DashApiClient,
    store_id: &str,
    item_id: &str,
    quantity: u32,
    selected_options: Vec<SelectedOption>,
    special_instructions: String,
    replace_existing_cart: bool,
) -> Result<Cart> {
    // 1. Check single-restaurant restriction up front.
    let existing = client.backend().list_carts().await?;
    if let Some(conflict) = existing
        .iter()
        .find(|c| c.store_id != store_id && !c.items.is_empty())
    {
        if !replace_existing_cart {
            let requested_store_name = get_menu(client, store_id)
                .await
                .map(|m| m.store.name)
                .unwrap_or_else(|_| store_id.to_string());
            return Err(DashError::CartConflict {
                existing_store: conflict.store_name.clone(),
                existing_store_id: conflict.store_id.clone(),
                requested_store: requested_store_name,
                requested_store_id: store_id.to_string(),
            });
        }
        client.backend().clear_cart(&conflict.id).await?;
    }

    // 2. Fetch store & item details to validate availability, quantity limits, and required modifiers.
    let menu = get_menu(client, store_id).await?;
    if menu.store.is_open == Some(false) {
        return Err(DashError::RestaurantUnavailable {
            restaurant_id: store_id.into(),
            reason: " (store appears closed)".into(),
        });
    }

    let details = get_item_details(client, store_id, item_id).await?;
    if !details.available {
        return Err(DashError::ItemUnavailable { item: details.name });
    }
    let validated_qty = validate_quantity(quantity, details.quantity_limit)?;
    validate_modifiers(&details.option_groups, &selected_options)?;

    // 3. Submit to backend.
    client
        .backend()
        .add_to_cart(&AddToCartRequest {
            store_id: store_id.to_string(),
            store_name: Some(menu.store.name),
            menu_id: Some(menu.menu_id),
            item_id: item_id.to_string(),
            item_name: details.name,
            unit_price_cents: details.price_cents,
            quantity: validated_qty,
            selected_options,
            special_instructions,
            replace_existing_cart,
        })
        .await
}

pub async fn update_item_quantity(
    client: &DashApiClient,
    item_id: &str,
    quantity: u32,
) -> Result<Cart> {
    let qty = validate_quantity(quantity, None)?;
    let cart = get_primary_cart(client).await?;
    client
        .backend()
        .update_cart_item_quantity(&cart.id, item_id, qty)
        .await
}

pub async fn remove_item(client: &DashApiClient, item_id: &str) -> Result<()> {
    let cart = get_primary_cart(client).await?;
    let target = cart
        .items
        .iter()
        .find(|i| i.cart_item_id == item_id || i.menu_item_id == item_id)
        .ok_or_else(|| DashError::ItemUnavailable {
            item: item_id.into(),
        })?;
    client
        .backend()
        .remove_cart_item(&cart.id, &target.cart_item_id)
        .await
}

pub async fn clear_all_carts(client: &DashApiClient) -> Result<()> {
    let carts = client.backend().list_carts().await?;
    for cart in carts {
        client.backend().clear_cart(&cart.id).await?;
    }
    Ok(())
}
