use crate::Stock;

pub const LIMIT: usize = 20;

/// The best matches for a symbol or company name, ignoring case. Among equally good matches, the
/// stock with the higher `popularity` comes first. An empty query matches every stock.
pub fn search<'a>(
    query: &str,
    stocks: impl Iterator<Item = &'a Stock>,
    popularity: impl Fn(&str) -> f64,
) -> Vec<Stock> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<_> = stocks
        .filter_map(|stock| Some((quality(&query, stock)?, popularity(&stock.symbol), stock)))
        .collect();
    found.sort_unstable_by(|(quality_a, popular_a, a), (quality_b, popular_b, b)| {
        quality_a
            .cmp(quality_b)
            .then(popular_b.total_cmp(popular_a))
            .then(a.symbol.len().cmp(&b.symbol.len()))
            .then(a.symbol.cmp(&b.symbol))
    });
    found.into_iter().take(LIMIT).map(|(.., stock)| stock.clone()).collect()
}

/// How well a stock matches a query in lower case. Lower is better.
pub fn quality(query: &str, stock: &Stock) -> Option<u8> {
    let symbol = stock.symbol.to_lowercase();
    let name = stock.name.to_lowercase();
    // European symbols end with their exchange, as in "sie.de", which few people type.
    let ticker = match symbol.rsplit_once('.') {
        Some((ticker, _)) if !stock.exchange.is_empty() => ticker,
        _ => &symbol,
    };
    // "eon" also finds "E.ON".
    let plain = name.replace('.', "");
    // "allianz" means Allianz more than AllianzIM. Two letters are too few to tell a word from its start.
    let whole = |name: &str| {
        let rest = name.strip_prefix(query);
        query.chars().count() > 2 && rest.is_some_and(|r| !r.starts_with(char::is_alphanumeric))
    };
    if symbol == query || ticker == query {
        Some(0)
    } else if whole(&name) || whole(&plain) {
        Some(1)
    } else if symbol.starts_with(query) || name.starts_with(query) || plain.starts_with(query) {
        Some(2)
    } else if name.split_whitespace().any(|word| word.starts_with(query)) {
        Some(3)
    } else {
        name.contains(query).then_some(4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(query: &str) -> Vec<String> {
        let stocks = [
            ("B", "Barrick Mining", 2.0),
            ("AVGO", "Broadcom Inc.", 90.0),
            ("BAC", "Bank of America", 9.0),
            ("BE", "Bloom Energy", 5.0),
            ("NVDA", "NVIDIA Corporation", 99.0),
            ("ZBRA", "Zebra Technologies", 1.0),
        ]
        .map(|(symbol, name, popularity)| (Stock::us(symbol, name), popularity));
        let popularity =
            |symbol: &str| stocks.iter().find(|(s, _)| s.symbol == symbol).map_or(0.0, |(_, p)| *p);
        search(query, stocks.iter().map(|(s, _)| s), popularity).into_iter().map(|s| s.symbol).collect()
    }

    #[test]
    fn one_letter_lists_well_known_companies_first() {
        assert_eq!(find("b"), ["B", "AVGO", "BAC", "BE", "ZBRA"]);
        assert_eq!(find("N")[0], "NVDA");
    }

    #[test]
    fn finds_words_inside_a_name() {
        assert_eq!(find(" energy "), ["BE"]);
        assert_eq!(find("bank of"), ["BAC"]);
        assert!(find("xyz").is_empty());
    }

    #[test]
    fn whole_words_come_before_longer_ones() {
        let quality = |name| quality("allianz", &Stock::us("X", name));
        assert!(quality("Allianz SE") < quality("AllianzIM U.S. Equity Buffer ETF"));
        assert_eq!(quality("Allianz"), quality("Allianz SE"));
    }

    #[test]
    fn an_empty_query_lists_the_most_popular() {
        assert_eq!(find("")[..2], ["NVDA", "AVGO"]);
    }
}
