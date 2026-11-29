use crate::api::client::DashApiClient;
use crate::api::models::{MenuItem, RestaurantSummary};
use crate::api::restaurant::resolve_coordinates;
use crate::error::Result;

pub async fn search_restaurants(
    client: &DashApiClient,
    query: &str,
    limit: usize,
) -> Result<Vec<RestaurantSummary>> {
    let (lat, lng) = resolve_coordinates(client).await;
    client
        .backend()
        .search_restaurants(query, lat, lng, limit)
        .await
}

pub fn filter_menu_items(
    categories: &[crate::api::models::MenuCategory],
    search_term: Option<&str>,
    category_filter: Option<&str>,
) -> Vec<(String, MenuItem)> {
    let search_lower = search_term.map(|s| s.trim().to_ascii_lowercase());
    let cat_lower = category_filter.map(|s| s.trim().to_ascii_lowercase());

    let mut out = Vec::new();
    for cat in categories {
        if let Some(ref cf) = cat_lower {
            if !cat.name.to_ascii_lowercase().contains(cf) {
                continue;
            }
        }
        for item in &cat.items {
            if let Some(ref sf) = search_lower {
                let in_name = item.name.to_ascii_lowercase().contains(sf);
                let in_desc = item.description.to_ascii_lowercase().contains(sf);
                if !in_name && !in_desc {
                    continue;
                }
            }
            out.push((cat.name.clone(), item.clone()));
        }
    }
    out
}
