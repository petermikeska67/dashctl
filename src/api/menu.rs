use crate::api::client::DashApiClient;
use crate::api::models::{Menu, MenuItemDetails};
use crate::error::Result;

pub async fn get_menu(client: &DashApiClient, store_id: &str) -> Result<Menu> {
    let key = format!("menu:{}:{store_id}", client.cfg.general.backend);
    if let Some(cached) = client.cache.get::<Menu>(&key)? {
        return Ok(cached);
    }
    let menu = client.backend().get_menu(store_id).await?;
    let _ = client.cache.set(&key, &menu, 180);
    Ok(menu)
}

pub async fn get_item_details(
    client: &DashApiClient,
    store_id: &str,
    item_id: &str,
) -> Result<MenuItemDetails> {
    client.backend().get_item_details(store_id, item_id).await
}
