use crate::tui::app::App;
use crate::utils::formatting::format_money;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Frame,
};

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(6), Constraint::Length(5)])
        .split(area);

    let Some(cart) = &app.cart else {
        f.render_widget(
            Paragraph::new("Your cart is empty. Browse restaurants to add items.")
                .block(Block::default().borders(Borders::ALL).title("Active Cart")),
            area,
        );
        return;
    };

    let items: Vec<ListItem> = cart
        .items
        .iter()
        .map(|it| {
            ListItem::new(format!(
                "{}x {:<36} {:>10}",
                it.quantity,
                it.name,
                format_money(it.total_price_cents, &cart.currency)
            ))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!("Cart — {} ({})", cart.store_name, cart.id)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    let mut state = ListState::default();
    if !cart.items.is_empty() {
        state.select(Some(app.cart_idx));
    }
    f.render_stateful_widget(list, chunks[0], &mut state);

    let summary = vec![
        Line::from(format!(
            "Subtotal: {}",
            format_money(cart.subtotal_cents, &cart.currency)
        )),
        Line::from(
            "Enter: checkout preview  |  +/-: adjust quantity  |  x: clear cart  |  Esc: back",
        ),
    ];
    f.render_widget(
        Paragraph::new(summary).block(Block::default().borders(Borders::ALL).title("Cart Actions")),
        chunks[1],
    );
}
