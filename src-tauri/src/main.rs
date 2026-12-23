#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gold_quotes::{
    intraday::{IntradayBatch, IntradaySource},
    sina::SinaSource,
    widget::FetchOutcome,
};

#[tauri::command]
async fn fetch_quotes(source: tauri::State<'_, SinaSource>) -> Result<FetchOutcome, ()> {
    Ok(gold_quotes::widget::fetch(source.inner()).await)
}

#[tauri::command]
async fn fetch_history(source: tauri::State<'_, IntradaySource>) -> Result<IntradayBatch, ()> {
    Ok(source.fetch().await)
}

fn main() {
    let source = SinaSource::new().expect("failed to initialize the quote client");
    tauri::Builder::default()
        .manage(source)
        .manage(IntradaySource::new().expect("failed to initialize the intraday client"))
        .invoke_handler(tauri::generate_handler![fetch_quotes, fetch_history])
        .run(tauri::generate_context!())
        .expect("failed to start the gold widget");
}
