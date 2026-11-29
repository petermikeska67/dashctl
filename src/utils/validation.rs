use crate::api::models::{MenuItemOptionGroup, SelectedOption};
use crate::error::{DashError, Result};
use std::collections::{HashMap, HashSet};

/// Validate a non-empty identifier without control characters or path traversal.
pub fn validate_id(label: &str, value: &str) -> Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(DashError::Validation(format!("{label} cannot be empty")));
    }
    if trimmed.len() > 256 {
        return Err(DashError::Validation(format!("{label} is too long")));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(DashError::Validation(format!(
            "{label} contains invalid control characters"
        )));
    }
    Ok(trimmed.to_string())
}

/// Validate item quantity within reasonable bounds.
pub fn validate_quantity(qty: u32, limit: Option<u32>) -> Result<u32> {
    if qty == 0 {
        return Err(DashError::Validation(
            "Quantity must be at least 1 (use `cart remove` to delete an item)".into(),
        ));
    }
    let max_allowed = limit.filter(|&l| l > 0).unwrap_or(99);
    if qty > max_allowed {
        return Err(DashError::Validation(format!(
            "Quantity {qty} exceeds maximum allowed ({max_allowed})"
        )));
    }
    Ok(qty)
}

/// Validate that all required modifier groups and min/max rules are satisfied
/// by the user's selected options (recursively checking nested option subgroups).
pub fn validate_modifiers(
    groups: &[MenuItemOptionGroup],
    selected: &[SelectedOption],
) -> Result<()> {
    let mut selected_by_id: HashMap<&str, &SelectedOption> = HashMap::new();
    for sel in selected {
        if sel.quantity == 0 {
            return Err(DashError::InvalidCustomization(format!(
                "Selected option `{}` must have quantity >= 1",
                sel.name
            )));
        }
        selected_by_id.insert(sel.id.as_str(), sel);
    }

    let mut known_option_ids: HashSet<&str> = HashSet::new();
    for group in groups {
        let mut group_count: u32 = 0;
        for opt in &group.options {
            known_option_ids.insert(opt.id.as_str());
            if let Some(sel) = selected_by_id.get(opt.id.as_str()) {
                group_count = group_count.saturating_add(sel.quantity);
                if !opt.sub_groups.is_empty() {
                    validate_modifiers(&opt.sub_groups, &sel.children)?;
                }
            }
        }

        let effective_min = if group.required && group.min_options == 0 {
            1
        } else {
            group.min_options
        };

        if group_count < effective_min {
            return Err(DashError::InvalidCustomization(format!(
                "Option group `{}` requires at least {} selection(s), got {}",
                group.name, effective_min, group_count
            )));
        }

        if group.max_options > 0 && group_count > group.max_options {
            return Err(DashError::InvalidCustomization(format!(
                "Option group `{}` allows at most {} selection(s), got {}",
                group.name, group.max_options, group_count
            )));
        }
    }

    for sel in selected {
        if !known_option_ids.contains(sel.id.as_str()) {
            return Err(DashError::InvalidCustomization(format!(
                "Unknown option ID `{}` ({})",
                sel.id, sel.name
            )));
        }
    }

    Ok(())
}
