pub mod bandwidth;
pub mod commands;
pub mod connectivity;
pub mod core;
pub mod db;
pub mod discovery;
pub mod error;
pub mod events;
pub mod identify;
pub mod integrations;
pub mod launch;
pub mod logging;
pub mod models;
pub mod monitor;
pub mod reconcile;
pub mod reports;
pub mod secrets;
pub mod settings;

use crate::core::{Core, EventSink};
use serde_json::Value;
use std::{path::Path, sync::Arc, time::Duration};
use tauri::{AppHandle, Emitter, Manager, RunEvent, Runtime};
use tauri_plugin_notification::NotificationExt;

struct WindowSink<R: Runtime>(AppHandle<R>);

impl<R: Runtime> EventSink for WindowSink<R> {
    fn emit(&self, event: &str, payload: Value) {
        if let Err(e) = self.0.emit(event, payload) {
            log::warn!("Could not deliver {event}: {e}");
        }
    }
    fn notify(&self, title: &str, body: &str) -> bool {
        self.0.notification().builder().title(title).body(body).show().inspect_err(|e| log::warn!("Notification failed: {e}")).is_ok()
    }
}

/// Everything except the runtime and the window, so tests can host the same application.
pub fn configure<R: Runtime>(
    builder: tauri::Builder<R>,
    secrets: Arc<dyn secrets::SecretStore>,
    data_dir: Option<std::path::PathBuf>,
) -> tauri::Builder<R> {
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::settings_get,
            commands::settings_set,
            commands::config_export,
            commands::config_import,
            commands::network_state,
            commands::networks_list,
            commands::network_rename,
            commands::range_check,
            commands::range_add,
            commands::range_toggle,
            commands::range_delete,
            commands::onboard,
            commands::discovery_start,
            commands::discovery_history,
            commands::job_cancel,
            commands::tasks_list,
            commands::devices_list,
            commands::device_get,
            commands::device_add,
            commands::device_update,
            commands::device_delete,
            commands::device_merge,
            commands::device_reach,
            commands::devices_recognize_all,
            commands::device_open_ssh,
            commands::device_open_web,
            commands::groups_list,
            commands::group_save,
            commands::group_delete,
            commands::topology_get,
            commands::topology_save_positions,
            commands::topology_reset,
            commands::topology_link_add,
            commands::topology_link_delete,
            commands::topology_export,
            commands::monitors_list,
            commands::monitor_save,
            commands::monitor_delete,
            commands::monitor_toggle,
            commands::monitor_test,
            commands::monitor_series,
            commands::outages_list,
            commands::bandwidth_live,
            commands::bandwidth_history,
            commands::bandwidth_usage,
            commands::connectivity_get,
            commands::connectivity_check,
            commands::connectivity_history,
            commands::public_ip,
            commands::diag_ping,
            commands::diag_trace,
            commands::diag_dns,
            commands::diag_tcp,
            commands::diag_ports,
            commands::events_list,
            commands::events_clear,
            commands::notifications_list,
            commands::notification_test,
            commands::integrations_list,
            commands::integration_save,
            commands::integration_delete,
            commands::integration_sync,
            commands::integration_traffic,
            commands::report_export,
            commands::db_info,
            commands::db_backup,
            commands::db_restore,
            commands::db_cleanup,
        ])
        .setup(move |app| {
            let dir = match data_dir {
                Some(d) => d,
                None => app.path().app_data_dir()?,
            };
            std::fs::create_dir_all(&dir)?;
            let core = open(&dir, secrets, Arc::new(WindowSink(app.handle().clone())))?;
            app.manage(core.clone());
            tauri::async_runtime::spawn(async move { app_tasks(core).await });
            Ok(())
        })
}

fn open(dir: &Path, secrets: Arc<dyn secrets::SecretStore>, sink: Arc<dyn EventSink>) -> error::Result<Arc<Core>> {
    let db = db::Db::open(&dir.join("bakunet.sqlite"))?;
    let level = db.with(db::load_settings)?.log_level;
    logging::init(&dir.join("logs"), &level);
    log::info!("BakuNet {} started on {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS);
    Core::new(db, secrets, sink)
}

/// Runs until shutdown, then lets every task finish its last write.
async fn app_tasks(core: Arc<Core>) {
    for t in core.start() {
        if let Err(e) = t.await {
            log::error!("A background task ended unexpectedly: {e}");
        }
    }
    STOPPED.notify_one();
}

static STOPPED: std::sync::LazyLock<tokio::sync::Notify> = std::sync::LazyLock::new(tokio::sync::Notify::new);

pub fn run() {
    let builder = tauri::Builder::default().plugin(tauri_plugin_single_instance::init(|app, _, _| {
        // Two copies would fight over one database.
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
    }));
    let app = match configure(builder, Arc::new(secrets::KeyringStore), None).build(tauri::generate_context!()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("BakuNet could not start: {e}");
            std::process::exit(1);
        }
    };
    app.run(|app, event| {
        if let RunEvent::Exit = event
            && let Some(core) = app.try_state::<Arc<Core>>()
        {
            core.shutdown.cancel();
            tauri::async_runtime::block_on(async {
                let _ = tokio::time::timeout(Duration::from_secs(3), STOPPED.notified()).await;
            });
            log::info!("BakuNet stopped");
        }
    });
}
