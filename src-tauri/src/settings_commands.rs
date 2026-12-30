use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use tauri::State;

use crate::agent::{
    BridgeError,
    codex::{CodexBridge, CodexRuntimeConfig},
};

const MAX_CONFIG_PACKAGE_BYTES: u64 = 2 * 1024 * 1024;

#[tauri::command]
pub fn start_chatgpt_login(bridge: State<'_, Arc<CodexBridge>>) -> Result<(), BridgeError> {
    bridge.inner().start_chatgpt_login()
}

#[tauri::command]
pub async fn get_diagnostics(
    bridge: State<'_, Arc<CodexBridge>>,
) -> Result<Vec<String>, BridgeError> {
    let bridge = bridge.inner().clone();
    Ok(bridge.diagnostics().await)
}

#[tauri::command]
pub async fn save_codex_runtime_config(
    bridge: State<'_, Arc<CodexBridge>>,
    config: CodexRuntimeConfig,
) -> Result<(), BridgeError> {
    let bridge = bridge.inner().clone();
    bridge.save_runtime_config(config).await
}

#[tauri::command]
pub fn write_config_package(path: String, data: Vec<u8>) -> Result<(), BridgeError> {
    if data.len() as u64 > MAX_CONFIG_PACKAGE_BYTES {
        return Err(BridgeError::new(
            "config_package_too_large",
            "配置包超过允许大小",
        ));
    }
    let path = validate_package_path(&path)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            BridgeError::new(
                "config_package_write_failed",
                format!("无法创建配置包目录：{error}"),
            )
        })?;
    }
    fs::write(&path, data).map_err(|error| {
        BridgeError::new(
            "config_package_write_failed",
            format!("无法写入配置包：{error}"),
        )
    })
}

#[tauri::command]
pub fn read_config_package(path: String) -> Result<Vec<u8>, BridgeError> {
    let path = validate_package_path(&path)?;
    let metadata = fs::metadata(&path).map_err(|error| {
        BridgeError::new(
            "config_package_read_failed",
            format!("无法读取配置包：{error}"),
        )
    })?;
    if metadata.len() > MAX_CONFIG_PACKAGE_BYTES {
        return Err(BridgeError::new(
            "config_package_too_large",
            "配置包超过允许大小",
        ));
    }
    fs::read(&path).map_err(|error| {
        BridgeError::new(
            "config_package_read_failed",
            format!("无法读取配置包：{error}"),
        )
    })
}

fn validate_package_path(raw_path: &str) -> Result<PathBuf, BridgeError> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(BridgeError::new(
            "invalid_config_path",
            "配置包路径不能为空",
        ));
    }
    let path = Path::new(trimmed);
    let valid_extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("rpkg"));
    if !valid_extension {
        return Err(BridgeError::new(
            "invalid_config_path",
            "配置包必须使用 .rpkg 扩展名",
        ));
    }
    Ok(path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_package_path_requires_rpkg_extension() {
        assert!(validate_package_path("C:/temp/scibento.rpkg").is_ok());
        assert!(validate_package_path("C:/temp/scibento.json").is_err());
        assert!(validate_package_path("").is_err());
    }
}
