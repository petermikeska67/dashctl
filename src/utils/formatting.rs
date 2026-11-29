/// Format integer cents into a human-readable currency string.
pub fn format_money(cents: i64, currency: &str) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    let major = abs / 100;
    let minor = abs % 100;
    let symbol = match currency.to_ascii_uppercase().as_str() {
        "EUR" => "€",
        "GBP" => "£",
        "CAD" => "CA$",
        "AUD" => "A$",
        _ => "$",
    };
    format!("{sign}{symbol}{major}.{minor:02}")
}

/// Truncate a string cleanly on UTF-8 char boundaries with an ellipsis.
pub fn truncate(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    if max_chars == 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

/// Render a right-aligned key-value receipt/summary line of fixed width.
pub fn summary_line(label: &str, value: &str, width: usize) -> String {
    let label_len = label.chars().count();
    let val_len = value.chars().count();
    let pad = width.saturating_sub(label_len + val_len).max(1);
    format!("{label}{}{value}", " ".repeat(pad))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_currency_correctly() {
        assert_eq!(format_money(1800, "USD"), "$18.00");
        assert_eq!(format_money(0, "USD"), "$0.00");
        assert_eq!(format_money(-250, "EUR"), "-€2.50");
        assert_eq!(format_money(3164, "EUR"), "€31.64");
    }

    #[test]
    fn truncates_utf8_safely() {
        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("hello world", 6), "hello…");
        assert_eq!(truncate("🍕🍔🌮", 2), "🍕…");
    }
}
