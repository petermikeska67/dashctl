use crate::tui::app::{App, Screen};
use crate::utils::formatting::format_money;
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let screen_name = match app.screen {
        Screen::Restaurants => "Restaurants",
        Screen::Menu => "Menu",
        Screen::Customize => "Customize Item",
        Screen::Cart => "Cart",
        Screen::Checkout => "Checkout Preview",
        Screen::Orders => "Orders & Tracking",
    };

    let cart_badge = match &app.cart {
        Some(c) if !c.items.is_empty() => format!(
            "Cart: {} item(s) ({})",
            c.items.iter().map(|i| i.quantity).sum::<u32>(),
            format_money(c.subtotal_cents, &c.currency)
        ),
        _ => "Cart: empty".into(),
    };

    let line = Line::from(vec![
        Span::styled(
            " dashctl ",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Red)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!(
            "  {screen_name}  |  backend: {}  |  ",
            app.backend_label
        )),
        Span::styled(cart_badge, Style::default().fg(Color::Yellow)),
    ]);

    let block = Block::default()
        .borders(Borders::ALL)
        .title("DoorDash Consumer Client");
    f.render_widget(Paragraph::new(line).block(block), area);
}
