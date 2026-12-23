use std::process::ExitCode;

use gold_quotes::{Quote, QuoteSource, ReferenceKind, sina::SinaSource, xau_to_cny_per_gram};

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let mode = std::env::args().nth(1);
    if mode.as_deref() == Some("--history-json") {
        let source = match gold_quotes::intraday::IntradaySource::new() {
            Ok(source) => source,
            Err(error) => {
                eprintln!("创建分时客户端失败：{error}");
                return ExitCode::FAILURE;
            }
        };
        println!(
            "{}",
            serde_json::to_string(&source.fetch().await)
                .expect("intraday response is serializable")
        );
        return ExitCode::SUCCESS;
    }
    let widget_json = mode.as_deref() == Some("--widget-json");
    let source = match SinaSource::new() {
        Ok(source) => source,
        Err(error) => {
            eprintln!("创建行情客户端失败：{error}");
            return ExitCode::FAILURE;
        }
    };
    if widget_json {
        let response = gold_quotes::widget::fetch(&source).await;
        println!(
            "{}",
            serde_json::to_string(&response).expect("quote response is serializable")
        );
        return ExitCode::SUCCESS;
    }
    let batch = match source.fetch().await {
        Ok(batch) => batch,
        Err(error) => {
            eprintln!("获取新浪行情失败：{error}");
            return ExitCode::FAILURE;
        }
    };

    println!("新浪行情原始响应（已解码）\n{}", batch.raw.trim_end());
    println!("\n解析结果");
    let rows = [
        ("上金所 Au99.99", "gds_AU9999", "元/克", 2, &batch.au9999),
        ("伦敦金", "hf_XAU", "美元/盎司", 2, &batch.xau),
        ("美元兑人民币", "fx_susdcny", "元/美元", 4, &batch.usd_cny),
    ];
    let mut has_error = false;
    for (name, symbol, unit, decimals, result) in rows {
        match result {
            Ok(quote) => print_quote(name, symbol, unit, decimals, quote),
            Err(error) => {
                println!("{name} ({symbol})  —  {error}");
                has_error = true;
            }
        }
    }

    if let (Ok(xau), Ok(rate)) = (&batch.xau, &batch.usd_cny) {
        let cny_per_gram = xau_to_cny_per_gram(xau.latest, rate.latest);
        println!("伦敦金折算价  {cny_per_gram:.2} 元/克");
    } else {
        println!("伦敦金折算价  —  缺少伦敦金或汇率行情");
    }

    if has_error {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn print_quote(name: &str, symbol: &str, unit: &str, decimals: usize, quote: &Quote) {
    let reference_label = match quote.reference_kind {
        ReferenceKind::PreviousClose => "昨收",
        ReferenceKind::PreviousSettlement => "昨结算",
    };
    println!(
        "{name} ({symbol})  最新 {latest:.decimals$} {unit}  最高 {high:.decimals$}  最低 {low:.decimals$}  {reference_label} {reference:.decimals$}  涨跌 {change:+.decimals$}%  行情时间 {time}",
        latest = quote.latest,
        high = quote.high,
        low = quote.low,
        reference = quote.reference,
        change = quote.change_percent(),
        time = quote.quoted_at,
    );
}
