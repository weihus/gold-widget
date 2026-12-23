use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
    time::{Duration, SystemTime},
};

use chrono::{
    DateTime, Datelike, Days, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc,
};
use regex::Regex;
use reqwest::{
    Client,
    header::{CACHE_CONTROL, CONTENT_TYPE, REFERER},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{widget::beijing_timestamp, xau_to_cny_per_gram};

const SGE_CHART: &str = "https://www.sge.com.cn/graph/quotations";
const SGE_DAILY: &str = "https://www.sge.com.cn/sjzx/quotation_daily_new";
const XAU: &str = "https://stock2.finance.sina.com.cn/futures/api/json.php/GlobalFuturesService.getGlobalFuturesMinLine?symbol=XAU";
const FX: &str = "https://vip.stock.finance.sina.com.cn/forex/api/json.php/NewForexService.getMinKline?symbol=fx_susdcny&scale=1&datalen=1800";
const SINA_REFERER: &str = "https://finance.sina.com.cn";

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Point {
    pub at: i64,
    pub price: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    trade_date: String,
    points: Vec<Point>,
    baseline: Option<f64>,
    baseline_date: Option<String>,
    // Only known closed intervals are compressed; missing quotes retain their elapsed time.
    pauses: Vec<[i64; 2]>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Feed {
    History { history: History },
    Unavailable { reason: String },
}

impl From<Result<History, String>> for Feed {
    fn from(value: Result<History, String>) -> Self {
        match value {
            Ok(history) => Self::History { history },
            Err(reason) => Self::Unavailable { reason },
        }
    }
}

#[derive(Serialize)]
pub struct IntradayBatch {
    domestic: Feed,
    london: Feed,
    converted: Feed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct OfficialClose {
    date: NaiveDate,
    price: f64,
}

pub struct IntradaySource {
    client: Client,
    previous_close: Mutex<Option<(NaiveDate, OfficialClose)>>,
}

impl IntradaySource {
    pub fn new() -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: Client::builder().timeout(Duration::from_secs(5)).build()?,
            previous_close: Mutex::new(None),
        })
    }

    pub async fn fetch(&self) -> IntradayBatch {
        let (domestic, london, fx) = tokio::join!(self.domestic(), self.london(), self.fx());
        let converted = match (&london, fx) {
            (Ok(london), Ok(fx)) => converted(london, &fx),
            (Err(reason), _) => Err(format!("伦敦金：{reason}")),
            (_, Err(reason)) => Err(format!("汇率：{reason}")),
        };
        IntradayBatch {
            domestic: domestic.into(),
            london: london.into(),
            converted: converted.into(),
        }
    }

    async fn domestic(&self) -> Result<History, String> {
        let bytes = self
            .client
            .post(SGE_CHART)
            .header(REFERER, "https://www.sge.com.cn/")
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(CACHE_CONTROL, "no-cache")
            .body("instid=Au99.99")
            .send()
            .await
            .map_err(|e| e.to_string())?
            .error_for_status()
            .map_err(|e| e.to_string())?
            .bytes()
            .await
            .map_err(|e| e.to_string())?;
        let raw: SgeResponse =
            serde_json::from_slice(&bytes).map_err(|_| "上金所分时响应格式异常")?;
        let captured = beijing_now();
        let trade_date = parse_sge_date(&raw.delaystr)?;
        if trade_date > captured.date() + Days::new(10)
            || trade_date < captured.date() - Days::new(28)
        {
            return Err("上金所交易日期超出有效范围".into());
        }
        let close = self.close_before(trade_date).await;
        parse_domestic(raw, trade_date, close, captured)
    }

    async fn close_before(&self, trade_date: NaiveDate) -> Option<OfficialClose> {
        if let Some((_, close)) = self
            .previous_close
            .lock()
            .ok()
            .and_then(|value| *value)
            .filter(|(date, _)| *date == trade_date)
        {
            return Some(close);
        }
        let start = (trade_date - Days::new(28)).to_string();
        let end = (trade_date - Days::new(1)).to_string();
        let html = self
            .client
            .get(SGE_DAILY)
            .query(&[("start_date", start), ("end_date", end)])
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .text()
            .await
            .ok()?;
        let close = official_close_before(&html, trade_date)?;
        if let Ok(mut cache) = self.previous_close.lock() {
            *cache = Some((trade_date, close));
        }
        Some(close)
    }

    async fn sina_json<T: for<'de> Deserialize<'de>>(&self, url: &str) -> Result<T, String> {
        let bytes = self
            .client
            .get(url)
            .header(REFERER, SINA_REFERER)
            .header(CACHE_CONTROL, "no-cache")
            .send()
            .await
            .map_err(|e| e.to_string())?
            .error_for_status()
            .map_err(|e| e.to_string())?
            .bytes()
            .await
            .map_err(|e| e.to_string())?;
        serde_json::from_slice(&bytes).map_err(|_| "新浪分时响应格式异常".into())
    }

    async fn london(&self) -> Result<History, String> {
        let raw = self.sina_json(XAU).await?;
        parse_london(raw, beijing_now())
    }

    async fn fx(&self) -> Result<BTreeMap<i64, f64>, String> {
        let rows: Vec<FxRow> = self.sina_json(FX).await?;
        let now = beijing_now();
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                let at = parse_timestamp(&row.d)?;
                if at > now {
                    return None;
                }
                Some((beijing_timestamp(at), numeric(&row.c)?))
            })
            .collect())
    }
}

