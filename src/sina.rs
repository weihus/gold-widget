use std::time::Duration;

use chrono::{NaiveDate, NaiveTime};
use encoding_rs::GB18030;
use reqwest::{
    Client,
    header::{CACHE_CONTROL, REFERER},
};

use crate::{Quote, QuoteBatch, QuoteSource, ReferenceKind, SourceError};

const QUOTE_URL: &str = "https://hq.sinajs.cn/list=gds_AU9999,hf_XAU,fx_susdcny";
const REFERER_URL: &str = "https://finance.sina.com.cn";

pub struct SinaSource {
    client: Client,
}

impl SinaSource {
    pub fn new() -> Result<Self, reqwest::Error> {
        let client = Client::builder().timeout(Duration::from_secs(5)).build()?;
        Ok(Self { client })
    }
}

impl QuoteSource for SinaSource {
    async fn fetch(&self) -> Result<QuoteBatch, SourceError> {
        let bytes = self
            .client
            .get(QUOTE_URL)
            .header(REFERER, REFERER_URL)
            .header(CACHE_CONTROL, "no-cache")
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        let raw = GB18030
            .decode_without_bom_handling_and_without_replacement(&bytes)
            .ok_or("新浪行情响应无法按 GB18030 解码")?;
        Ok(parse_batch(raw.into_owned()))
    }
}

struct Fields {
    latest: usize,
    high: usize,
    low: usize,
    reference: usize,
    date: usize,
    time: usize,
}

// 新浪公共行情脚本的 GOODSObj、FuturesObj、ForexObj 使用这些列。
const GOLD_FIELDS: Fields = Fields {
    latest: 0,
    high: 4,
    low: 5,
    reference: 7,
    date: 12,
    time: 6,
};

const FOREX_FIELDS: Fields = Fields {
    latest: 8,
    high: 6,
    low: 7,
    reference: 3,
    date: 17,
    time: 0,
};

fn parse_batch(raw: String) -> QuoteBatch {
    let au9999 = parse_quote(
        &raw,
        "gds_AU9999",
        &GOLD_FIELDS,
        ReferenceKind::PreviousClose,
    );
    let xau = parse_quote(
        &raw,
        "hf_XAU",
        &GOLD_FIELDS,
        ReferenceKind::PreviousSettlement,
    );
    let usd_cny = parse_quote(
        &raw,
        "fx_susdcny",
        &FOREX_FIELDS,
        ReferenceKind::PreviousClose,
    );
    QuoteBatch {
        raw,
        au9999,
        xau,
        usd_cny,
    }
}

