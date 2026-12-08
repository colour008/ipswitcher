use crate::types::{AppConfig, HostHistory};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// 是否位于标准受保护安装目录（Program Files / Windows），据此判定为安装版
fn under_protected_install_dir(dir: &Path) -> bool {
    let lower = dir.to_string_lossy().to_lowercase();
    lower.contains("program files") || lower.starts_with("c:\\windows")
}

/// 程序分发形态：安装版（Program Files 等受保护目录）/ 便携目录（含 portable.marker）/ 绿色单文件
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallFlavor {
    Installed,
    Portable,
    Standalone,
}

/// 判断当前安装形态：
/// - exe 同级存在 `installed.marker`：强制按安装版处理；
/// - exe 同级存在 `portable.marker`：强制按便携目录处理；
/// - 无标记时：exe 位于 Program Files / Windows 等受保护目录视为安装版，
///   其余普通目录（桌面、下载、U盘、解压目录等）视为绿色单文件。
pub fn install_flavor() -> InstallFlavor {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("installed.marker").exists() {
                return InstallFlavor::Installed;
            }
            if dir.join("portable.marker").exists() {
                return InstallFlavor::Portable;
            }
            if under_protected_install_dir(dir) {
                return InstallFlavor::Installed;
            }
            return InstallFlavor::Standalone;
        }
    }
    InstallFlavor::Installed
}

/// 判断当前是否为便携/绿色版（配置随 exe 走）：安装版之外均按绿色存储处理
fn is_portable() -> bool {
    !matches!(install_flavor(), InstallFlavor::Installed)
}

/// 在 Tauri AppHandle 创建前读取启动偏好，供 Windows 入口决定是否需要 UAC 提权。
pub fn load_startup_config() -> AppConfig {
    let path = if is_portable() {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("config.json")))
    } else {
        std::env::var_os("APPDATA").map(|app_data| {
            PathBuf::from(app_data)
                .join("com.jamhoo.ipswitcher")
                .join("config.json")
        })
    };
    path.and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str::<AppConfig>(&text).ok())
        .unwrap_or_default()
}

/// 更新 Tauri 启动前使用的配置文件；便携版与安装版路径和 `config_path` 保持一致。
pub fn save_startup_config(config: &AppConfig) -> Result<(), String> {
    let path = if is_portable() {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("config.json")))
    } else {
        std::env::var_os("APPDATA").map(|app_data| {
            PathBuf::from(app_data)
                .join("com.jamhoo.ipswitcher")
                .join("config.json")
        })
    }
    .ok_or_else(|| "无法定位软件配置目录".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败：{e}"))?;
    }
    let text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| format!("配置写入失败：{e}"))
}

/// 配置文件路径：
/// - 便携版：软件同级目录 config.json（U 盘携带，配置随包走）
/// - 安装版：系统 AppData 配置目录
pub fn config_path(app: &AppHandle) -> PathBuf {
    if is_portable() {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                return dir.join("config.json");
            }
        }
    }
    let dir = app
        .path()
        .app_config_dir()
        .unwrap_or_else(|_| PathBuf::from("."));
    let _ = fs::create_dir_all(&dir);
    dir.join("config.json")
}

static CONFIG_WRITE_LOCK: Mutex<()> = Mutex::new(());

fn read_config(path: &Path) -> Result<AppConfig, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("配置格式无效：{e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AppConfig::default()),
        Err(e) => Err(format!("配置读取失败：{e}")),
    }
}

fn write_config(path: &Path, config: &AppConfig) -> Result<(), String> {
    let text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    let temporary = path.with_extension("json.tmp");
    let result = fs::write(&temporary, text).and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(|e| format!("配置写入失败：{e}"))
}

pub fn load_config(app: &AppHandle) -> AppConfig {
    read_config(&config_path(app)).unwrap_or_default()
}

fn update_config_file(path: &Path, update: impl FnOnce(&mut AppConfig)) -> Result<(), String> {
    let _guard = CONFIG_WRITE_LOCK.lock().map_err(|_| "配置文件不可用".to_string())?;
    let mut config = read_config(path)?;
    update(&mut config);
    write_config(path, &config)
}

pub fn save_config(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
    save_config_with_animation_preference(app, config, None)
}

pub fn save_config_with_animation_preference(
    app: &AppHandle,
    config: &AppConfig,
    interface_animations_enabled: Option<bool>,
) -> Result<(), String> {
    save_config_snapshot(&config_path(app), config, interface_animations_enabled)
}

fn save_config_snapshot(
    path: &Path,
    config: &AppConfig,
    interface_animations_enabled: Option<bool>,
) -> Result<(), String> {
    update_config_file(path, |current| {
        // 常用 DNS 独立保存，通用设置和挂件写入时保留最新的 DNS 清单。
        let mut snapshot = config.clone();
        snapshot.dns_presets = current.dns_presets.take();
        snapshot.custom_dns_profiles = std::mem::take(&mut current.custom_dns_profiles);
        // 只有设置页显式提交时才更新动画偏好，避免其他窗口的旧快照覆盖它。
        snapshot.interface_animations_enabled =
            interface_animations_enabled.or(current.interface_animations_enabled);
        *current = snapshot;
    })
}

