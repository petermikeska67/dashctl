use crate::tui::app::{App, Screen};
use crate::tui::screens;
use crate::tui::widgets;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::Frame;

pub fn draw_ui(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(3),
        ])
        .split(f.area());

    widgets::header::render(f, chunks[0], app);

    match app.screen {
        Screen::Restaurants => screens::restaurants::render(f, chunks[1], app),
        Screen::Menu => screens::menu::render(f, chunks[1], app),
        Screen::Customize => screens::customize::render(f, chunks[1], app),
        Screen::Cart => screens::cart::render(f, chunks[1], app),
        Screen::Checkout => screens::checkout::render(f, chunks[1], app),
        Screen::Orders => screens::orders::render(f, chunks[1], app),
    }

    widgets::footer::render(f, chunks[2], app);

    if app.show_help {
        widgets::help_modal::render(f, centered_rect(68, 60, f.area()));
    } else if app.confirm_order_modal {
        screens::checkout::render_confirm_modal(f, centered_rect(60, 42, f.area()), app);
    }
}

pub fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}
