use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use serde::Serialize;
use tauri::{
    App, AppHandle, Emitter, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent, Wry,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt as AutostartExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
use tauri_plugin_store::{Store, StoreExt};

use crate::{
    placement::{self, Position, WorkArea},
    settings::{Patch, Settings, parse_hotkey},
};

const MAIN: &str = "widget";
const CONFIG: &str = "settings";
const SETTINGS_KEY: &str = "preferences";
const POSITION_KEY: &str = "position";
const CHANGED: &str = "settings-changed";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    settings: Settings,
    revision: u64,
    shortcut_active: bool,
    tray_available: bool,
    updater_available: bool,
    version: String,
}

struct Preferences {
    settings: Settings,
    shortcut: Option<Shortcut>,
    revision: u64,
}
struct TrayItems {
    visibility: MenuItem<Wry>,
    click_through: CheckMenuItem<Wry>,
    #[cfg(windows)]
    update: MenuItem<Wry>,
}
struct Desktop {
    store: Arc<Store<Wry>>,
    preferences: Mutex<Preferences>,
    tray: Option<TrayItems>,
    updater_available: bool,
    moves: AtomicU64,
    settings_window: tokio::sync::Mutex<()>,
}

pub fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle();
    let window = widget(handle)?;
    let store = handle
        .store_builder("settings.json")
        .disable_auto_save()
        .build()?;
    let mut settings = store
        .get(SETTINGS_KEY)
        .and_then(|v| serde_json::from_value::<Settings>(v).ok())
        .unwrap_or_default()
        .normalized();
    settings.autostart = handle.autolaunch().is_enabled().unwrap_or(false);
    let shortcut = parse_hotkey(&settings.hotkey)
        .ok()
        .filter(|s| handle.global_shortcut().register(*s).is_ok());
    let tray = match build_tray(handle) {
        Ok(tray) => Some(tray),
        Err(err) => {
            eprintln!("系统托盘不可用：{err}");
            None
        }
    };
    if tray.is_none() {
        settings.click_through = false;
    }
    if settings.click_through
        && let Err(err) = window.set_ignore_cursor_events(true)
    {
        eprintln!("无法应用鼠标穿透：{err}");
        settings.click_through = false;
    }
    if let Err(err) = window.set_always_on_top(settings.always_on_top) {
        eprintln!("无法应用置顶：{err}");
    }
    resize(&window, &settings)?;
    let saved_position = store
        .get(POSITION_KEY)
        .and_then(|v| serde_json::from_value::<Position>(v).ok());
    if let Some(saved) = saved_position {
        restore_position(&window, saved);
    }
    handle.manage(Desktop {
        store,
        preferences: Mutex::new(Preferences {
            settings,
            shortcut,
            revision: 0,
        }),
        tray,
        updater_available: crate::updates::enabled(handle),
        moves: AtomicU64::new(0),
        settings_window: tokio::sync::Mutex::new(()),
    });
    window.show()?;
    sync_tray(handle);
    if let Ok(view) = get_settings(handle.clone()) {
        let _ = handle.emit(CHANGED, view);
    }
    schedule_settle(handle);
    watch_position(handle.clone());
    crate::updates::start(handle);
    Ok(())
}

fn widget(app: &AppHandle) -> Result<WebviewWindow, String> {
    app.get_webview_window(MAIN).ok_or("挂件窗口不可用".into())
}

