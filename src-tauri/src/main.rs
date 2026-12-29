// Without this, Windows would open a console next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod keys;
mod market;

fn main() {
    let bridge = bridge::Bridge::default();
    #[cfg(all(debug_assertions, unix))]
    bridge.listen();
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(market::Market::new(market::sample()))
        .manage(bridge)
        .invoke_handler(tauri::generate_handler![
            market::start,
            market::connect_alpaca,
            market::disconnect_alpaca,
            market::connect_europe,
            market::disconnect_europe,
            market::search,
            market::describe,
            market::quotes,
            market::watch,
            market::open_chart,
            market::find_levels,
            market::find_trend_lines,
            market::methods,
            market::apply_method,
            market::measure,
            market::subscribe,
            bridge::serve_commands,
            bridge::answer_command,
        ])
        .run(tauri::generate_context!())
        .expect("Stock View could not start");
}
