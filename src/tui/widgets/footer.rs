use crate::tui::app::App;
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let content = if app.search_mode {
        Line::from(vec![
            Span::styled("Search (/): ", Style::default().fg(Color::Cyan)),
            Span::raw(&app.search_query),
            Span::styled(
                "█  (Enter to search, Esc to cancel)",
                Style::default().fg(Color::DarkGray),
            ),
        ])
    } else if let Some(err) = &app.error_message {
        Line::from(vec![
            Span::styled("Error: ", Style::default().fg(Color::Red)),
            Span::styled(err.replace('\n', " "), Style::default().fg(Color::LightRed)),
        ])
    } else {
        Line::from(vec![
            Span::styled(&app.status_message, Style::default().fg(Color::Green)),
            Span::raw("   |   "),
            Span::styled(
                "↑↓:nav  Enter:select  Esc:back  /:search  c:cart  o:orders  ?:help  q:quit",
                Style::default().fg(Color::Gray),
            ),
        ])
    };

    let block = Block::default().borders(Borders::ALL);
    f.render_widget(Paragraph::new(content).block(block), area);
}
