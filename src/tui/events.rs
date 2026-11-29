use crate::api::client::DashApiClient;
use crate::error::Result;
use crate::tui::app::{App, Screen};
use crate::tui::layout::draw_ui;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{backend::Backend, Terminal};
use std::time::Duration;

pub async fn run_event_loop<B: Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
    client: &DashApiClient,
) -> Result<()> {
    app.load_initial(client).await;

    loop {
        terminal
            .draw(|f| draw_ui(f, app))
            .map_err(|e| crate::error::DashError::General(std::io::Error::other(e.to_string())))?;

        if app.should_quit {
            break;
        }

        if event::poll(Duration::from_millis(100))
            .map_err(|e| crate::error::DashError::General(std::io::Error::other(e.to_string())))?
        {
            if let Event::Key(key) = event::read().map_err(|e| {
                crate::error::DashError::General(std::io::Error::other(e.to_string()))
            })? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                handle_key(app, client, key.code).await;
            }
        }
    }
    Ok(())
}

async fn handle_key(app: &mut App, client: &DashApiClient, code: KeyCode) {
    if app.show_help {
        match code {
            KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') => app.show_help = false,
            _ => {}
        }
        return;
    }

    if app.search_mode {
        match code {
            KeyCode::Esc => {
                app.search_mode = false;
            }
            KeyCode::Enter => {
                app.search_mode = false;
                app.run_search(client).await;
            }
            KeyCode::Backspace => {
                app.search_query.pop();
            }
            KeyCode::Char(c) => {
                app.search_query.push(c);
            }
            _ => {}
        }
        return;
    }

    if app.confirm_order_modal {
        match code {
            KeyCode::Left | KeyCode::Right | KeyCode::Tab => {
                app.confirm_selected_yes = !app.confirm_selected_yes;
            }
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                app.confirm_selected_yes = true;
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                app.confirm_selected_yes = false;
                app.confirm_order_modal = false;
                app.status_message = "Order cancelled (default No).".into();
            }
            KeyCode::Enter => {
                app.submit_confirmed_from_modal(client).await;
            }
            _ => {}
        }
        return;
    }

    match code {
        KeyCode::Char('q') => app.should_quit = true,
        KeyCode::Char('?') => app.show_help = true,
        KeyCode::Esc => app.go_back(),
        KeyCode::Char('/') => {
            if matches!(app.screen, Screen::Restaurants | Screen::Menu) {
                app.search_mode = true;
            }
        }
        KeyCode::Char('c') => app.open_cart(client).await,
        KeyCode::Char('o') => app.open_orders(client).await,
        KeyCode::Up => move_selection(app, client, -1).await,
        KeyCode::Down => move_selection(app, client, 1).await,
        KeyCode::Char(' ') => {
            if app.screen == Screen::Customize {
                app.toggle_current_option();
            }
        }
        KeyCode::Char('+') | KeyCode::Char('=') => match app.screen {
            Screen::Customize => app.customize_qty = (app.customize_qty + 1).min(99),
            Screen::Cart => app.cart_adjust_qty(client, 1).await,
            Screen::Checkout => {
                app.tip_cents += 100;
                app.open_checkout_preview(client).await;
            }
            _ => {}
        },
        KeyCode::Char('-') => match app.screen {
            Screen::Customize => app.customize_qty = app.customize_qty.saturating_sub(1).max(1),
            Screen::Cart => app.cart_adjust_qty(client, -1).await,
            Screen::Checkout => {
                app.tip_cents = (app.tip_cents - 100).max(0);
                app.open_checkout_preview(client).await;
            }
            _ => {}
        },
        KeyCode::Char('x') => {
            if app.screen == Screen::Cart {
                app.cart_clear(client).await;
            }
        }
        KeyCode::Char('r') => {
            if app.screen == Screen::Orders {
                app.reorder_selected(client).await;
            } else if app.screen == Screen::Customize {
                app.add_customized_to_cart(client, true).await;
            }
        }
        KeyCode::Enter => match app.screen {
            Screen::Restaurants => app.open_selected_restaurant(client).await,
            Screen::Menu => app.open_selected_item(client).await,
            Screen::Customize => app.add_customized_to_cart(client, false).await,
            Screen::Cart => app.open_checkout_preview(client).await,
            Screen::Checkout => {
                app.confirm_selected_yes = false; // Always default to No!
                app.confirm_order_modal = true;
            }
            Screen::Orders => app.refresh_selected_order_tracking(client).await,
        },
        _ => {}
    }
}

async fn move_selection(app: &mut App, client: &DashApiClient, delta: isize) {
    match app.screen {
        Screen::Restaurants => {
            app.restaurant_idx = step_idx(app.restaurant_idx, app.restaurants.len(), delta);
        }
        Screen::Menu => {
            app.menu_idx = step_idx(app.menu_idx, app.flat_menu_items.len(), delta);
        }
        Screen::Customize => {
            app.customize_idx = step_idx(app.customize_idx, app.customize_options.len(), delta);
        }
        Screen::Cart => {
            let len = app.cart.as_ref().map(|c| c.items.len()).unwrap_or(0);
            app.cart_idx = step_idx(app.cart_idx, len, delta);
        }
        Screen::Orders => {
            app.order_idx = step_idx(app.order_idx, app.orders.len(), delta);
            app.refresh_selected_order_tracking(client).await;
        }
        Screen::Checkout => {}
    }
}

fn step_idx(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let next = (current as isize + delta).clamp(0, (len - 1) as isize);
    next as usize
}
