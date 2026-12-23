#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desktop;
mod placement;
mod settings;
mod updates;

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
    let builder =
        tauri::Builder::default().plugin(tauri_plugin_single_instance::init(|app, _, _| {
            desktop::show_widget(app)
        }));
    #[cfg(windows)]
    let builder = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build());
    builder
        .manage(source)
        .manage(IntradaySource::new().expect("failed to initialize the intraday client"))
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name("Gold Widget")
                .build(),
        )
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        desktop::toggle_widget(app);
                    }
                })
                .build(),
        )
        .setup(desktop::setup)
        .on_window_event(desktop::window_event)
        .invoke_handler(tauri::generate_handler![
            fetch_quotes,
            fetch_history,
            desktop::get_settings,
            desktop::set_setting,
            desktop::open_settings,
            desktop::hide_widget,
            desktop::request_update_check
        ])
        .run(tauri::generate_context!())
        .expect("failed to start the gold widget");
}