pub fn update_dns_config(
    app: &AppHandle,
    update: impl FnOnce(&mut AppConfig),
) -> Result<(), String> {
    update_config_file(&config_path(app), update)
}

static HOST_HISTORY_LOCK: Mutex<()> = Mutex::new(());

fn history_path(app: &AppHandle) -> PathBuf {
    config_path(app).with_file_name("host-history.json")
}

pub fn load_host_history(app: &AppHandle) -> Result<Vec<HostHistory>, String> {
    match fs::read(history_path(app)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(load_config(app).host_history),
        Err(e) => Err(e.to_string()),
    }
}

fn write_host_history(app: &AppHandle, history: &[HostHistory]) -> Result<(), String> {
    let path = history_path(app);
    let temporary = path.with_extension("json.tmp");
    let data = serde_json::to_vec(history).map_err(|e| e.to_string())?;
    fs::write(&temporary, data).map_err(|e| e.to_string())?;
    fs::rename(temporary, path).map_err(|e| e.to_string())
}

pub fn migrate_host_history(app: &AppHandle) -> Result<(), String> {
    let mut config = load_config(app);
    if config.host_history.is_empty() {
        return Ok(());
    }
    // 若上次在写入新文件后退出，验证新文件后即可继续清理旧字段。
    if history_path(app).try_exists().map_err(|e| e.to_string())? {
        let _ = load_host_history(app)?;
    } else {
        write_host_history(app, &config.host_history)?;
    }
    config.host_history.clear();
    save_config(app, &config)
}

pub fn update_host_history(
    app: &AppHandle,
    update: impl FnOnce(&mut Vec<HostHistory>),
) -> Result<(), String> {
    let _guard = HOST_HISTORY_LOCK.lock().map_err(|_| "扫描历史不可用".to_string())?;
    let mut history = load_host_history(app)?;
    update(&mut history);
    write_host_history(app, &history)
}

#[cfg(test)]
mod tests {
    use super::{read_config, save_config_snapshot, update_config_file};
    use crate::types::DnsCustomProfile;
    use serde_json::json;
    use std::time::SystemTime;

    #[test]
    fn animation_preference_survives_stale_config_writes() -> Result<(), String> {
        let stamp = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!(
            "ipswitcher-animation-config-{}-{stamp}.json",
            std::process::id()
        ));
        let result = (|| {
            std::fs::write(&path, r#"{"theme":"dark"}"#).map_err(|e| e.to_string())?;
            let old_config = read_config(&path)?;
            assert!(!old_config.interface_animations_enabled.unwrap_or(false));
            save_config_snapshot(&path, &old_config, Some(true))?;
            save_config_snapshot(&path, &old_config, None)?;
            assert_eq!(read_config(&path)?.interface_animations_enabled, Some(true));

            let enabled_config = read_config(&path)?;
            save_config_snapshot(&path, &enabled_config, Some(false))?;
            save_config_snapshot(&path, &enabled_config, None)?;
            assert_eq!(read_config(&path)?.interface_animations_enabled, Some(false));
            Ok(())
        })();
        let _ = std::fs::remove_file(&path);
        result
    }

    #[test]
    fn config_writes_preserve_dns_overrides_and_custom_entries() -> Result<(), String> {
        let stamp = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!(
            "ipswitcher-dns-config-{}-{stamp}.json",
            std::process::id()
        ));
        let result = (|| {
            std::fs::write(&path, r#"{"theme":"dark"}"#).map_err(|e| e.to_string())?;
            let mut old_config = read_config(&path)?;
            assert!(old_config.dns_presets.is_none());
            let custom: DnsCustomProfile = serde_json::from_value(json!({
                "id": "personal",
                "region": "domestic",
                "vendor": "个人",
                "name": "家庭 DNS",
                "primary": "192.0.2.53"
            }))
            .unwrap();
            update_config_file(&path, |config| {
                config.dns_presets = Some(json!([]));
                config.custom_dns_profiles.push(custom);
            })?;
            old_config.theme = Some("light".into());
            save_config_snapshot(&path, &old_config, None)?;
            let saved = read_config(&path)?;
            assert_eq!(saved.dns_presets, Some(json!([])));
            assert_eq!(saved.custom_dns_profiles[0].id, "personal");
            assert_eq!(saved.theme.as_deref(), Some("light"));

            let invalid_presets = json!([{"primary": 42}]);
            update_config_file(&path, |config| {
                config.dns_presets = Some(invalid_presets.clone());
            })?;
            save_config_snapshot(&path, &old_config, None)?;
            assert_eq!(read_config(&path)?.dns_presets, Some(invalid_presets));
            Ok(())
        })();
        let _ = std::fs::remove_file(&path);
        result
    }
}
