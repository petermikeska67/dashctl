use crate::api::client::DashApiClient;
use crate::api::models::{DeliveryAddress, RestaurantDetails, RestaurantSummary};
use crate::error::Result;

pub async fn list_addresses(client: &DashApiClient) -> Result<Vec<DeliveryAddress>> {
    let addrs = client.backend().list_addresses().await?;
    let _ = client.db.upsert_addresses(&addrs);
    Ok(addrs)
}

pub async fn set_default_address(client: &DashApiClient, address_id: &str) -> Result<()> {
    client.backend().set_default_address(address_id).await?;
    let _ = client.cache.invalidate_all();
    Ok(())
}

pub async fn resolve_coordinates(client: &DashApiClient) -> (Option<f64>, Option<f64>) {
    if let (Some(lat), Some(lng)) = (
        client.cfg.location.default_latitude,
        client.cfg.location.default_longitude,
    ) {
        return (Some(lat), Some(lng));
    }

    if let Ok(addrs) = client.db.list_cached_addresses() {
        if !client.cfg.location.default_address_id.is_empty() {
            if let Some(a) = addrs
                .iter()
                .find(|a| a.id == client.cfg.location.default_address_id)
            {
                return (Some(a.lat), Some(a.lng));
            }
        }
        if let Some(a) = addrs.iter().find(|a| a.is_default).or(addrs.first()) {
            return (Some(a.lat), Some(a.lng));
        }
    }
    (None, None)
}

pub async fn nearby_restaurants(
    client: &DashApiClient,
    limit: usize,
) -> Result<Vec<RestaurantSummary>> {
    let (lat, lng) = resolve_coordinates(client).await;
    client.backend().nearby_restaurants(lat, lng, limit).await
}

pub async fn get_restaurant_info(
    client: &DashApiClient,
    store_id: &str,
) -> Result<RestaurantDetails> {
    let key = format!("store_info:{}:{store_id}", client.cfg.general.backend);
    if let Some(cached) = client.cache.get::<RestaurantDetails>(&key)? {
        return Ok(cached);
    }
    let details = client.backend().get_restaurant_details(store_id).await?;
    let _ = client.cache.set(&key, &details, 300);
    Ok(details)
}
