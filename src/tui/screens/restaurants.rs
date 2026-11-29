use crate::tui::app::App;
use crate::utils::formatting::format_money;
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
        .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
        .split(area);

    let items: Vec<ListItem> = app
        .restaurants
        .iter()
        .map(|r| {
            let rating = r
                .rating
                .map(|x| format!("★{x:.1}"))
                .unwrap_or_else(|| "     ".into());
            let eta = r
                .eta_minutes
                .map(|m| format!("{m}m"))
                .or_else(|| r.distance.clone())
                .unwrap_or_else(|| "-".into());
            let fee = r
                .delivery_fee_display
                .clone()
                .or_else(|| r.delivery_fee_cents.map(|c| format_money(c, &app.currency)))
                .unwrap_or_else(|| "-".into());
            ListItem::new(format!("{:<26} {:<6} {:<5} {}", r.name, rating, eta, fee))
        })
        .collect();

    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title("Restaurants"))
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    let mut state = ListState::default();
    if !app.restaurants.is_empty() {
        state.select(Some(app.restaurant_idx));
    }
    f.render_stateful_widget(list, panes[0], &mut state);

    let detail_lines = if let Some(r) = app.restaurants.get(app.restaurant_idx) {
        let mut lines = vec![
            Line::from(format!("Name:     {}", r.name)),
            Line::from(format!("Store ID: {}", r.id)),
            Line::from(format!("Cuisines: {}", r.cuisines.join(", "))),
        ];
        if let Some(rt) = r.rating {
            lines.push(Line::from(format!(
                "Rating:   {rt:.1}/5 {}",
                r.num_ratings.as_deref().unwrap_or("")
            )));
        }
        if let Some(eta) = r.eta_minutes {
            lines.push(Line::from(format!("ETA:      ~{eta} min")));
        }
        if let Some(fee) = r.delivery_fee_cents {
            lines.push(Line::from(format!(
                "Delivery: {}",
                format_money(fee, &app.currency)
            )));
        }
        if let Some(min) = r.min_order_cents {
            lines.push(Line::from(format!(
                "MinOrder: {}",
                format_money(min, &app.currency)
            )));
        }
        lines.push(Line::from(format!(
            "Status:   {}",
            match r.is_open {
                Some(true) => "Open",
                Some(false) => "Closed",
                None => "Unknown",
            }
        )));
        lines.push(Line::from(""));
        lines.push(Line::from("Press Enter to browse menu."));
        lines
    } else {
        vec![Line::from("No restaurants loaded. Press `/` to search.")]
    };

    let detail = Paragraph::new(detail_lines)
        .block(Block::default().borders(Borders::ALL).title("Details"))
        .wrap(Wrap { trim: true });
    f.render_widget(detail, panes[1]);
}
