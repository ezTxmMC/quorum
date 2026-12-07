pub mod bridge;
pub mod client;
pub mod protocol;
pub mod storage;
pub mod ui;

use bridge::start_bridge;
use client::RemoteEngine;
use std::{path::PathBuf, sync::OnceLock};

static BRIDGE_URL: OnceLock<String> = OnceLock::new();

/// Startet die Rust-Runtime und die lokale Brücke einmalig und gibt die WebView-URL zurück.
pub fn start_embedded(data_dir: PathBuf) -> Result<String, String> {
    if let Some(url) = BRIDGE_URL.get() {
        return Ok(url.clone());
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("Runtime-Fehler: {error}"))?;
    let engine = RemoteEngine::new(&data_dir);
    let url = runtime.block_on(async {
        let handle = start_bridge(engine.clone())
            .await
            .map_err(|error| format!("Bridge-Fehler: {error}"))?;
        let auto = engine.clone();
        tokio::spawn(async move {
            auto.auto_connect().await;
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
        sys::jstring,
    };
    use std::path::PathBuf;

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_quorum_remote_NativeBridge_start<'local>(
        mut env: JNIEnv<'local>,
        _class: JClass<'local>,
        data_dir: JString<'local>,
    ) -> jstring {
        let dir = env
            .get_string(&data_dir)
            .map(|value| PathBuf::from(value.to_string_lossy().into_owned()))
            .unwrap_or_else(|_| PathBuf::from("/data/local/tmp"));
        let result = start_embedded(dir).unwrap_or_else(|error| format!("error:{error}"));
        env.new_string(result)
            .map(|value| value.into_raw())
            .unwrap_or(std::ptr::null_mut())
    }
}
