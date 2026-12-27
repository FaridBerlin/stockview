// Without this, Windows would open a console next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod keys;
mod market;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(market::Market::new(market::sample()))
        .invoke_handler(tauri::generate_handler![
            market::start,
            market::connect_alpaca,
            market::disconnect_alpaca,
            market::search,
            market::describe,
            market::quotes,
            market::watch,
            market::open_chart,
            market::find_levels,
            market::find_trend_lines,
            market::methods,
            market::apply_method,
            market::subscribe,
        ])
        .run(tauri::generate_context!())
        .expect("Stock View could not start");
}
