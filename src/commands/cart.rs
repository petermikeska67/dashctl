use crate::api::cart::{
    add_item_validated, clear_all_carts, list_carts, remove_item, update_item_quantity,
};
use crate::api::client::DashApiClient;
use crate::api::menu::get_item_details;
use crate::api::models::{Cart, MenuItemOptionGroup, SelectedOption};
use crate::cli::{CartAction, CartArgs};
use crate::error::{DashError, Result};
use crate::utils::formatting::format_money;
use std::collections::HashSet;
use std::io::{self, BufRead, Write};

pub async fn run(client: &DashApiClient, args: CartArgs, json: bool, quiet: bool) -> Result<()> {
    match args.action {
        None => {
            let carts = list_carts(client).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&carts).unwrap());
                return Ok(());
            }
            if carts.is_empty() {
                if !quiet {
                    println!("Your cart is empty.");
                }
                return Ok(());
            }
            for cart in &carts {
                print_cart(cart);
            }
        }
        Some(CartAction::Add {
            restaurant_id,
            item_id,
            quantity,
            options,
            instructions,
            replace,
            non_interactive,
        }) => {
            let details = get_item_details(client, &restaurant_id, &item_id).await?;
            let selected = resolve_selected_options(
                &details.option_groups,
                &options,
                non_interactive || json,
                &client.cfg.general.currency,
            )?;

            let cart = match add_item_validated(
                client,
                &restaurant_id,
                &item_id,
                quantity,
                selected,
                instructions,
                replace,
            )
            .await
            {
                Ok(c) => c,
                Err(DashError::CartConflict {
                    existing_store,
                    existing_store_id,
                    requested_store,
                    requested_store_id,
                }) if !non_interactive && !json => {
                    eprintln!(
                        "Active cart already contains items from `{existing_store}` ({existing_store_id})."
                    );
                    eprint!("DoorDash only allows one restaurant per cart. Clear existing cart and switch to `{requested_store}`? [y/N] ");
                    io::stderr().flush().ok();
                    let mut ans = String::new();
                    io::stdin().lock().read_line(&mut ans).ok();
                    if matches!(ans.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
                        let details2 = get_item_details(client, &restaurant_id, &item_id).await?;
                        let selected2 = resolve_selected_options(
                            &details2.option_groups,
                            &options,
                            false,
                            &client.cfg.general.currency,
                        )?;
                        add_item_validated(
                            client,
                            &restaurant_id,
                            &item_id,
                            quantity,
                            selected2,
                            String::new(),
                            true,
                        )
                        .await?
                    } else {
                        return Err(DashError::CartConflict {
                            existing_store,
                            existing_store_id,
                            requested_store,
                            requested_store_id,
                        });
                    }
                }
                Err(e) => return Err(e),
            };

            if json {
                println!("{}", serde_json::to_string_pretty(&cart).unwrap());
            } else if !quiet {
                print_cart(&cart);
            }
        }
        Some(CartAction::Remove { item_id }) => {
            remove_item(client, &item_id).await?;
            if json {
                println!("{}", serde_json::json!({ "removed": item_id }));
            } else if !quiet {
                println!("Removed `{item_id}` from cart.");
            }
        }
        Some(CartAction::Update { item_id, quantity }) => {
            let cart = update_item_quantity(client, &item_id, quantity).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&cart).unwrap());
            } else if !quiet {
                print_cart(&cart);
            }
        }
        Some(CartAction::Clear) => {
            clear_all_carts(client).await?;
            if json {
                println!("{}", serde_json::json!({ "cleared": true }));
            } else if !quiet {
                println!("Cart cleared.");
            }
        }
    }
    Ok(())
}

pub fn print_cart(cart: &Cart) {
    println!("Cart: {} ({})", cart.store_name, cart.store_id);
    println!("Cart ID: {}", cart.id);
    println!("{}", "-".repeat(60));
    for item in &cart.items {
        println!(
            "{}x {:<38} {:>10}",
            item.quantity,
            item.name,
            format_money(item.total_price_cents, &cart.currency)
        );
        for opt in &item.selected_options {
            println!(
                "   + {} ({})",
                opt.name,
                format_money(opt.price_cents, &cart.currency)
            );
        }
        if !item.special_instructions.is_empty() {
            println!("   Note: {}", item.special_instructions);
        }
    }
    println!("{}", "-".repeat(60));
    println!(
        "{:<41} {:>10}",
        "Subtotal",
        format_money(cart.subtotal_cents, &cart.currency)
    );
}

fn resolve_selected_options(
    groups: &[MenuItemOptionGroup],
    cli_option_ids: &[String],
    non_interactive: bool,
    currency: &str,
) -> Result<Vec<SelectedOption>> {
    if groups.is_empty() {
        return Ok(vec![]);
    }

    let wanted: HashSet<&str> = cli_option_ids.iter().map(|s| s.as_str()).collect();
    if !wanted.is_empty() || non_interactive {
        let mut selected = Vec::new();
        for g in groups {
            for opt in &g.options {
                if wanted.contains(opt.id.as_str()) {
                    let children = resolve_selected_options(
                        &opt.sub_groups,
                        cli_option_ids,
                        non_interactive,
                        currency,
                    )?;
                    selected.push(SelectedOption {
                        id: opt.id.clone(),
                        name: opt.name.clone(),
                        price_cents: opt.price_cents,
                        quantity: 1,
                        children,
                    });
                }
            }
        }
        return Ok(selected);
    }

    // Interactive modifier selection
    let mut selected = Vec::new();
    for g in groups {
        let req_label = if g.required { "REQUIRED" } else { "optional" };
        eprintln!(
            "\nOption group: {} ({req_label}, min={}, max={})",
            g.name, g.min_options, g.max_options
        );
        for (idx, opt) in g.options.iter().enumerate() {
            let price = if opt.price_cents > 0 {
                format!(" (+{})", format_money(opt.price_cents, currency))
            } else {
                String::new()
            };
            eprintln!("  [{}] {}{price}", idx + 1, opt.name);
        }
        eprint!("Enter choice number(s) comma-separated (or Enter for none): ");
        io::stderr().flush().ok();
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line).ok();
        for tok in line.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
            let num: usize = tok.parse().map_err(|_| {
                DashError::InvalidCustomization(format!("Invalid selection `{tok}`"))
            })?;
            let opt = g.options.get(num.saturating_sub(1)).ok_or_else(|| {
                DashError::InvalidCustomization(format!("Selection `{num}` out of range"))
            })?;
            let children = resolve_selected_options(&opt.sub_groups, &[], false, currency)?;
            selected.push(SelectedOption {
                id: opt.id.clone(),
                name: opt.name.clone(),
                price_cents: opt.price_cents,
                quantity: 1,
                children,
            });
        }
    }
    Ok(selected)
}
