use crate::api::cart::get_primary_cart;
use crate::api::client::DashApiClient;
use crate::api::models::{CheckoutPreview, OrderSubmission, SubmitOrderRequest};
use crate::error::{DashError, Result};
use crate::utils::formatting::format_money;
use sha2::{Digest, Sha256};

pub async fn preview_checkout(client: &DashApiClient, tip_cents: i64) -> Result<CheckoutPreview> {
    if tip_cents < 0 {
        return Err(DashError::Validation("Tip cannot be negative".into()));
    }
    let cart = get_primary_cart(client).await?;
    if cart.items.is_empty() {
        return Err(DashError::CartNotFound(" (cart has no items)".into()));
    }
    client.backend().preview_checkout(&cart.id, tip_cents).await
}

/// Submit an order ONLY after explicit user confirmation against a specific `expected_total_cents`.
/// Re-prices the cart immediately before submission and aborts if the price changed.
/// Enforces local SQLite idempotency tracking so duplicate submissions are prevented.
pub async fn submit_confirmed_order(
    client: &DashApiClient,
    confirmed_preview: &CheckoutPreview,
    idempotency_key: &str,
) -> Result<OrderSubmission> {
    // 1. Check idempotency ledger first.
    let req_hash = compute_order_hash(confirmed_preview);
    if let Some(existing) = client.db.get_idempotency(idempotency_key)? {
        if existing.request_hash != req_hash {
            return Err(DashError::DuplicateOrderPrevented(format!(
                "Idempotency key `{idempotency_key}` already exists for a different checkout"
            )));
        }
        if existing.status == "completed" {
            if let Some(json) = existing.response_json {
                if let Ok(sub) = serde_json::from_str::<OrderSubmission>(&json) {
                    return Ok(sub);
                }
            }
            return Err(DashError::DuplicateOrderPrevented(
                "Order was already submitted with this idempotency key".into(),
            ));
        }
        if existing.status == "ambiguous" || existing.status == "in_flight" {
            return Err(DashError::OrderAmbiguous(
                "Previous submission with this idempotency key did not confirm completion".into(),
            ));
        }
    }

    // 2. Re-fetch authoritative server pricing right before submission.
    let latest = client
        .backend()
        .preview_checkout(&confirmed_preview.cart_id, confirmed_preview.tip_cents)
        .await?;

    if latest.total_cents != confirmed_preview.total_cents {
        return Err(DashError::PriceChanged {
            expected: format_money(confirmed_preview.total_cents, &confirmed_preview.currency),
            actual: format_money(latest.total_cents, &latest.currency),
        });
    }

    // 3. Reserve idempotency record BEFORE sending the non-idempotent submit request.
    client
        .db
        .reserve_idempotency(idempotency_key, &latest.cart_id, &req_hash)?;

    let req = SubmitOrderRequest {
        cart_id: latest.cart_id.clone(),
        store_id: latest.store_id.clone(),
        expected_total_cents: latest.total_cents,
        tip_cents: latest.tip_cents,
        payment_method_id: latest.payment_method_id.clone(),
        idempotency_key: idempotency_key.to_string(),
    };

    match client.backend().submit_order(&req).await {
        Ok(mut sub) => {
            if sub.store_name.is_empty() {
                sub.store_name = latest.store_name;
            }
            let resp_json = serde_json::to_string(&sub).ok();
            let _ = client.db.complete_idempotency(
                idempotency_key,
                "completed",
                Some(&sub.order_uuid),
                resp_json.as_deref(),
            );
            Ok(sub)
        }
        Err(DashError::OrderAmbiguous(msg)) => {
            let _ = client
                .db
                .complete_idempotency(idempotency_key, "ambiguous", None, None);
            Err(DashError::OrderAmbiguous(msg))
        }
        Err(e) => {
            let _ = client
                .db
                .complete_idempotency(idempotency_key, "failed", None, None);
            Err(e)
        }
    }
}

fn compute_order_hash(preview: &CheckoutPreview) -> String {
    let mut hasher = Sha256::new();
    hasher.update(preview.cart_id.as_bytes());
    hasher.update(preview.store_id.as_bytes());
    hasher.update(preview.total_cents.to_le_bytes());
    hasher.update(preview.tip_cents.to_le_bytes());
    format!("{:x}", hasher.finalize())
}