#[derive(Deserialize)]
struct SgeResponse {
    times: Vec<String>,
    data: Vec<Value>,
    now: String,
    delaystr: String,
    heyue: String,
}

fn beijing_now() -> NaiveDateTime {
    DateTime::<Utc>::from(SystemTime::now())
        .with_timezone(&FixedOffset::east_opt(8 * 3600).unwrap())
        .naive_local()
}

fn parse_timestamp(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").ok()
}

fn parse_sge_date(text: &str) -> Result<NaiveDate, String> {
    NaiveDateTime::parse_from_str(text, "%Y年%m月%d日 %H:%M:%S")
        .map(|time| time.date())
        .map_err(|_| "上金所交易日期无效".into())
}

fn numeric(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
}

fn official_close_before(html: &str, trade_date: NaiveDate) -> Option<OfficialClose> {
    static ROW: OnceLock<Regex> = OnceLock::new();
    let row = ROW.get_or_init(|| Regex::new(
        r"(?is)<td\b[^>]*>\s*(\d{4}-\d{2}-\d{2})\s*</td>\s*<td\b[^>]*>\s*Au99\.99\s*</td>(?:\s*<td\b[^>]*>[^<]*</td>){3}\s*<td\b[^>]*>\s*([0-9]+(?:\.[0-9]+)?)\s*</td>"
    ).expect("SGE report row pattern"));
    row.captures_iter(html)
        .filter_map(|capture| {
            let date: NaiveDate = capture[1].parse().ok()?;
            let price: f64 = capture[2].parse().ok()?;
            (date < trade_date && price.is_finite() && price > 0.0)
                .then_some(OfficialClose { date, price })
        })
        .max_by_key(|close| close.date)
}

fn parse_domestic(
    raw: SgeResponse,
    trade_date: NaiveDate,
    close: Option<OfficialClose>,
    captured: NaiveDateTime,
) -> Result<History, String> {
    if raw.heyue != "Au99.99" || raw.times.len() != raw.data.len() {
        return Err("上金所分时合约或列长度不符".into());
    }
    let now_index = raw
        .times
        .iter()
        .position(|time| time == &raw.now)
        .ok_or("上金所分时未提供有效 now")?;
    let now_clock =
        NaiveTime::parse_from_str(&raw.now, "%H:%M").map_err(|_| "上金所分时 now 无效")?;
    // Night starts on the preceding trading date, not necessarily trade_date - 1.
    // Without the report, only anchor a night whose clock matches the current capture.
    let observed_night = (|| {
        if now_clock.hour() < 20 && now_clock.hour() >= 3 {
            return None;
        }
        [captured.date(), captured.date() - Days::new(1)]
            .into_iter()
            .find_map(|day| {
                let age = captured
                    .signed_duration_since(day.and_time(now_clock))
                    .num_seconds();
                if !(0..=600).contains(&age) {
                    return None;
                }
                let night_day = if now_clock.hour() >= 20 {
                    day
                } else {
                    day - Days::new(1)
                };
                (night_day < trade_date).then_some(night_day)
            })
    })();
    let close = close.filter(|row| observed_night.is_none_or(|night| row.date == night));
    let night_date = observed_night.or_else(|| close.map(|row| row.date));
    let night_end = night_date.and_then(|day| day.succ_opt());
    let rows = raw
        .times
        .iter()
        .zip(&raw.data)
        .take(now_index + 1)
        .filter_map(|(clock, value)| {
            let time = NaiveTime::parse_from_str(clock, "%H:%M").ok()?;
            let day = match (time.hour(), time.minute()) {
                (20..=23, _) => night_date?,
                (0..=1, _) | (2, 0..=30) => night_end?,
                (9..=14, _) | (15, 0..=30) => trade_date,
                _ => return None,
            };
            let at = day.and_time(time);
            if at > captured {
                return None;
            }
            Some((beijing_timestamp(at), numeric(value)?))
        })
        .collect::<BTreeMap<_, _>>();
    if rows.is_empty() {
        return Err("上金所尚无可用分时".into());
    }
    let pauses = night_end
        .map(|day| {
            [
                beijing_timestamp(day.and_hms_opt(2, 30, 0).unwrap()),
                beijing_timestamp(trade_date.and_hms_opt(9, 0, 0).unwrap()),
            ]
        })
        .into_iter()
        .collect();
    Ok(History {
        trade_date: trade_date.to_string(),
        points: to_points(rows),
        baseline: close.map(|row| row.price),
        baseline_date: close.map(|row| row.date.to_string()),
        pauses,
    })
}

