/** 网卡信息（与 Rust 侧 AdapterInfo 对应） */
export interface AdapterInfo {
  name: string;
  description: string;
  interface_guid: string | null;
  if_index: number | null;
  mac: string | null;
  status: string; // connected / disconnected / disabled
  link_speed: string | null;
  dhcp_enabled: boolean | null;
  ipv4: string[];
  subnet_mask: string[];
  gateway: string | null;
  dns: string[];
  ipv4_dns_mode?: 'static' | 'dhcp' | 'automatic' | null;
  ipv6: string[];
  ipv6_prefix: string[];
  ipv6_gateway: string | null;
  ipv6_dns: string[];
  /** 单网卡高级 IPv4 配置：多地址、多网关与跃点数（只读快照） */
  advanced_ipv4?: AdvancedIpv4Config | null;
}

/** 单个 IPv4 静态地址（地址 + 子网掩码） */
export interface Ipv4Entry {
  ip: string;
  mask: string;
}

/** 默认网关条目（网关地址 + 网关路由跃点数） */
export interface GatewayEntry {
  gateway: string;
  /** null 表示沿用接口跃点 */
  metric: number | null;
}

/** 单网卡高级 IPv4 配置快照 */
export interface AdvancedIpv4Config {
  addresses: Ipv4Entry[];
  gateways: GatewayEntry[];
  auto_metric: boolean | null;
  interface_metric: number | null;
}

/** Network interface counters reported by Windows. */
export interface AdapterSnapshot {
  revision: number;
  adapters: AdapterInfo[];
}

export interface AdapterTrafficCounters {
  sent_bytes: number;
  received_bytes: number;
  sampled_at: number;
}

export interface SocketCounts {
  tcp_established: number | null;
  udp_endpoints: number | null;
  sampled_at_ms: number | null;
}

/** 保存的 IP 方案 */
export interface IpProfile {
  id: string;
  name: string;
  mode: "dhcp" | "static";
  ip?: string | null;
  mask?: string | null;
  gateway?: string | null;
  dns1?: string | null;
  dns2?: string | null;
  /** 主地址之外的附加 IPv4 地址及掩码 */
  extra_ips?: Ipv4Entry[];
  /** 主网关之外的附加默认网关及跃点数 */
  extra_gateways?: GatewayEntry[];
  /** 是否自动跃点；null/缺省表示不记录跃点偏好 */
  auto_metric?: boolean | null;
  /** 手动接口跃点数 */
  interface_metric?: number | null;
}

/** 本地持久化配置 */
export interface AppConfig {
  default_adapter: string | null;
  profiles: IpProfile[];
  adapter_order?: string[];
  pinned?: string[];
  sidebar_width?: number;
  close_action?: "exit" | "tray" | null;
  autostart?: boolean | null;
  widget_visible?: boolean | null;
  traffic_monitor_enabled?: boolean | null;
  interface_animations_enabled?: boolean | null;
  widget_adapter?: string | null;
  widget_opacity?: number | null;
  widget_width?: number | null;
  widget_height?: number | null;
  theme?: "light" | "dark" | null;
  /// 挂件独立主题偏好；为 null 时跟随主界面全局 theme
  widget_theme?: "light" | "dark" | null;
  /// 挂件上次手动选中的固定 IP 方案 id；未命中时回退首套
  widget_profile?: string | null;
  /// 用户自定义的常用 DNS 条目
  custom_dns_profiles?: DnsCustomItem[];
  /// 手动编辑的厂商 DNS 清单，使用前需验证。
  dns_presets?: unknown;
  /** 启动管理员询问是否已选“暂不”（true 后不再自动弹窗，可在设置页手动启用） */
  admin_prompt_dismissed?: boolean | null;
  /** 勾选后不再自动弹出更新提示，仅在设置齿轮保留红点；手动检查更新仍可打开弹窗 */
  update_snoozed?: boolean | null;
  elevate_on_startup?: boolean | null;
}

export interface ScanHostResult {
  ip: string;
  status: "online" | "offline" | "undiscovered";
  last_seen: number | null;
  hostname: string | null;
  mac: string | null;
}

export interface ScanBatch {
  task_id: string;
  scanned: number;
  rows: ScanHostResult[];
}

