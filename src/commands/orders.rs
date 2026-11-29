use crate::api::client::DashApiClient;
use crate::api::models::OrderSummary;
use crate::api::orders::{
    cancel_order, get_order, list_active_orders, list_orders, prepare_reorder,
};
use crate::api::tracking::{get_tracking, next_poll_interval};
use crate::cli::{OrdersAction, OrdersArgs};
use crate::commands::checkout::print_checkout_preview;
use crate::error::Result;
use crate::utils::formatting::truncate;

pub async fn run_orders(
    client: &DashApiClient,
    args: OrdersArgs,
    json: bool,
    quiet: bool,
) -> Result<()> {
    match args.action {
        None => {
            let orders = list_orders(client, 15).await?;
            print_orders(&orders, json, quiet);
        }
        Some(OrdersAction::Active) => {
            let orders = list_active_orders(client).await?;
            print_orders(&orders, json, quiet);
        }
        Some(OrdersAction::History { limit }) => {
            let orders = list_orders(client, limit).await?;
            print_orders(&orders, json, quiet);
        }
        Some(OrdersAction::Show { order_id }) => {
            let order = get_order(client, &order_id).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&order).unwrap());
            } else {
                println!("Order:      {}", order.order_uuid);
                println!("Restaurant: {}", order.store_name);
                println!("Status:     {}", order.status);
                println!("Total:      {}", order.total_display);
                println!("Created:    {}", order.created_at);
                println!("Items:");
                for it in &order.items {
                    println!("  - {}x {}", it.quantity, it.name);
                }
            }
        }
        Some(OrdersAction::Track { order_id, watch }) => {
            if !watch {
                let info = get_tracking(client, &order_id).await?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&info).unwrap());
                } else {
                    print_tracking(&info);
                }
                return Ok(());
            }

            let mut consecutive_errors = 0u32;
            loop {
                match get_tracking(client, &order_id).await {
                    Ok(info) => {
                        consecutive_errors = 0;
                        if json {
                            println!("{}", serde_json::to_string(&info).unwrap());
                        } else {
                            print_tracking(&info);
                            println!("---");
                        }
                        if matches!(
                            info.status.to_ascii_lowercase().as_str(),
                            "delivered" | "cancelled" | "canceled"
                        ) {
                            break;
                        }
                    }
                    Err(e) => {
                        consecutive_errors += 1;
                        eprintln!("Tracking poll error: {e}");
                    }
                }
                let delay = next_poll_interval(
                    client.cfg.tracking.poll_interval_seconds,
                    client.cfg.tracking.max_poll_interval_seconds,
                    consecutive_errors,
                );
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = tokio::signal::ctrl_c() => {
                        if !quiet && !json {
                            println!("Stopped tracking watch.");
                        }
                        break;
                    }
                }
            }
        }
        Some(OrdersAction::Cancel { order_id }) => {
            let info = cancel_order(client, &order_id).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&info).unwrap());
            } else {
                println!("{}", info.policy_summary);
            }
        }
    }
    Ok(())
}

pub async fn run_reorder(
    client: &DashApiClient,
    order_id: String,
    replace: bool,
    json: bool,
    quiet: bool,
) -> Result<()> {
    let report = prepare_reorder(client, &order_id, replace).await?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
        return Ok(());
    }
    if !quiet {
        println!(
            "Prepared reorder from {} ({}):",
            report.source_order_uuid, report.store_name
        );
        for item in &report.added_items {
            println!("  [added] {item}");
        }
        for item in &report.unavailable_items {
            println!("  [unavailable] {item}");
        }
        for warn in &report.option_warnings {
            println!("  [warning] {warn}");
        }
        println!();
    }
    print_checkout_preview(&report.preview);
    println!(
        "Cart prepared. Run `dashctl checkout` to review and explicitly confirm placing the order."
    );
    Ok(())
}

fn print_orders(orders: &[OrderSummary], json: bool, quiet: bool) {
    if json {
        println!("{}", serde_json::to_string_pretty(orders).unwrap());
        return;
    }
    if orders.is_empty() {
        if !quiet {
            println!("No orders found.");
        }
        return;
    }
    println!(
        "{:<18} {:<24} {:<16} {:<10} Created",
        "Order ID", "Restaurant", "Status", "Total"
    );
    println!("{}", "-".repeat(86));
    for o in orders {
        println!(
            "{:<18} {:<24} {:<16} {:<10} {}",
            truncate(&o.order_uuid, 17),
            truncate(&o.store_name, 23),
            truncate(&o.status, 15),
            truncate(&o.total_display, 9),
            truncate(&o.created_at, 20)
        );
    }
}

fn print_tracking(info: &crate::api::models::OrderTrackingInfo) {
    println!("Order:      {}", info.order_uuid);
    println!("Restaurant: {}", info.store_name);
    println!("Status:     {}", info.status);
    println!("Stage:      {}", info.preparation_stage);
    if let Some(d) = &info.dasher_name {
        println!("Dasher:     {d}");
    }
    if let Some(eta) = &info.eta_display {
        println!("ETA:        {eta}");
    }
    println!("Web URL:    {}", info.tracking_url);
    println!("Cancel:     {}", info.cancellation.policy_summary);
}