fn snapshot(app: &AppHandle, desktop: &Desktop, prefs: &Preferences) -> View {
    View {
        settings: prefs.settings.clone(),
        revision: prefs.revision,
        shortcut_active: prefs.shortcut.is_some(),
        tray_available: desktop.tray.is_some(),
        updater_available: desktop.updater_available,
        version: app.package_info().version.to_string(),
    }
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> Result<View, String> {
    let desktop = app.try_state::<Desktop>().ok_or("挂件正在初始化")?;
    let prefs = desktop.preferences.lock().unwrap();
    Ok(snapshot(&app, &desktop, &prefs))
}

#[tauri::command]
pub fn set_setting(app: AppHandle, patch: Patch) -> Result<View, String> {
    change_setting(&app, patch)
}

fn change_setting(app: &AppHandle, patch: Patch) -> Result<View, String> {
    let desktop = app.try_state::<Desktop>().ok_or("挂件正在初始化")?;
    let mut prefs = desktop.preferences.lock().unwrap();
    let old = prefs.settings.clone();
    let retry_shortcut = matches!(&patch, Patch::Hotkey(_));
    let mut new = old.clone();
    new.apply(patch)?;
    if new.click_through && desktop.tray.is_none() {
        return Err("系统托盘不可用，不能开启鼠标穿透".into());
    }
    let shortcut_changed = new.hotkey != old.hotkey || (prefs.shortcut.is_none() && retry_shortcut);
    if new == old && !shortcut_changed {
        return Ok(snapshot(app, &desktop, &prefs));
    }
    let candidate = if shortcut_changed {
        Some(parse_hotkey(&new.hotkey)?)
    } else {
        prefs.shortcut
    };
    let previous_shortcut = prefs.shortcut;
    let widget = widget(app)?;
    let encoded = serde_json::to_value(&new).map_err(|e| e.to_string())?;
    change_shortcut(app, previous_shortcut, candidate)?;
    if let Err(err) = native_changes(app, &widget, &old, &new) {
        let _ = native_changes(app, &widget, &new, &old);
        let _ = change_shortcut(app, candidate, previous_shortcut);
        return Err(err);
    }
    desktop.store.set(SETTINGS_KEY, encoded);
    if let Err(err) = desktop.store.save() {
        desktop
            .store
            .set(SETTINGS_KEY, serde_json::to_value(&old).unwrap());
        let _ = native_changes(app, &widget, &new, &old);
        let _ = change_shortcut(app, candidate, previous_shortcut);
        return Err(format!("设置保存失败：{err}"));
    }
    prefs.settings = new;
    prefs.shortcut = candidate;
    prefs.revision += 1;
    let view = snapshot(app, &desktop, &prefs);
    drop(prefs);
    let _ = app.emit(CHANGED, &view);
    sync_tray(app);
    Ok(view)
}

fn change_shortcut(
    app: &AppHandle,
    old: Option<Shortcut>,
    new: Option<Shortcut>,
) -> Result<(), String> {
    if old.map(|s| s.id()) == new.map(|s| s.id()) {
        return Ok(());
    }
    let manager = app.global_shortcut();
    if let Some(new) = new {
        manager
            .register(new)
            .map_err(|e| format!("无法注册快捷键，可能已被占用：{e}"))?;
    }
    if let Some(old) = old
        && let Err(err) = manager.unregister(old)
    {
        if let Some(new) = new {
            let _ = manager.unregister(new);
        }
        return Err(format!("无法释放原快捷键：{err}"));
    }
    Ok(())
}

fn native_changes(
    app: &AppHandle,
    window: &WebviewWindow,
    old: &Settings,
    new: &Settings,
) -> Result<(), String> {
    if old.always_on_top != new.always_on_top {
        window
            .set_always_on_top(new.always_on_top)
            .map_err(|e| format!("置顶设置失败：{e}"))?;
    }
    if old.click_through != new.click_through {
        window
            .set_ignore_cursor_events(new.click_through)
            .map_err(|e| format!("鼠标穿透设置失败：{e}"))?;
    }
    if old.shape != new.shape || old.size != new.size {
        resize(window, new)?;
    }
    if old.autostart != new.autostart {
        let manager = app.autolaunch();
        let changed = if new.autostart {
            manager.enable()
        } else {
            manager.disable()
        };
        changed.map_err(|e| format!("开机自启设置失败：{e}"))?;
    }
    Ok(())
}

fn resize(window: &WebviewWindow, settings: &Settings) -> Result<(), String> {
    let (width, height) = settings.dimensions();
    window
        .set_size(LogicalSize::new(width, height))
        .map_err(|e| format!("窗口调整失败：{e}"))
}

#[tauri::command]
pub async fn open_settings(app: AppHandle) -> Result<(), String> {
    let desktop = app.try_state::<Desktop>().ok_or("挂件正在初始化")?;
    let _opening = desktop.settings_window.lock().await;
    let window = match app.get_webview_window(CONFIG) {
        Some(win) => win,
        None => WebviewWindowBuilder::new(&app, CONFIG, WebviewUrl::App("settings.html".into()))
            .title("金价挂件设置")
            .inner_size(420.0, 515.0)
            .min_inner_size(340.0, 360.0)
            .maximizable(false)
            .center()
            .build()
            .map_err(|e| e.to_string())?,
    };
    let _ = window.unminimize();
    window
        .show()
        .and_then(|_| window.set_focus())
        .map_err(|e| e.to_string())
}

pub fn show_widget(app: &AppHandle) {
    if let Ok(window) = widget(app) {
        let _ = window.show();
        settle(app, false);
        if get_settings(app.clone()).is_ok_and(|view| !view.settings.click_through) {
            let _ = window.set_focus();
        }
        sync_tray(app);
    }
}

#[tauri::command]
pub fn hide_widget(app: AppHandle) -> Result<(), String> {
    let view = get_settings(app.clone())?;
    if !view.tray_available && !view.shortcut_active {
        app.exit(0);
        return Ok(());
    }
    settle(&app, true);
    widget(&app)?.hide().map_err(|e| e.to_string())?;
    if let Some(settings) = app.get_webview_window(CONFIG) {
        let _ = settings.hide();
    }
    sync_tray(&app);
    Ok(())
}

pub fn toggle_widget(app: &AppHandle) {
    if widget(app).is_ok_and(|w| w.is_visible().unwrap_or(false)) {
        let _ = hide_widget(app.clone());
    } else {
        show_widget(app);
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<TrayItems> {
    let visibility = MenuItem::with_id(app, "toggle", "隐藏挂件", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "设置…", true, None::<&str>)?;
    let click_through =
        CheckMenuItem::with_id(app, "click-through", "鼠标穿透", true, false, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let update_enabled = crate::updates::enabled(app);
    let updates = MenuItem::with_id(
        app,
        "check-updates",
        if update_enabled {
            "检查更新"
        } else {
            "检查更新（仅安装版）"
        },
        update_enabled,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &visibility,
            &settings,
            &click_through,
            &separator,
            &updates,
            &quit,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id("gold-tray")
        .tooltip("金价挂件")
        .menu(&menu)
        .show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" => toggle_widget(app),
            "settings" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(err) = open_settings(app).await {
                        eprintln!("打开设置失败：{err}");
                    }
                });
            }
            "click-through" => {
                let enabled =
                    get_settings(app.clone()).is_ok_and(|view| view.settings.click_through);
                if let Err(err) = change_setting(app, Patch::ClickThrough(!enabled)) {
                    sync_tray(app);
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = open_settings(app.clone()).await;
                        let _ = app.emit_to(CONFIG, "settings-error", err);
                    });
                }
            }
            "check-updates" => crate::updates::manual(app.clone()),
            "quit" => {
                settle(app, true);
                app.exit(0);
            }
            _ => (),
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                toggle_widget(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(TrayItems {
        visibility,
        click_through,
        #[cfg(windows)]
        update: updates,
    })
}

fn sync_tray(app: &AppHandle) {
    if let Some(desktop) = app.try_state::<Desktop>()
        && let Some(tray) = &desktop.tray
    {
        let visible = widget(app).is_ok_and(|w| w.is_visible().unwrap_or(false));
        let _ = tray.visibility.set_text(if visible {
            "隐藏挂件"
        } else {
            "显示挂件"
        });
        let _ = tray
            .click_through
            .set_checked(desktop.preferences.lock().unwrap().settings.click_through);
    }
}

pub fn window_event(window: &tauri::Window, event: &WindowEvent) {
    if window.label() != MAIN || window.app_handle().try_state::<Desktop>().is_none() {
        return;
    }
    match event {
        WindowEvent::Moved(_)
        | WindowEvent::Resized(_)
        | WindowEvent::ScaleFactorChanged { .. } => schedule_settle(window.app_handle()),
        WindowEvent::CloseRequested { api, .. } => {
            let app = window.app_handle();
            if get_settings(app.clone()).is_ok_and(|view| view.tray_available) {
                api.prevent_close();
                let _ = hide_widget(app.clone());
            }
        }
        _ => (),
    }
}

fn schedule_settle(app: &AppHandle) {
    let generation = app.state::<Desktop>().moves.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(220)).await;
        let runner = app.clone();
        let _ = app.run_on_main_thread(move || {
            if runner.state::<Desktop>().moves.load(Ordering::Relaxed) == generation {
                settle(&runner, true);
            }
        });
    });
}

