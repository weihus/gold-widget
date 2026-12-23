use chrono::{FixedOffset, NaiveDateTime};
use serde::Serialize;

use crate::{Quote, QuoteBatch, QuoteSource, SourceError, xau_to_cny_per_gram};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayQuote {
    price: f64,
    high: f64,
    low: f64,
    change_percent: f64,
    quoted_at: i64,
    reference: f64,
    recordable: bool,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Asset {
    Quote { quote: DisplayQuote },
    Unavailable { reason: String },
}

#[derive(Serialize)]
pub struct WidgetQuotes {
    domestic: Asset,
    london: Asset,
    converted: Asset,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FetchOutcome {
    Success { quotes: WidgetQuotes },
    Failure { reason: String },
}

pub async fn fetch(source: &impl QuoteSource) -> FetchOutcome {
    match source.fetch().await {
        Ok(batch) => FetchOutcome::Success {
            quotes: from_batch(batch),
        },
        Err(error) => FetchOutcome::Failure {
            reason: describe_error(error),
        },
    }
}

fn describe_error(error: SourceError) -> String {
    match error.downcast_ref::<reqwest::Error>() {
        Some(error) if error.is_timeout() => "请求超时".into(),
        Some(error) if error.is_connect() => "连接失败".into(),
        Some(error) => match error.status() {
            Some(status) => format!("接口 HTTP {}", status.as_u16()),
            None => "读取行情响应失败".into(),
        },
        None => error.to_string(),
    }
}

fn from_batch(batch: QuoteBatch) -> WidgetQuotes {
    let converted = match (&batch.xau, &batch.usd_cny) {
        (Ok(gold), Ok(fx)) => {
            let price = xau_to_cny_per_gram(gold.latest, fx.latest);
            let base = xau_to_cny_per_gram(gold.reference, fx.reference);
            Asset::Quote {
                quote: DisplayQuote {
                    price,
                    high: xau_to_cny_per_gram(gold.high, fx.latest),
                    low: xau_to_cny_per_gram(gold.low, fx.latest),
                    change_percent: (price - base) / base * 100.0,
                    quoted_at: beijing_timestamp(gold.quoted_at.min(fx.quoted_at)),
                    reference: base,
                    recordable: gold.quoted_at == fx.quoted_at,
                },
            }
        }
        (Err(reason), _) => Asset::Unavailable {
            reason: format!("伦敦金：{reason}"),
        },
        (_, Err(reason)) => Asset::Unavailable {
            reason: format!("人民币汇率：{reason}"),
        },
    };
    WidgetQuotes {
        domestic: single(batch.au9999),
        london: single(batch.xau),
        converted,
    }
}

fn single(result: Result<Quote, String>) -> Asset {
    match result {
        Ok(quote) => Asset::Quote {
            quote: DisplayQuote {
                price: quote.latest,
                high: quote.high,
                low: quote.low,
                change_percent: quote.change_percent(),
                quoted_at: beijing_timestamp(quote.quoted_at),
                reference: quote.reference,
                recordable: true,
            },
        },
        Err(reason) => Asset::Unavailable { reason },
    }
}

pub(crate) fn beijing_timestamp(time: NaiveDateTime) -> i64 {
    // See docs/阶段3待验证.md: samples match sys_time converted to UTC+08:00.
    time.and_local_timezone(FixedOffset::east_opt(8 * 60 * 60).unwrap())
        .single()
        .expect("fixed offset has no ambiguous local time")
        .timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ReferenceKind;

    #[test]
    fn converted_quote_uses_older_source_time_and_both_reference_values() {
        let time = |clock: &str| {
            NaiveDateTime::parse_from_str(&format!("2026-12-23 {clock}"), "%Y-%m-%d %H:%M:%S")
                .unwrap()
        };
        let quote = |latest, reference, quoted_at| Quote {
            latest,
            low: latest - 1.0,
            high: latest + 1.0,
            reference,
            reference_kind: ReferenceKind::PreviousClose,
            quoted_at,
        };
        let quotes = from_batch(QuoteBatch {
            raw: String::new(),
            au9999: Err("no domestic data".into()),
            xau: Ok(quote(3600.0, 3500.0, time("20:33:00"))),
            usd_cny: Ok(quote(7.0, 6.9, time("20:32:01"))),
        });
        assert!(matches!(quotes.domestic, Asset::Unavailable { .. }));
        assert!(matches!(quotes.london, Asset::Quote { .. }));
        let Asset::Quote { quote } = quotes.converted else {
            panic!("missing converted quote")
        };
        assert_eq!(quote.quoted_at, 1_798_029_121_000);
        assert!((quote.price - 810.199).abs() < 0.002);
        assert!((quote.change_percent - 4.347826).abs() < 0.0001);
    }
}
