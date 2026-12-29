use crate::Market;

/// A European exchange whose stocks can be shown.
#[derive(Debug)]
pub struct Exchange {
    /// Sparcero's code for it, an operating MIC.
    pub mic: &'static str,
    /// Ends the symbols of its stocks, as in `SIE.DE`, because exchanges share tickers.
    pub suffix: &'static str,
    pub name: &'static str,
    /// The start of the ISINs of companies from this country.
    pub country: &'static str,
    /// What its stocks are quoted in, as long as Sparcero does not say.
    pub currency: &'static str,
    pub market: Market,
}

const fn exchange(
    mic: &'static str,
    suffix: &'static str,
    name: &'static str,
    country: &'static str,
    currency: &'static str,
    market: Market,
) -> Exchange {
    Exchange { mic, suffix, name, country, currency, market }
}

/// The largest first, which also come first among equally good matches of a search.
pub const EXCHANGES: &[Exchange] = &[
    exchange("XETR", "DE", "Xetra", "DE", "EUR", Market::Frankfurt),
    exchange("XLON", "L", "London", "GB", "GBX", Market::London),
    exchange("XPAR", "PA", "Paris", "FR", "EUR", Market::Paris),
    exchange("XAMS", "AS", "Amsterdam", "NL", "EUR", Market::Paris),
    exchange("XMIL", "MI", "Milan", "IT", "EUR", Market::Paris),
    exchange("BMEX", "MC", "Madrid", "ES", "EUR", Market::Paris),
    exchange("XSTO", "ST", "Stockholm", "SE", "SEK", Market::Stockholm),
    exchange("XCSE", "CO", "Copenhagen", "DK", "DKK", Market::Copenhagen),
    exchange("XHEL", "HE", "Helsinki", "FI", "EUR", Market::Helsinki),
    exchange("XOSL", "OL", "Oslo", "NO", "NOK", Market::Oslo),
    exchange("XBRU", "BR", "Brussels", "BE", "EUR", Market::Paris),
    exchange("XLIS", "LS", "Lisbon", "PT", "EUR", Market::Paris),
    exchange("XDUB", "IR", "Dublin", "IE", "EUR", Market::Paris),
    exchange("XWBO", "VI", "Vienna", "AT", "EUR", Market::Paris),
];

/// The ticker and exchange that a symbol such as `SIE.DE` stands for.
pub fn split(symbol: &str) -> Option<(String, &'static Exchange)> {
    let (ticker, suffix) = symbol.rsplit_once('.')?;
    let exchange = EXCHANGES.iter().find(|e| e.suffix.eq_ignore_ascii_case(suffix))?;
    (!ticker.is_empty()).then(|| (ticker.to_uppercase().replace('-', " "), exchange))
}

/// Tickers can contain a space, as in `MAERSK B`, which becomes `MAERSK-B.CO`. In London some contain a
/// slash, and those of two letters end with one: `BT/A` becomes `BT-A.L`, and `BP/` becomes `BP.L`.
pub fn symbol(ticker: &str, exchange: &Exchange) -> String {
    format!("{}.{}", ticker.trim_end_matches('/').to_uppercase().replace([' ', '/'], "-"), exchange.suffix)
}