export interface ScanDoneResult {
  task_id: string;
  scanned: number;
  cancelled: boolean;
  error: string | null;
}

export interface StaticInput {
  name: string;
  ip: string;
  mask: string;
  gateway?: string | null;
  dns1?: string | null;
  dns2?: string | null;
  extra_ips?: Ipv4Entry[];
  extra_gateways?: GatewayEntry[];
  auto_metric?: boolean | null;
  interface_metric?: number | null;
}

export type PendingAction =
  | {
      kind: "Static";
      names: string[];
      ip: string;
      mask: string;
      gateway?: string | null;
      dns1?: string | null;
      dns2?: string | null;
      extra_ips?: Ipv4Entry[];
      extra_gateways?: GatewayEntry[];
      auto_metric?: boolean | null;
      interface_metric?: number | null;
    }
  | { kind: "Dhcp"; names: string[]; reset_dns: boolean }
  | { kind: "Dns"; names: string[]; dns1: string; dns2?: string | null }
  | { kind: "Toggle"; names: string[]; enabled: boolean }
  | { kind: "Rename"; name: string; new_name: string }
  | { kind: "AddAddress"; name: string; ip: string; mask: string }
  | { kind: "DeleteAddress"; name: string; ip: string }
  | { kind: "EditAddress"; name: string; old_ip: string; new_ip: string; mask: string }
  | { kind: "AddGateway"; name: string; if_index: number | null; gateway: string; metric: number | null }
  | { kind: "EditGateway"; name: string; if_index: number | null; old_gateway: string; new_gateway: string; metric: number | null }
  | { kind: "DeleteGateway"; name: string; if_index: number | null; gateway: string }
  | { kind: "SetInterfaceMetric"; name: string; if_index: number | null; auto_metric: boolean; interface_metric: number | null };

/** 检查更新结果（与 Rust 侧 UpdateInfo 对应） */
export interface UpdateInfo {
  hasUpdate: boolean;
  currentVersion: string;
  latestVersion: string;
  /** Release Notes 正文（Markdown，前端渲染） */
  notes: string;
  /** 当前分发形态：installed / portable / standalone */
  flavor: string;
  assetName: string | null;
  assetUrl: string | null;
  assetSize: number;
  assetDigest: string | null;
  message: string | null;
}

/** 更新包下载进度 */
export interface UpdateProgress {
  downloaded: number;
  total: number;
}

/** DNS 测速区域：国内 / 国际 */
export type DnsRegion = 'domestic' | 'international';
export type DnsTransport = 'udp' | 'tcp';

/** DNS 单条测速状态 */
export type DnsProbeStatus = 'idle' | 'running' | 'ok' | 'timeout' | 'error';

/** 常用 DNS 条目（预置 + 自定义合并后的视图模型） */
export interface DnsPresetItem {
  id: string;
  region: DnsRegion;
  /** 厂商分组名称 */
  vendor: string;
  /** 节点 / 方案名称 */
  name: string;
  primary: string;
  secondary?: string;
  isCustom?: boolean;
}

/** 持久化到配置的自定义 DNS 条目 */
export interface DnsCustomItem {
  id: string;
  region: DnsRegion;
  vendor: string;
  name: string;
  primary: string;
  secondary?: string | null;
}

/** 单次测速请求目标 */
export interface DnsProbeTarget {
  id: string;
  ip: string;
  domain: string;
  rounds?: number;
  timeout_ms?: number;
  cold_query?: boolean;
}

/** 单条 DNS 测速结果 */
export interface DnsProbeResult {
  id: string;
  ip: string;
  domain: string;
  avg_ms: number | null;
  min_ms: number | null;
  max_ms: number | null;
  success_count: number;
  total_rounds: number;
  timeout_count: number | null;
  timeout_ms: number;
  nxdomain_count: number;
  status: 'ok' | 'timeout' | 'error';
  error_msg?: string | null;
}

/** 运营商 / DHCP 下发 DNS 信息 */
export interface IspDnsInfo {
  adapter_name: string;
  dhcp_enabled: boolean | null;
  dns_list: string[];
  source: 'dhcp' | 'interface_dhcp_config' | 'none';
}
