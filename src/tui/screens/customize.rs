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
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(6), Constraint::Min(6)])
        .split(area);

    let header_lines = if let Some(d) = &app.item_details {
        vec![
            Line::from(format!("{} — {}  (Qty: {})", d.name, d.display_price, app.customize_qty)),
            Line::from(d.description.clone()),
            Line::from("Space: toggle option  |  +/-: quantity  |  Enter: add to cart  |  r: add & replace conflicting cart"),
        ]
    } else {
        vec![Line::from("Loading item...")]
    };
    f.render_widget(
        Paragraph::new(header_lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("Customize Item"),
            )
            .wrap(Wrap { trim: true }),
        chunks[0],
    );

    let items: Vec<ListItem> = if app.customize_options.is_empty() {
        vec![ListItem::new(
            "No modifiers required. Press Enter to add to cart.",
        )]
    } else {
        app.customize_options
            .iter()
            .map(|(grp, opt, req)| {
                let mark = if app.selected_option_ids.contains(&opt.id) {
                    "[x]"
                } else {
                    "[ ]"
                };
                let req_tag = if *req { "*" } else { " " };
                let price = if opt.price_cents > 0 {
                    format!(" +{}", format_money(opt.price_cents, &app.currency))
                } else {
                    String::new()
                };
                ListItem::new(format!("{mark} {req_tag} [{grp}] {}{price}", opt.name))
            })
            .collect()
    };

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Modifiers (* = required group)"),
        )
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    let mut state = ListState::default();
    if !app.customize_options.is_empty() {
        state.select(Some(app.customize_idx));
    }
    f.render_stateful_widget(list, chunks[1], &mut state);
}