fn watch_position(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(3)).await;
            let runner = app.clone();
            if app
                .run_on_main_thread(move || {
                    settle(&runner, false);
                })
                .is_err()
            {
                break;
            }
        }
    });
}

fn areas(window: &WebviewWindow) -> Option<(Vec<WorkArea>, WorkArea)> {
    let all = window.available_monitors().ok()?;
    let primary = window
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| all.first().cloned())?;
    Some((
        all.iter().map(WorkArea::from).collect(),
        WorkArea::from(&primary),
    ))
}

fn restore_position(window: &WebviewWindow, saved: Position) {
    if let (Ok(size), Some((areas, primary))) = (window.outer_size(), areas(window)) {
        let _ = window.set_position(tauri::PhysicalPosition::from(placement::place(
            saved, size, &areas, primary, true,
        )));
    }
}

fn settle(app: &AppHandle, snap: bool) {
    let Ok(window) = widget(app) else {
        return;
    };
    if window.is_visible().ok() != Some(true) {
        return;
    }
    let (Ok(pos), Ok(size), Some((areas, primary))) =
        (window.outer_position(), window.outer_size(), areas(&window))
    else {
        return;
    };
    let pos = Position::from(pos);
    let target = placement::place(pos, size, &areas, primary, snap);
    if target != pos
        && window
            .set_position(tauri::PhysicalPosition::from(target))
            .is_err()
    {
        return;
    }
    if snap {
        let store = &app.state::<Desktop>().store;
        let value = serde_json::to_value(target).unwrap();
        if store.get(POSITION_KEY).as_ref() != Some(&value) {
            store.set(POSITION_KEY, value);
            if let Err(err) = store.save() {
                eprintln!("位置保存失败：{err}");
            }
        }
    }
}

#[tauri::command]
pub fn request_update_check(app: AppHandle) {
    crate::updates::manual(app);
}

#[cfg(windows)]
pub fn update_menu(app: &AppHandle, text: &str, enabled: bool) {
    if let Some(desktop) = app.try_state::<Desktop>()
        && let Some(tray) = &desktop.tray
    {
        let _ = tray.update.set_text(text);
        let _ = tray.update.set_enabled(enabled);
    }
}

#[cfg(windows)]
pub fn save_before_update(app: &AppHandle) {
    settle(app, true);
}
