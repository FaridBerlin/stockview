use crate::{Bar, Market};

const FEWEST: u8 = 2;
const MOST: u8 = 4;
/// How many of the newest bars are looked at.
const LOOKBACK: usize = 100;

/// How many decimals the prices of a stock need. E.ON trades in half cents, for example, so two would
/// show 19.325 as 19.33.
///
/// A few trades happen between the steps of an exchange, halfway between buyers and sellers. They don't
/// count, as long as four in five prices fit.
pub fn decimals(market: Market, bars: &[Bar]) -> u8 {
    // US stocks trade in cents, but many reported trades are a fraction off.
    if market == Market::NewYork {
        return FEWEST;
    }
    let bars = &bars[bars.len().saturating_sub(LOOKBACK)..];
    let prices = || bars.iter().flat_map(|b| [b.open, b.close]);
    let fits = |digits: &u8| {
        let off = prices().filter(|p| (round_to(*p, *digits) - p).abs() > 1e-7).count();
        off * 5 <= prices().count()
    };
    (FEWEST..MOST).find(fits).unwrap_or(MOST)
}

pub(crate) fn round_to(price: f64, decimals: u8) -> f64 {
    let scale = 10_f64.powi(decimals.into());
    (price * scale).round() / scale
}

#[cfg(test)]
mod tests {
    use super::*;

    fn needed(market: Market, prices: &[f64]) -> u8 {
        let bar = |p: &f64| Bar { time: 0, open: *p, high: *p, low: *p, close: *p, volume: 1.0 };
        decimals(market, &prices.iter().map(bar).collect::<Vec<_>>())
    }

    #[test]
    fn follows_the_steps_of_the_prices() {
        assert_eq!(needed(Market::Frankfurt, &[264.9, 264.85, 265.2]), 2);
        assert_eq!(needed(Market::Frankfurt, &[19.32, 19.315, 19.33, 19.325]), 3);
        assert_eq!(needed(Market::Paris, &[0.8125, 0.8128, 0.8131]), 4);
        assert_eq!(needed(Market::Paris, &[]), 2);
    }

    #[test]
    fn ignores_a_few_prices_between_the_steps() {
        assert_eq!(needed(Market::London, &[571.6, 571.7, 559.034, 570.6, 572.0]), 2);
        assert_eq!(needed(Market::NewYork, &[10.125, 10.135]), 2);
    }
}
