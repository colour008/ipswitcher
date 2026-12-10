use crate::config::{load_config, save_config};
use std::io::ErrorKind;
use tauri::{menu::CheckMenuItem, AppHandle, Manager};
use winreg::{
    enums::{HKEY_CURRENT_USER, KEY_SET_VALUE},
    RegKey,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "IPSwitcher";

/// 托盘「开机自启」勾选项句柄，用于设置面板/命令切换时同步勾选状态
pub struct AutostartMenu(pub CheckMenuItem<tauri::Wry>);

/// 只有加载内嵌资源的正式构建可以登记开机启动。
pub const fn supported() -> bool {
    !cfg!(debug_assertions) && !tauri::is_dev()
}

/// 注册表中是否已登记开机自启（以实际登记状态为准）
pub fn is_registered() -> bool {
    supported()
        && RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(RUN_KEY)
            .and_then(|key| key.get_raw_value(VALUE_NAME))
            .is_ok()
}

fn register() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("定位程序路径失败：{e}"))?;
    let command_line = format!("\"{}\"", exe.display());
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
        .and_then(|(key, _)| key.set_value(VALUE_NAME, &command_line))
        .map_err(|e| format!("写入开机启动项失败：{e}"))
}

fn unregister() -> Result<(), String> {
    match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
        .and_then(|key| key.delete_value(VALUE_NAME))
    {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("移除开机启动项失败：{error}")),
    }
}

/// 按目标状态登记/移除开机自启，持久化配置并同步托盘勾选
pub fn apply(app: &AppHandle, enabled: bool) -> Result<(), String> {
    if !supported() {
        return if enabled {
            Err("调试构建不支持开机自启".to_string())
        } else {
            Ok(())
        };
    }

    if enabled {
        register()?;
    } else {
        unregister()?;
    }
    let mut cfg = load_config(app);
    cfg.autostart = Some(enabled);
    if let Some(menu) = app.try_state::<AutostartMenu>() {
        let _ = menu.0.set_checked(enabled);
    }
    save_config(app, &cfg)
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    apply(&app, enabled)
}

#[tauri::command]
pub fn get_autostart() -> Result<bool, String> {
    Ok(is_registered())
}