fn parse_quote(
    raw: &str,
    symbol: &str,
    layout: &Fields,
    reference_kind: ReferenceKind,
) -> Result<Quote, String> {
    let prefix = format!("var hq_str_{symbol}=");
    let payload = raw
        .lines()
        .find_map(|line| line.trim().strip_prefix(&prefix))
        .ok_or("响应中没有该品种")?;
    let payload = payload
        .strip_prefix('"')
        .and_then(|payload| payload.strip_suffix("\";"))
        .ok_or("响应格式有误")?;
    if payload.is_empty() {
        return Err("接口未返回行情".into());
    }

    let fields: Vec<_> = payload.split(',').collect();
    let field = |index: usize, label: &str| {
        fields
            .get(index)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("缺少{label}（字段 {index}）"))
    };
    let price = |index: usize, label: &str| {
        let value = field(index, label)?;
        value
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite() && *number > 0.0)
            .ok_or_else(|| format!("{label}无效（字段 {index}）：{value:?}"))
    };

    let date = field(layout.date, "行情日期")?;
    let date = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| format!("行情日期无效：{date:?}"))?;
    let time = field(layout.time, "行情时间")?;
    let time = NaiveTime::parse_from_str(time, "%H:%M:%S")
        .map_err(|_| format!("行情时间无效：{time:?}"))?;

    let high = price(layout.high, "最高价")?;
    let low = price(layout.low, "最低价")?;
    if low > high {
        return Err("最低价高于最高价".into());
    }
    Ok(Quote {
        latest: price(layout.latest, "最新价")?,
        high,
        low,
        reference: price(layout.reference, "昨收或昨结算")?,
        reference_kind,
        quoted_at: date.and_time(time),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(symbol: &str, fields: &str) -> String {
        format!("var hq_str_{symbol}=\"{fields}\";\n")
    }

    #[test]
    fn parses_each_symbols_price_and_its_own_timestamp() {
        let batch = parse_batch(
            row(
                "gds_AU9999",
                "800,0,799,801,810,790,15:30:00,795,797,0,0,0,2026-12-23,沪金",
            ) + &row(
                "hf_XAU",
                "3500,3490,3499,3501,3520,3480,19:44:00,3490,3500,0,0,0,2026-12-23,伦敦金",
            ) + &row(
                "fx_susdcny",
                "19:43:01,6.70,6.72,6.72,0,6.72,6.73,6.69,6.71,在岸人民币,-0.1488,0,0,,0,0,,2026-12-23",
            ),
        );
        let au = batch.au9999.unwrap();
        assert_eq!((au.latest, au.high, au.low), (800.0, 810.0, 790.0));
        assert_eq!(au.reference, 795.0);
        assert_eq!(au.reference_kind, ReferenceKind::PreviousClose);
        assert_eq!(au.quoted_at.to_string(), "2026-12-23 15:30:00");

        let xau = batch.xau.unwrap();
        assert_eq!((xau.latest, xau.high, xau.low), (3500.0, 3520.0, 3480.0));
        assert_eq!(xau.reference, 3490.0);
        assert_eq!(xau.reference_kind, ReferenceKind::PreviousSettlement);
        assert_eq!(xau.quoted_at.to_string(), "2026-12-23 19:44:00");

        let rate = batch.usd_cny.unwrap();
        assert_eq!((rate.latest, rate.high, rate.low), (6.71, 6.73, 6.69));
        assert_eq!(rate.reference, 6.72);
        assert_eq!(rate.quoted_at.to_string(), "2026-12-23 19:43:01");
        assert!((rate.change_percent() + 0.1488095).abs() < 0.000001);
        assert!((crate::xau_to_cny_per_gram(31.1034768, 7.0) - 7.0).abs() < 0.000001);
    }

    #[test]
    fn rejects_invalid_prices_reversed_range_and_bad_timestamps() {
        let valid = "800,0,799,801,810,790,15:30:00,795,797,0,0,0,2026-12-23,沪金";
        for (needle, replacement, message) in [
            ("800,0", "NaN,0", "最新价无效"),
            ("810,790", "790,810", "最低价高于最高价"),
            ("15:30:00", "25:30:00", "行情时间无效"),
            ("2026-12-23", "2026-02-30", "行情日期无效"),
            ("2026-12-23", "", "缺少行情日期"),
        ] {
            let invalid = row("gds_AU9999", &valid.replacen(needle, replacement, 1));
            let quote = parse_batch(invalid).au9999.unwrap_err();
            assert!(quote.contains(message), "unexpected error: {quote}");
        }
        let err = parse_batch("var hq_str_gds_AU9999=undefined;".to_owned())
            .au9999
            .unwrap_err();
        assert_eq!(err, "响应格式有误");
    }

    #[test]
    fn reports_bad_rows_without_discarding_valid_quotes() {
        let batch = parse_batch(
            row("gds_AU9999", "")
                + &row(
                    "hf_XAU",
                    "3500,3490,3499,3501,3520,3480,19:44:00,3490,3500,0,0,0,2026-12-23,伦敦金",
                ),
        );
        assert_eq!(batch.au9999.unwrap_err(), "接口未返回行情");
        assert!(batch.xau.is_ok());
        assert_eq!(batch.usd_cny.unwrap_err(), "响应中没有该品种");
    }
}
