use crate::api::checkout::{preview_checkout, submit_confirmed_order};
use crate::api::client::DashApiClient;
use crate::api::models::CheckoutPreview;
use crate::cli::{CheckoutAction, CheckoutArgs};
use crate::error::{DashError, Result};
use crate::utils::formatting::{format_money, summary_line};
use std::io::{self, BufRead, IsTerminal, Write};
use uuid::Uuid;

pub async fn run(
    client: &DashApiClient,
    args: CheckoutArgs,
    json: bool,
    quiet: bool,
) -> Result<()> {
    match args.action {
        Some(CheckoutAction::Preview { tip_cents }) => {
            let preview = preview_checkout(client, tip_cents).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&preview).unwrap());
            } else {
                print_checkout_preview(&preview);
            }
        }
        None => {
            // CRITICAL SAFETY REQUIREMENT:
            // Never place an order automatically or non-interactively!
            if json || !io::stdin().is_terminal() {
                return Err(DashError::Validation(
                    "Interactive terminal confirmation is required before placing an order. Run `dashctl checkout preview --json` to inspect pricing, then run `dashctl checkout` interactively."
                        .into(),
                ));
            }

            let mut preview = preview_checkout(client, args.tip_cents).await?;
            let idempotency_key = format!("dashctl-{}", Uuid::new_v4());

            loop {
                print_order_confirmation_box(&preview);
                print!("Place this order? [y/N] ");
                io::stdout().flush().ok();

                let mut input = String::new();
                io::stdin().lock().read_line(&mut input).map_err(|e| {
                    DashError::Validation(format!("Failed reading confirmation: {e}"))
                })?;

                if !matches!(input.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
                    return Err(DashError::UserCancelled);
                }

                // Second explicit safety check if price changed on server before submission.
                match submit_confirmed_order(client, &preview, &idempotency_key).await {
                    Ok(sub) => {
                        if !quiet {
                            println!("\nOrder submitted!");
                            println!("  Order ID: {}", sub.order_uuid);
                            println!(
                                "  Total:    {}",
                                format_money(sub.total_cents, &sub.currency)
                            );
                            println!("  Payment:  {}", sub.payment_status);
                            println!("  Tracking: {}", sub.tracking_url);
                        }
                        return Ok(());
                    }
                    Err(DashError::PriceChanged { expected, actual }) => {
                        eprintln!(
                            "\nWARNING: Authoritative server total changed from {expected} to {actual}!"
                        );
                        eprintln!(
                            "Refreshing summary — explicit confirmation is required again.\n"
                        );
                        preview = preview_checkout(client, args.tip_cents).await?;
                        continue;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
    }
    Ok(())
}

pub fn print_checkout_preview(p: &CheckoutPreview) {
    print_order_confirmation_box(p);
}

pub fn print_order_confirmation_box(p: &CheckoutPreview) {
    let w = 44;
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!("         ORDER CONFIRMATION");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!();
    println!("Restaurant: {}", p.store_name);
    println!("Delivery to: {}", p.delivery_address);
    println!("Payment: {}", p.payment_summary);
    println!();

    for item in &p.items {
        let label = format!("{}x {}", item.quantity, item.name);
        let price = format_money(item.total_price_cents, &p.currency);
        println!("{}", summary_line(&label, &price, w));
        for opt in &item.selected_options {
            println!("   + {}", opt.name);
        }
    }
    println!();
    println!(
        "{}",
        summary_line("Subtotal", &format_money(p.subtotal_cents, &p.currency), w)
    );
    println!(
        "{}",
        summary_line(
            "Delivery fee",
            &format_money(p.delivery_fee_cents, &p.currency),
            w
        )
    );
    println!(
        "{}",
        summary_line(
            "Service fee",
            &format_money(p.service_fee_cents, &p.currency),
            w
        )
    );
    println!(
        "{}",
        summary_line("Tax", &format_money(p.tax_cents, &p.currency), w)
    );
    if p.discount_cents > 0 {
        println!(
            "{}",
            summary_line(
                "Discounts",
                &format!("-{}", format_money(p.discount_cents, &p.currency)),
                w
            )
        );
    }
    if p.credits_cents > 0 {
        println!(
            "{}",
            summary_line(
                "Credits",
                &format!("-{}", format_money(p.credits_cents, &p.currency)),
                w
            )
        );
    }
    println!(
        "{}",
        summary_line("Tip", &format_money(p.tip_cents, &p.currency), w)
    );
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!(
        "{}",
        summary_line("TOTAL", &format_money(p.total_cents, &p.currency), w)
    );
    println!();
    println!("Estimated delivery: {}", p.eta_display);
    println!();
}
