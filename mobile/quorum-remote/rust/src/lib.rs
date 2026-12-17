pub mod bridge;
pub mod client;
pub mod protocol;
pub mod storage;
pub mod ui;
pub mod updater;

use bridge::start_bridge;
use client::RemoteEngine;
use std::{path::PathBuf, sync::OnceLock, time::Duration};

static BRIDGE_URL: OnceLock<String> = OnceLock::new();

/// Startet die Rust-Runtime und die lokale Brücke einmalig und gibt die WebView-URL zurück.
pub fn start_embedded(
    data_dir: PathBuf,
    app_version: String,
    version_code: i32,
) -> Result<String, String> {
    if let Some(url) = BRIDGE_URL.get() {
        return Ok(url.clone());
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("Runtime-Fehler: {error}"))?;
    let engine = RemoteEngine::new_with_version(&data_dir, app_version, version_code);
    let url = runtime.block_on(async {
        let handle = start_bridge(engine.clone())
            .await
            .map_err(|error| format!("Bridge-Fehler: {error}"))?;
        let auto = engine.clone();
        tokio::spawn(async move {
            auto.auto_connect().await;
        });
        let auto_update = engine.clone();
        tokio::spawn(async move {
            let should_check = auto_update.snapshot().await.settings.auto_check_updates;
            if !should_check {
                return;
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
            let _ = auto_update.check_updates(None).await;
        });
        Ok::<String, String>(handle.url())
    })?;
    // Runtime lebt für die gesamte Prozessdauer der Android-App.
    std::mem::forget(runtime);
    let _ = BRIDGE_URL.set(url.clone());
    Ok(url)
}

#[cfg(target_os = "android")]
mod android_jni {
    use super::start_embedded;
    use jni::{
        JNIEnv,
        objects::{JClass, JString},
        sys::{jint, jstring},
    };
    use std::path::PathBuf;

    // pureline-ignore PL-RS-015: Android JNI requires an unmangled C ABI entry point.
    #[allow(unsafe_code)]
    // SAFETY: signature matches `dev.quorum.remote.NativeBridge.start(String, String, Int): String`.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_quorum_remote_NativeBridge_start<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        data_dir: JString<'local>,
        app_version: JString<'local>,
        version_code: jint,
    ) -> jstring {
        let dir = env
            .get_string(&data_dir)
            .map(|value| PathBuf::from(value.to_string_lossy().into_owned()))
            .unwrap_or_else(|_| PathBuf::from("/data/local/tmp"));
        let version = env
            .get_string(&app_version)
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "1.0.0".to_owned());
        let result = start_embedded(dir, version, version_code)
            .unwrap_or_else(|error| format!("error:{error}"));
        env.new_string(result)
            .map(|value| value.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }
}
