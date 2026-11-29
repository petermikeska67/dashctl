use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

pub fn render(f: &mut Frame, area: Rect) {
    f.render_widget(Clear, area);
    let lines = vec![
        Line::from("Global Controls:"),
        Line::from("  ↑ / ↓      Move selection"),
        Line::from("  Enter      Select / Open / Proceed"),
        Line::from("  Esc        Go back / Cancel modal"),
        Line::from("  /          Search restaurants or menu items"),
        Line::from("  c          Open active Cart"),
        Line::from("  o          Open Orders & Tracking"),
        Line::from("  ?          Toggle this help dialog"),
        Line::from("  q          Quit dashctl UI"),
        Line::from(""),
        Line::from("Customize / Cart / Checkout:"),
        Line::from("  Space      Toggle modifier option"),
        Line::from("  + / -      Adjust quantity (or tip on Checkout)"),
        Line::from("  x          Clear cart"),
        Line::from("  r          Reorder selected order (or replace conflicting cart)"),
    ];
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .title("Keyboard Help (Esc to close)");
    let p = Paragraph::new(lines).style(Style::default()).block(block);
    f.render_widget(p, area);
}
