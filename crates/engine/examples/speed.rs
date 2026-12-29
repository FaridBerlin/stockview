//! Prints how long the engine's main jobs take: `cargo run --release --example speed`.

use std::{
    hint::black_box,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use stock_view_engine::{Chart, Feed, Market, Method, SampleFeed, Timeframe, Trade};

fn main() {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock is after 1970").as_secs() as i64;
    let started = Instant::now();
    let feed = SampleFeed::new(now);
    println!("Create sample history    {:>10.1?}", started.elapsed());

    for timeframe in Timeframe::ALL {
        let bars = feed.history("NRDV", timeframe).expect("NRDV exists");
        let started = Instant::now();
        let mut chart = black_box(Chart::new(Market::NewYork, timeframe, &bars));
        let build = started.elapsed();

        let time = bars.last().expect("history is not empty").time;
        let trades = 100_000;
        let started = Instant::now();
        for i in 0..trades {
            chart.apply(&Trade { time, price: 100.0 + f64::from(i % 10), size: 1.0 });
            black_box(chart.tail());
        }
        println!(
            "{timeframe:?}: build from {} bars in {build:.1?}, apply one trade in {:.0?}",
            bars.len(),
            started.elapsed() / trades as u32
        );
        for method in Method::ALL {
            let started = Instant::now();
            if let Some(result) = method.apply(&chart, now) {
                println!(
                    "  {:<20} {:>4} setups in {:.1?}",
                    method.info().name,
                    result.setups.len(),
                    started.elapsed()
                );
            }
        }
    }
}
