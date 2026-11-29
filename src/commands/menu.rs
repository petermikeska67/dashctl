use crate::api::client::DashApiClient;
use crate::api::menu::{get_item_details, get_menu};
use crate::api::models::MenuItemOptionGroup;
use crate::api::search::filter_menu_items;
use crate::cli::MenuArgs;
use crate::error::Result;
use crate::utils::formatting::{format_money, truncate};

pub async fn run(client: &DashApiClient, args: MenuArgs, json: bool, quiet: bool) -> Result<()> {
    if let Some(item_id) = args.item {
        let details = get_item_details(client, &args.restaurant_id, &item_id).await?;
        if json {
            println!("{}", serde_json::to_string_pretty(&details).unwrap());
            return Ok(());
        }
        println!(
            "{} ({}) — {}",
            details.name, details.item_id, details.display_price
        );
        if !details.description.is_empty() {
            println!("  {}", details.description);
        }
        if let Some(cal) = &details.calories {
            println!("  Calories: {cal}");
        }
        if !details.dietary_tags.is_empty() {
            println!("  Dietary:  {}", details.dietary_tags.join(", "));
        }
        if details.option_groups.is_empty() {
            println!("  No customization options required.");
        } else {
            println!("\nCustomization Groups:");
            for grp in &details.option_groups {
                print_option_group(grp, &client.cfg.general.currency, 1);
            }
        }
        return Ok(());
    }

    let menu = get_menu(client, &args.restaurant_id).await?;
    let filtered = filter_menu_items(
        &menu.categories,
        args.search.as_deref(),
        args.category.as_deref(),
    );

    if json {
        let payload = serde_json::json!({
            "store": menu.store,
            "menu_id": menu.menu_id,
            "items": filtered.into_iter().map(|(cat, item)| serde_json::json!({
                "category": cat,
                "item": item
            })).collect::<Vec<_>>()
        });
        println!("{}", serde_json::to_string_pretty(&payload).unwrap());
        return Ok(());
    }

    if !quiet {
        println!("{} (ID: {})", menu.store.name, menu.store.id);
        if !menu.store.address.is_empty() {
            println!("Address: {}", menu.store.address);
        }
        println!();
    }

    if filtered.is_empty() {
        println!("No matching menu items found.");
        return Ok(());
    }

    let mut current_cat = String::new();
    for (cat, item) in filtered {
        if cat != current_cat {
            println!("== {cat} ==");
            current_cat = cat;
        }
        let price = if item.display_price.is_empty() {
            format_money(item.price_cents, &client.cfg.general.currency)
        } else {
            item.display_price.clone()
        };
        let custom_tag = if item.quick_add_eligible {
            ""
        } else {
            " [options]"
        };
        println!(
            "  {:<18} {:<32} {:>8}{}",
            truncate(&item.id, 17),
            truncate(&item.name, 31),
            price,
            custom_tag
        );
        if !item.description.is_empty() {
            println!("    {}", truncate(&item.description, 74));
        }
    }
    Ok(())
}

fn print_option_group(grp: &MenuItemOptionGroup, currency: &str, indent: usize) {
    let pad = "  ".repeat(indent);
    let req = if grp.required { "required" } else { "optional" };
    println!(
        "{pad}- {} ({req}, min={}, max={})",
        grp.name, grp.min_options, grp.max_options
    );
    for opt in &grp.options {
        let price = if opt.price_cents > 0 {
            format!(" (+{})", format_money(opt.price_cents, currency))
        } else {
            String::new()
        };
        println!("{pad}  * [{}] {}{price}", opt.id, opt.name);
        for sg in &opt.sub_groups {
            print_option_group(sg, currency, indent + 2);
        }
    }
}
