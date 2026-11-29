use crate::api::client::DashApiClient;
use crate::api::search::search_restaurants;
use crate::commands::restaurant::print_restaurants;
use crate::error::Result;

pub async fn run(
    client: &DashApiClient,
    query: String,
    limit: usize,
    json: bool,
    quiet: bool,
) -> Result<()> {
    let stores = search_restaurants(client, &query, limit).await?;
    print_restaurants(&stores, &client.cfg.general.currency, json, quiet);
    Ok(())
}
