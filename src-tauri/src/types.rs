use serde::{Deserialize, Serialize};

/// 网卡信息（前端列表与详情展示使用）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdapterInfo {
    /// 接口别名（netsh / PowerShell 使用的名称，作为操作标识）
    pub name: String,
    /// 设备描述
    pub description: String,
    pub interface_guid: Option<String>,
    pub if_index: Option<u32>,
    pub mac: Option<String>,
    /// connected / disconnected
    pub status: String,
    pub link_speed: Option<String>,
    pub dhcp_enabled: Option<bool>,
    pub ipv4: Vec<String>,
    pub subnet_mask: Vec<String>,
    pub gateway: Option<String>,
    pub dns: Vec<String>,
    #[serde(default)]
    pub ipv4_dns_mode: Option<Ipv4DnsMode>,
    /// IPv6 地址列表（已去除 %区域编号）
    #[serde(default)]
    pub ipv6: Vec<String>,
    /// 与 ipv6 一一对应的前缀长度（数字字符串，如 "64"）
    #[serde(default)]
    pub ipv6_prefix: Vec<String>,
    /// IPv6 默认网关
    #[serde(default)]
    pub ipv6_gateway: Option<String>,
    /// IPv6 DNS 服务器列表
    #[serde(default)]
    pub ipv6_dns: Vec<String>,
    /// 单网卡高级 IPv4 配置：多地址、多网关与跃点数（只读快照，供高级设置面板展示）
    #[serde(default)]
    pub advanced_ipv4: Option<AdvancedIpv4Config>,
}

/// 单个 IPv4 静态地址（地址 + 子网掩码）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Ipv4Entry {
    pub ip: String,
    pub mask: String,
}

/// 默认网关条目（网关地址 + 网关路由跃点数）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct GatewayEntry {
    pub gateway: String,
    /// None 表示沿用接口跃点。
    pub metric: Option<u32>,
}

/// 单网卡高级 IPv4 配置快照
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AdvancedIpv4Config {
    /// 全部静态 IPv4 地址及掩码（与系统高级 TCP/IP 设置一致）
    pub addresses: Vec<Ipv4Entry>,
    /// 默认网关列表及对应网关跃点数
    pub gateways: Vec<GatewayEntry>,
    /// 是否启用自动跃点；None 表示读取不到
    pub auto_metric: Option<bool>,
    /// 手动接口跃点数；自动跃点时通常为系统计算值
    pub interface_metric: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ipv4DnsMode {
    Static,
    Dhcp,
    Automatic,
}

/// 保存的静态 IP 方案
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpProfile {
    pub id: String,
    pub name: String,
    /// dhcp / static
    pub mode: String,
    pub ip: Option<String>,
    pub mask: Option<String>,
    pub gateway: Option<String>,
    pub dns1: Option<String>,
    pub dns2: Option<String>,
    /// 主地址之外的附加 IPv4 地址及掩码（旧配置缺省时为空）
    #[serde(default)]
    pub extra_ips: Vec<Ipv4Entry>,
    /// 主网关之外的附加默认网关及跃点数（旧配置缺省时为空）
    #[serde(default)]
    pub extra_gateways: Vec<GatewayEntry>,
    /// 是否自动跃点；None 表示不记录跃点偏好
    #[serde(default)]
    pub auto_metric: Option<bool>,
    /// 手动接口跃点数；自动跃点或未记录时为 None
    #[serde(default)]
    pub interface_metric: Option<u32>,
}

/// 本地持久化配置
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppConfig {
    pub default_adapter: Option<String>,
    #[serde(default)]
    pub profiles: Vec<IpProfile>,
    /// 网卡列表展示顺序（按接口别名排列，未记录的网卡追加在末尾）
    #[serde(default)]
    pub adapter_order: Vec<String>,
    /// 已置顶（固定在列表顶部）的网卡接口别名
    #[serde(default)]
    pub pinned: Vec<String>,
    /// 左侧网卡列表宽度（像素）
    #[serde(default)]
    pub sidebar_width: Option<f64>,
    /// 关闭按钮行为：exit 直接退出，tray 最小化到托盘
    #[serde(default)]
    pub close_action: Option<String>,
    /// 开机是否随系统启动（缺省 true）
    #[serde(default)]
    pub autostart: Option<bool>,
    /// 是否显示桌面挂件（透明悬浮小窗）
    #[serde(default)]
    pub widget_visible: Option<bool>,
    /// 是否监控流量（缺省 true），同时控制主窗口和挂件
    #[serde(default)]
    pub traffic_monitor_enabled: Option<bool>,
    /// 是否开启界面动效（缺省关闭），同时控制主窗口和挂件
    #[serde(default)]
    pub interface_animations_enabled: Option<bool>,
    /// 挂件选中的网卡接口别名
    #[serde(default)]
    pub widget_adapter: Option<String>,
    /// 挂件背景不透明度（0.0 ~ 1.0，0 为全透明），缺省 0.75
    #[serde(default)]
    pub widget_opacity: Option<f64>,
    /// 挂件窗口逻辑宽度（像素）
    #[serde(default)]
    pub widget_width: Option<f64>,
    /// 挂件窗口逻辑高度（像素）
    #[serde(default)]
    pub widget_height: Option<f64>,
    /// 界面主题：light / dark，缺省按深色处理
    #[serde(default)]
    pub theme: Option<String>,
    /// 挂件独立主题偏好；为 None 时跟随主界面全局 theme
    #[serde(default)]
    pub widget_theme: Option<String>,
    /// 挂件上次手动选中的固定 IP 方案 id；未命中时回退首套
    #[serde(default)]
    pub widget_profile: Option<String>,
    /// 用户自定义的常用 DNS 条目
    #[serde(default)]
    pub custom_dns_profiles: Vec<DnsCustomProfile>,
    /// 用户保存的厂商 DNS 清单。保留手动编辑的原值，避免无效 DNS 条目影响其它设置。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dns_presets: Option<serde_json::Value>,
    /// 启动管理员权限询问是否已被用户选择“暂不”（置 true 后不再自动弹窗，可在设置页手动启用）
    #[serde(default)]
    pub admin_prompt_dismissed: Option<bool>,
    /// 用户已选择以管理员权限重启；后续启动时自动通过 UAC 请求管理员权限
    #[serde(default)]
    pub elevate_on_startup: Option<bool>,
    /// 旧版本保存在配置中的扫描历史，迁移成功后从配置中移除。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub host_history: Vec<HostHistory>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostHistory {
    pub adapter: String,
    pub network: String,
    pub ip: String,
    pub last_seen: u64,
    #[serde(default)]
    pub hostname: Option<String>,
    #[serde(default)]
    pub mac: Option<String>,
}

/// 常用 DNS 条目，用于厂商预置和用户自定义方案。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsCustomProfile {
    pub id: String,
    /// domestic / international
    pub region: String,
    /// 厂商分组名称
    pub vendor: String,
    /// 节点 / 方案名称
    pub name: String,
    /// 首选 IPv4
    pub primary: String,
    /// 备用 IPv4（可选）
    #[serde(default)]
    pub secondary: Option<String>,
}

