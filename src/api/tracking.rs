use crate::api::client::DashApiClient;
use crate::api::models::OrderTrackingInfo;
use crate::error::Result;
use std::time::Duration;

pub async fn get_tracking(client: &DashApiClient, order_uuid: &str) -> Result<OrderTrackingInfo> {
    client.backend().get_order_tracking(order_uuid).await
}

/// Compute next polling interval with bounded exponential backoff on consecutive errors
/// or unchanged states, respecting configured minimums to avoid aggressive polling.
pub fn next_poll_interval(base_secs: u64, max_secs: u64, consecutive_errors: u32) -> Duration {
    let mult = 2u64.saturating_pow(consecutive_errors.min(4));
    let secs = base_secs
        .saturating_mul(mult)
        .clamp(5, max_secs.max(base_secs));
    Duration::from_secs(secs)
}
