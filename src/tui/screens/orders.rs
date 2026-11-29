use crate::tui::app::App;
use crate::utils::formatting::truncate;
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
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);

    let items: Vec<ListItem> = app
        .orders
        .iter()
        .map(|o| {
            ListItem::new(format!(
                "{:<22} {:<15} {:>8}",
                truncate(&o.store_name, 22),
                truncate(&o.status, 15),
                o.total_display
            ))
        })
        .collect();

    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title("Orders"))
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    let mut state = ListState::default();
    if !app.orders.is_empty() {
        state.select(Some(app.order_idx));
    }
    f.render_stateful_widget(list, panes[0], &mut state);

    let mut lines = Vec::new();
    if let Some(t) = &app.tracking_info {
        lines.push(Line::from(format!("Order ID: {}", t.order_uuid)));
        lines.push(Line::from(format!("Store:    {}", t.store_name)));
        lines.push(Line::from(format!("Status:   {}", t.status)));
        lines.push(Line::from(format!("Stage:    {}", t.preparation_stage)));
        if let Some(d) = &t.dasher_name {
            lines.push(Line::from(format!("Dasher:   {d}")));
        }
        if let Some(eta) = &t.eta_display {
            lines.push(Line::from(format!("ETA:      {eta}")));
        }
        lines.push(Line::from(format!("URL:      {}", t.tracking_url)));
        lines.push(Line::from(""));
        lines.push(Line::from(format!(
            "Cancel:   {}",
            t.cancellation.policy_summary
        )));
    } else if let Some(o) = app.orders.get(app.order_idx) {
        lines.push(Line::from(format!("Order ID: {}", o.order_uuid)));
        lines.push(Line::from(format!("Store:    {}", o.store_name)));
        lines.push(Line::from(format!("Status:   {}", o.status)));
        lines.push(Line::from(format!("Total:    {}", o.total_display)));
    } else {
        lines.push(Line::from("No orders found."));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(
        "Enter: refresh tracking  |  r: reorder (builds cart & preview)",
    ));

    f.render_widget(
        Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("Order Tracking"),
            )
            .wrap(Wrap { trim: true }),
        panes[1],
    );
}
