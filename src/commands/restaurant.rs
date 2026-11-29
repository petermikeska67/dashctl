use crate::api::client::DashApiClient;
use crate::api::models::RestaurantSummary;
use crate::api::restaurant::{
    get_restaurant_info, list_addresses, nearby_restaurants, set_default_address,
};
use crate::api::search::search_restaurants;
use crate::cli::{RestaurantsAction, RestaurantsArgs};
use crate::error::Result;
use crate::utils::formatting::{format_money, truncate};

pub async fn run(
    client: &DashApiClient,
    args: RestaurantsArgs,
    json: bool,
    quiet: bool,
) -> Result<()> {
    match args
        .action
        .unwrap_or(RestaurantsAction::Nearby { limit: 20 })
    {
        RestaurantsAction::Nearby { limit } => {
            let stores = nearby_restaurants(client, limit).await?;
            print_restaurants(&stores, &client.cfg.general.currency, json, quiet);
        }
        RestaurantsAction::Search { query, limit } => {
            let stores = search_restaurants(client, &query, limit).await?;
            print_restaurants(&stores, &client.cfg.general.currency, json, quiet);
        }
        RestaurantsAction::Info { restaurant_id } => {
            let info = get_restaurant_info(client, &restaurant_id).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&info).unwrap());
            } else {
                println!("{} (ID: {})", info.name, info.id);
                if !info.description.is_empty() {
                    println!("  {}", info.description);
                }
                if !info.address.is_empty() {
                    println!("  Address:  {}", info.address);
                }
                if let Some(r) = info.rating {
                    println!(
                        "  Rating:   {r:.1}/5 {}",
                        info.num_ratings.as_deref().unwrap_or("")
                    );
                }
                if let Some(eta) = info.eta_minutes {
                    println!("  ETA:      ~{eta} min");
                }
                if let Some(fee) = info.delivery_fee_cents {
                    println!(
                        "  Delivery: {}",
                        format_money(fee, &client.cfg.general.currency)
                    );
                }
                if let Some(min) = info.min_order_cents {
                    println!(
                        "  MinOrder: {}",
                        format_money(min, &client.cfg.general.currency)
                    );
                }
                println!(
                    "  Status:   {}",
                    match info.is_open {
                        Some(true) => "Open",
                        Some(false) => "Closed",
                        None => "Unknown",
                    }
                );
                println!(
                    "  Modes:    Delivery={}, Pickup={}",
                    info.offers_delivery, info.offers_pickup
                );
            }
        }
        RestaurantsAction::Addresses => {
            let addrs = list_addresses(client).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&addrs).unwrap());
            } else if addrs.is_empty() {
                if !quiet {
                    println!("No saved delivery addresses found.");
                }
            } else {
                println!("{:<14} {:<10} {:<8} Address", "ID", "Label", "Default");
                println!("{}", "-".repeat(72));
                for a in addrs {
                    println!(
                        "{:<14} {:<10} {:<8} {}",
                        truncate(&a.id, 13),
                        truncate(a.label.as_deref().unwrap_or("-"), 9),
                        if a.is_default { "yes" } else { "no" },
                        a.printable
                    );
                }
            }
        }
        RestaurantsAction::SetAddress { address_id } => {
            set_default_address(client, &address_id).await?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({ "default_address_id": address_id, "updated": true })
                );
            } else if !quiet {
                println!("Active delivery address updated to `{address_id}`.");
            }
        }
    }
    Ok(())
}

pub fn print_restaurants(stores: &[RestaurantSummary], currency: &str, json: bool, quiet: bool) {
    if json {
        println!("{}", serde_json::to_string_pretty(stores).unwrap());
        return;
    }
    if stores.is_empty() {
        if !quiet {
            println!("No matching restaurants found.");
        }
        return;
    }
    println!(
        "{:<10} {:<28} {:<16} {:<7} {:<8} {:<8}",
        "ID", "Name", "Cuisine", "Rating", "ETA", "Fee"
    );
    println!("{}", "-".repeat(82));
    for s in stores {
        let cuisine = s.cuisines.join(", ");
        let rating = s
            .rating
            .map(|r| format!("{r:.1}"))
            .unwrap_or_else(|| "-".into());
        let eta = s
            .eta_minutes
            .map(|m| format!("{m}m"))
            .or_else(|| s.distance.clone())
            .unwrap_or_else(|| "-".into());
        let fee = s
            .delivery_fee_display
            .clone()
            .or_else(|| s.delivery_fee_cents.map(|c| format_money(c, currency)))
            .unwrap_or_else(|| "-".into());
        println!(
            "{:<10} {:<28} {:<16} {:<7} {:<8} {:<8}",
            truncate(&s.id, 9),
            truncate(&s.name, 27),
            truncate(&cuisine, 15),
            rating,
            truncate(&eta, 7),
            truncate(&fee, 7)
        );
    }
}
