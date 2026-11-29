use crate::tui::app::App;
use crate::utils::formatting::{format_money, summary_line};
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let Some(p) = &app.checkout_preview else {
        f.render_widget(
            Paragraph::new("No checkout preview loaded.")
                .block(Block::default().borders(Borders::ALL).title("Checkout")),
            area,
        );
        return;
    };

    let w = 48;
    let mut lines = vec![
        Line::from(format!("Restaurant:  {}", p.store_name)),
        Line::from(format!("Delivery to: {}", p.delivery_address)),
        Line::from(format!("Payment:     {}", p.payment_summary)),
        Line::from(format!("ETA:         {}", p.eta_display)),
        Line::from(""),
    ];
    for item in &p.items {
        lines.push(Line::from(summary_line(
            &format!("{}x {}", item.quantity, item.name),
            &format_money(item.total_price_cents, &p.currency),
            w,
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(summary_line(
        "Subtotal",
        &format_money(p.subtotal_cents, &p.currency),
        w,
    )));
    lines.push(Line::from(summary_line(
        "Delivery fee",
        &format_money(p.delivery_fee_cents, &p.currency),
        w,
    )));
    lines.push(Line::from(summary_line(
        "Service fee",
        &format_money(p.service_fee_cents, &p.currency),
        w,
    )));
    lines.push(Line::from(summary_line(
        "Tax",
        &format_money(p.tax_cents, &p.currency),
        w,
    )));
    lines.push(Line::from(summary_line(
        "Tip (+/- to adjust)",
        &format_money(p.tip_cents, &p.currency),
        w,
    )));
    lines.push(Line::from(
        "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━",
    ));
    lines.push(Line::from(Span::styled(
        summary_line("TOTAL", &format_money(p.total_cents, &p.currency), w),
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(
        "Press Enter to open order confirmation dialog (default: No).",
    ));

    f.render_widget(
        Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("Checkout Preview"),
            )
            .wrap(Wrap { trim: false }),
        area,
    );
}

pub fn render_confirm_modal(f: &mut Frame, area: Rect, app: &App) {
    f.render_widget(Clear, area);
    let total_str = app
        .checkout_preview
        .as_ref()
        .map(|p| format_money(p.total_cents, &p.currency))
        .unwrap_or_default();
    let store = app
        .checkout_preview
        .as_ref()
        .map(|p| p.store_name.as_str())
        .unwrap_or("Restaurant");

    let no_style = if !app.confirm_selected_yes {
        Style::default()
            .bg(Color::Red)
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };
    let yes_style = if app.confirm_selected_yes {
        Style::default()
            .bg(Color::Green)
            .fg(Color::Black)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };

    let lines = vec![
        Line::from(Span::styled(
            "EXPLICIT ORDER CONFIRMATION REQUIRED",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(format!("Restaurant: {store}")),
        Line::from(format!("Total charge: {total_str}")),
        Line::from(""),
        Line::from("Place this order? (Default is No)"),
        Line::from(""),
        Line::from(vec![
            Span::styled("  [ No ]  ", no_style),
            Span::raw("    "),
            Span::styled("  [ Yes, Place Order ]  ", yes_style),
        ]),
        Line::from(""),
        Line::from("Tab/←/→ or y/n to choose, Enter to confirm, Esc to cancel."),
    ];

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title("Confirm Order");
    f.render_widget(
        Paragraph::new(lines).block(block).wrap(Wrap { trim: true }),
        area,
    );
}
