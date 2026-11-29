pub mod app;
pub mod events;
pub mod layout;
pub mod screens;
pub mod widgets;

use crate::api::client::DashApiClient;
use crate::error::Result;
use crossterm::{
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io;

pub async fn run_tui(client: &DashApiClient) -> Result<()> {
    enable_raw_mode().map_err(crate::error::DashError::General)?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(crate::error::DashError::General)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(crate::error::DashError::General)?;

    let mut app = app::App::new(client);
    app.init().await;

    let res = events::run_event_loop(&mut terminal, &mut app, client).await;

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();

    res
}
