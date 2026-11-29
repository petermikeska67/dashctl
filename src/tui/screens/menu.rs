use crate::tui::app::App;
use crate::utils::formatting::{format_money, truncate};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
    Frame,
};

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let panes = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
        .split(area);

    let items: Vec<ListItem> = app
        .flat_menu_items
        .iter()
        .map(|(cat, item)| {
            let price = if item.display_price.is_empty() {
                format_money(item.price_cents, &app.currency)
            } else {
                item.display_price.clone()
            };
            ListItem::new(format!(
                "[{}] {:<28} {:>8}",
                truncate(cat, 10),
                truncate(&item.name, 28),
                price
            ))
        })
        .collect();

    let title = app
        .selected_store
        .as_ref()
        .map(|s| format!("Menu — {}", s.name))
        .unwrap_or_else(|| "Menu".into());

    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(title))
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    let mut state = ListState::default();
    if !app.flat_menu_items.is_empty() {
        state.select(Some(app.menu_idx));
    }
    f.render_stateful_widget(list, panes[0], &mut state);

    let detail_lines = if let Some((cat, item)) = app.flat_menu_items.get(app.menu_idx) {
        let price = if item.display_price.is_empty() {
            format_money(item.price_cents, &app.currency)
        } else {
            item.display_price.clone()
        };
        vec![
            Line::from(format!("Item:        {}", item.name)),
            Line::from(format!("Category:    {cat}")),
            Line::from(format!("Price:       {price}")),
            Line::from(format!("Item ID:     {}", item.id)),
            Line::from(format!(
                "Available:   {}",
                if item.available { "Yes" } else { "No" }
            )),
            Line::from(""),
            Line::from(item.description.clone()),
            Line::from(""),
            Line::from("Press Enter to customize & add to cart."),
        ]
    } else {
        vec![Line::from("No menu items.")]
    };

    let detail = Paragraph::new(detail_lines)
        .block(Block::default().borders(Borders::ALL).title("Item Details"))
        .wrap(Wrap { trim: true });
    f.render_widget(detail, panes[1]);
}