#[derive(Deserialize)]
struct LondonResponse {
    #[serde(rename = "minLine_1d")]
    minutes: Vec<Vec<Value>>,
}

fn parse_london(raw: LondonResponse, now: NaiveDateTime) -> Result<History, String> {
    let head = raw.minutes.first().ok_or("伦敦金未返回分时")?;
    let trade_date: NaiveDate = head
        .first()
        .and_then(Value::as_str)
        .and_then(|s| s.parse().ok())
        .ok_or("伦敦金分时交易日期无效")?;
    let start = head
        .last()
        .and_then(Value::as_str)
        .and_then(parse_timestamp)
        .filter(|time| time.date() == trade_date)
        .ok_or("伦敦金分时起点无效")?;
    let rows = raw
        .minutes
        .iter()
        .enumerate()
        .filter_map(|(i, row)| {
            let at = parse_timestamp(row.last()?.as_str()?)?;
            if at < start || at > now || at >= start + chrono::TimeDelta::hours(24) {
                return None;
            }
            Some((
                beijing_timestamp(at),
                numeric(row.get(if i == 0 { 5 } else { 1 })?)?,
            ))
        })
        .collect::<BTreeMap<_, _>>();
    if rows.is_empty() {
        return Err("伦敦金尚无可用分时".into());
    }
    Ok(History {
        trade_date: trade_date.to_string(),
        points: to_points(rows),
        baseline: head.get(1).and_then(numeric),
        baseline_date: None,
        pauses: vec![],
    })
}

#[derive(Deserialize)]
struct FxRow {
    d: String,
    c: Value,
}

fn converted(london: &History, fx: &BTreeMap<i64, f64>) -> Result<History, String> {
    let points = london
        .points
        .iter()
        .filter_map(|point| {
            let price = xau_to_cny_per_gram(point.price, *fx.get(&point.at)?);
            (price.is_finite() && price > 0.0).then_some(Point {
                at: point.at,
                price,
            })
        })
        .collect::<Vec<_>>();
    if points.is_empty() {
        return Err("伦敦金与汇率没有同时间分时".into());
    }
    // A baseline requires the prior regular FX session's actual 03:00 record; never backfill.
    let previous_fx = NaiveDate::parse_from_str(&london.trade_date, "%Y-%m-%d")
        .ok()
        .and_then(|day| {
            let close_day = if day.weekday() == chrono::Weekday::Mon {
                day - Days::new(2)
            } else {
                day
            };
            fx.get(&beijing_timestamp(close_day.and_hms_opt(3, 0, 0)?))
                .copied()
        });
    let baseline = london
        .baseline
        .zip(previous_fx)
        .map(|(gold, rate)| xau_to_cny_per_gram(gold, rate));
    Ok(History {
        trade_date: london.trade_date.clone(),
        points,
        baseline,
        baseline_date: None,
        pauses: vec![],
    })
}

