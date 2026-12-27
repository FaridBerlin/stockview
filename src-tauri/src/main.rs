// Without this, Windows would open a console next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod market;

use std::time::{SystemTime, UNIX_EPOCH};

use stock_view_engine::SampleFeed;

fn main() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    tauri::Builder::default()
        .manage(market::Market::new(Box::new(SampleFeed::new(now))))
        .invoke_handler(tauri::generate_handler![
            market::feed_label,
            market::search,
            market::quotes,
            market::open_chart,
            market::subscribe,
        ])
        .run(tauri::generate_context!())
        .expect("Stock View could not start");
}
