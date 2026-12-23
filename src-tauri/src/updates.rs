#[cfg(not(windows))]
use tauri::AppHandle;

#[cfg(windows)]
mod windows {
    use std::{sync::Mutex, time::Duration};

    use tauri::{
        AppHandle, Manager,
        utils::{config::BundleType, platform::bundle_type},
    };
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    use tauri_plugin_updater::UpdaterExt;

    use crate::desktop;

    const FIRST_CHECK: Duration = Duration::from_secs(30);
    const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
    const CHECK_TIMEOUT: Duration = Duration::from_secs(12);
    const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);

    #[derive(Default)]
    struct Status {
        busy: bool,
        available_version: Option<String>,
    }

    #[derive(Default)]
    struct Service(Mutex<Status>);

    pub fn enabled(app: &AppHandle) -> bool {
        if !matches!(bundle_type(), Some(BundleType::Nsis)) {
            return false;
        }
        let Some(config) = app.config().plugins.0.get("updater") else {
            return false;
        };
        let Ok(config) = serde_json::from_value::<tauri_plugin_updater::Config>(config.clone())
        else {
            return false;
        };
        !config.pubkey.trim().is_empty()
            && !config.endpoints.is_empty()
            && config.endpoints.iter().all(|url| url.scheme() == "https")
            && config.require_signed_version
            && !config.allow_downgrades
            && !config.dangerous_insecure_transport_protocol
            && !config.dangerous_accept_invalid_certs
            && !config.dangerous_accept_invalid_hostnames
    }

    pub fn start(app: &AppHandle) {
        if !enabled(app) {
            return;
        }
        app.manage(Service::default());
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(FIRST_CHECK).await;
            loop {
                check(&app, false).await;
                tokio::time::sleep(CHECK_INTERVAL).await;
            }
        });
    }

    pub fn manual(app: AppHandle) {
        if enabled(&app) {
            tauri::async_runtime::spawn(async move {
                check(&app, true).await;
            });
        }
    }

    fn info(app: &AppHandle, text: &str, kind: MessageDialogKind) {
        app.dialog()
            .message(text)
            .title("金价挂件更新")
            .kind(kind)
            .show(|_| {});
    }

    async fn check(app: &AppHandle, manual: bool) {
        let Some(service) = app.try_state::<Service>() else {
            return;
        };
        {
            let mut status = service.0.lock().unwrap();
            if status.busy {
                return;
            }
            status.busy = true;
        }
        desktop::update_menu(app, "正在检查更新…", false);
        let outcome = perform(app, manual).await;
        if let Err(error) = &outcome {
            eprintln!("更新操作失败：{error}");
        }
        let text = {
            let mut status = service.0.lock().unwrap();
            if let Ok(version) = outcome {
                status.available_version = version;
            }
            status.busy = false;
            status
                .available_version
                .as_ref()
                .map(|v| format!("有更新 · v{v}"))
                .unwrap_or_else(|| "检查更新".into())
        };
        desktop::update_menu(app, &text, true);
    }

    async fn perform(
        app: &AppHandle,
        manual: bool,
    ) -> tauri_plugin_updater::Result<Option<String>> {
        let result = match app.updater_builder().timeout(CHECK_TIMEOUT).build() {
            Ok(updater) => updater.check().await,
            Err(err) => Err(err),
        };
        let mut update = match result {
            Ok(Some(update)) => update,
            Ok(None) => {
                if manual {
                    info(app, "目前已是最新版本。", MessageDialogKind::Info);
                }
                return Ok(None);
            }
            Err(error) => {
                if manual {
                    info(
                        app,
                        "暂时无法检查更新。请稍后再试，当前版本可继续使用。",
                        MessageDialogKind::Warning,
                    );
                }
                return Err(error);
            }
        };
        let version = Some(update.version.clone());
        if !manual {
            return Ok(version);
        }
        desktop::update_menu(app, "等待确认更新…", false);
        let (send, receive) = tokio::sync::oneshot::channel();
        app.dialog()
            .message(format!(
                "当前版本：v{}\n发现版本：v{}\n\n下载、验证签名并安装？安装后挂件会重新启动。",
                update.current_version, update.version
            ))
            .title("金价挂件有更新")
            .buttons(MessageDialogButtons::OkCancelCustom(
                "下载并安装".into(),
                "稍后".into(),
            ))
            .show(move |accepted| {
                let _ = send.send(accepted);
            });
        if !receive.await.unwrap_or(false) {
            return Ok(version);
        }
        desktop::update_menu(app, "正在下载并验证更新…", false);
        update.timeout = Some(DOWNLOAD_TIMEOUT);
        let bytes = match update.download(|_, _| {}, || {}).await {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("更新下载或签名验证失败：{error}");
                info(
                    app,
                    "更新包下载或签名验证失败，没有安装。当前版本可继续使用。",
                    MessageDialogKind::Error,
                );
                return Ok(version);
            }
        };
        desktop::save_before_update(app);
        if let Err(error) = update.install(bytes) {
            eprintln!("更新安装失败：{error}");
            info(
                app,
                "无法启动更新安装程序，当前版本未退出。",
                MessageDialogKind::Error,
            );
        }
        Ok(version)
    }
}

#[cfg(windows)]
pub use windows::{enabled, manual, start};
#[cfg(not(windows))]
pub fn enabled(_: &AppHandle) -> bool {
    false
}
#[cfg(not(windows))]
pub fn start(_: &AppHandle) {}
#[cfg(not(windows))]
pub fn manual(_: AppHandle) {}