fn to_points(rows: BTreeMap<i64, f64>) -> Vec<Point> {
    rows.into_iter()
        .map(|(at, price)| Point { at, price })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sge(now: &str) -> SgeResponse {
        serde_json::from_value(json!({
            "heyue":"Au99.99", "delaystr":"2026年12月28日 20:01:58", "now":now,
            "times":["20:00","20:01","20:02","23:59","00:00","02:30","09:00","15:30"],
            "data":["778.61", "777", "999", null, "bad", 780, 781, "777"],
        }))
        .unwrap()
    }

    fn at(time: &str) -> i64 {
        beijing_timestamp(parse_timestamp(time).unwrap())
    }

    #[test]
    fn sge_truncates_at_now_and_uses_preceding_official_close_not_calendar_yesterday() {
        let chart = sge("20:01");
        let date = parse_sge_date(&chart.delaystr).unwrap();
        let html = "<tr><td>2026-12-28</td><td>Au99.99</td><td>1</td><td>6</td><td>1</td><td>800</td></tr>\
            <tr><td>2026-12-25</td><td>iAu99.99</td><td>1</td><td>6</td><td>1</td><td>500</td></tr>\
            <tr><td>2026-12-25</td><td>Au99.99</td><td>778</td><td>781</td><td>777</td><td>778.61</td></tr>\
            <tr><td>2026-12-24</td><td>Au99.99</td><td>778</td><td>781</td><td>777</td><td>777.00</td></tr>";
        let close = official_close_before(html, date);
        let history = parse_domestic(
            chart,
            date,
            close,
            parse_timestamp("2026-12-25 20:05:00").unwrap(),
        )
        .unwrap();
        assert_eq!(history.trade_date, "2026-12-28");
        assert_eq!(history.baseline_date.as_deref(), Some("2026-12-25"));
        assert_eq!(history.baseline, Some(778.61));
        assert_eq!(history.points.len(), 2);
        assert_eq!(
            history.points[1],
            Point {
                at: at("2026-12-25 20:01:00"),
                price: 777.0
            }
        );
        assert_eq!(
            history.pauses,
            [[at("2026-12-26 02:30:00"), at("2026-12-28 09:00:00")]]
        );
    }

    #[test]
    fn sge_never_reuses_a_close_proven_to_be_from_the_wrong_night() {
        let close = OfficialClose {
            date: "2026-12-24".parse().unwrap(),
            price: 777.0,
        };
        let captured = parse_timestamp("2026-12-25 20:05:00").unwrap();
        let date = "2026-12-28".parse().unwrap();
        let history = parse_domestic(sge("20:01"), date, Some(close), captured).unwrap();
        assert_eq!(history.baseline, None);
        assert_eq!(history.points[0].at, at("2026-12-25 20:00:00"));
        assert!(parse_domestic(sge("21:12"), date, Some(close), captured).is_err());
    }

    #[test]
    fn london_reads_both_row_layouts_and_conversion_joins_only_exact_timestamps() {
        let raw = serde_json::from_value(json!({"minLine_1d":[
            ["2026-12-23","3599.320","LIFFE","","07:00","3604.230","0","0","0","2026-12-23 07:00:00"],
            ["09:31","3598.49","0","0","0","2026-12-23 09:31:00"],
            ["09:32","3599.81","0","0","0","2026-12-23 09:32:00"],
            ["00:00","3600.11","0","0","0","2026-12-24 00:00:00"],
            ["07:00","777","0","0","0","2026-12-24 07:00:00"],
        ]})).unwrap();
        let london = parse_london(raw, parse_timestamp("2026-12-24 07:10:00").unwrap()).unwrap();
        assert_eq!(london.baseline, Some(3599.32));
        assert_eq!(london.points.len(), 4);
        let fx = BTreeMap::from([
            (at("2026-12-23 03:00:00"), 6.7079),
            (at("2026-12-23 09:31:00"), 6.7066),
            (at("2026-12-23 09:32:01"), 6.7068),
            (at("2026-12-23 00:00:00"), 6.7064),
            (at("2026-12-24 00:00:00"), 6.7037),
        ]);
        let converted = converted(&london, &fx).unwrap();
        assert_eq!(converted.points.len(), 2);
        assert_eq!(converted.points[1].at, at("2026-12-24 00:00:00"));
        assert!((converted.points[0].price - 775.9143).abs() < 0.0001);
        assert!((converted.baseline.unwrap() - 776.2437).abs() < 0.0001);
    }
}
