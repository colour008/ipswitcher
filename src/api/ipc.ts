import { Channel, invoke } from "@tauri-apps/api/core";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  AdapterSnapshot,
  AdapterTrafficCounters,
  SocketCounts,
  AppConfig,
  IpProfile,
  PendingAction,
  StaticInput,
  ScanBatch,
  ScanDoneResult,
  UpdateInfo,
  UpdateProgress,
  DnsProbeTarget,
  DnsProbeResult,
  DnsTransport,
  DnsCustomItem,
  IspDnsInfo,
} from "@/types";

export const listAdapters = (force: boolean) =>
  invoke<AdapterSnapshot>("list_adapters", { force });
export const scheduleAdapterRefresh = () => invoke<void>("schedule_adapter_refresh");
export const getAdapterTraffic = (name: string, ifIndex: number | null) =>
  invoke<AdapterTrafficCounters>("get_adapter_traffic", { name, ifIndex });
export const getSocketCounts = () => invoke<SocketCounts>("get_socket_counts");

export const applyStatic = (input: StaticInput) =>
  invoke<string>("apply_static", { input });

export const applyDhcp = (name: string, resetDns: boolean) =>
  invoke<string>("apply_dhcp", { name, resetDns });

export const applyDns = (name: string, dns1: string, dns2?: string | null) =>
  invoke<string>("apply_dns", { name, dns1, dns2 });

/** 批量探测 DNS 服务器解析延迟 */
export function probeDnsServers(
  adapterName: string, ifIndex: number | null, transport: DnsTransport, targets: DnsProbeTarget[],
  receive: (result: DnsProbeResult) => void,
) {
  const onResult = new Channel<DnsProbeResult>(receive);
  return invoke<void>("probe_dns_servers", { adapterName, ifIndex, transport, targets, onResult });
}

/** 查询指定网卡对应的运营商 / DHCP 下发 DNS */
export const getIspDns = (adapterName: string, ifIndex: number | null) =>
  invoke<IspDnsInfo>("get_isp_dns", { adapterName, ifIndex });

export const saveDnsProfiles = (profiles: DnsCustomItem[]) =>
  invoke<void>("save_dns_profiles", { profiles });

export const saveDnsPresets = (presets: DnsCustomItem[]) =>
  invoke<void>("save_dns_presets", { presets });

export const setAdapterEnabled = (name: string, enabled: boolean) =>
  invoke<string>("set_adapter_enabled", { name, enabled });

export const renameAdapter = (name: string, newName: string) =>
  invoke<string>("rename_adapter", { name, newName });

/** 追加一个静态 IPv4 地址 */
export const addIpv4Address = (name: string, ip: string, mask: string) =>
  invoke<string>("add_ipv4_address", { name, ip, mask });

/** 删除指定的静态 IPv4 地址 */
export const deleteIpv4Address = (name: string, ip: string) =>
  invoke<string>("delete_ipv4_address", { name, ip });

/** 编辑单个静态 IPv4 地址（先加新后删旧） */
export const editIpv4Address = (name: string, oldIp: string, newIp: string, mask: string) =>
  invoke<string>("edit_ipv4_address", { name, oldIp, newIp, mask });

/** 添加默认网关（可指定网关路由跃点数） */
export const addGateway = (name: string, ifIndex: number | null, gateway: string, metric: number | null) =>
  invoke<string>("add_gateway", { name, ifIndex, gateway, metric });

/** 修改默认网关或其路由跃点 */
export const editGateway = (
  name: string,
  ifIndex: number | null,
  oldGateway: string,
  newGateway: string,
  metric: number | null,
) => invoke<string>("edit_gateway", { name, ifIndex, oldGateway, newGateway, metric });

/** 删除指定默认网关 */
export const deleteGateway = (name: string, ifIndex: number | null, gateway: string) =>
  invoke<string>("delete_gateway", { name, ifIndex, gateway });

/** 设置接口跃点：自动由系统计算，关闭自动后手动指定接口跃点数 */
export const setInterfaceMetric = (name: string, ifIndex: number | null, autoMetric: boolean, interfaceMetric: number | null) =>
  invoke<string>("set_interface_metric", { name, ifIndex, autoMetric, interfaceMetric });

export const openNetworkConnections = () =>
  invoke<void>("open_network_connections");

export const runDiagnostic = (
  taskId: string,
  preset: string,
  target: string | null,
  extraArgs: string[]
) =>
  invoke<void>("run_diagnostic", { taskId, preset, target, extraArgs });

export const stopDiagnostic = (taskId: string) =>
  invoke<void>("stop_diagnostic", { taskId });

export const listScanSubnets = (adapter: string, ifIndex: number) =>
  invoke<string[]>("list_scan_subnets", { adapter, ifIndex });

export const runHostScan = (taskId: string, adapter: string, ifIndex: number, subnet: string | null, repeat: boolean) =>
  invoke<void>("run_host_scan", { taskId, adapter, ifIndex, subnet, repeat });

export const stopHostScan = (taskId: string) =>
  invoke<void>("stop_host_scan", { taskId });

export const onScanHostResults = (cb: (p: ScanBatch) => void) =>
  getCurrentWindow().listen<ScanBatch>("scan-host-results", (e) => cb(e.payload));

export const onScanRoundStarted = (cb: (p: { task_id: string; ips: string[] }) => void) =>
  getCurrentWindow().listen<{ task_id: string; ips: string[] }>("scan-round-started", (e) => cb(e.payload));

export const onScanWaiting = (cb: (id: string) => void) =>
  getCurrentWindow().listen<string>("scan-waiting", (e) => cb(e.payload));

export const onScanDone = (cb: (p: ScanDoneResult) => void) =>
  getCurrentWindow().listen<ScanDoneResult>("scan-done", (e) => cb(e.payload));

export const elevateAction = (action: PendingAction) =>
  invoke<void>("elevate_action", { action });

/** 以管理员权限重启本程序；返回 false 表示当前已是管理员 */
export const restartAsAdmin = () => invoke<boolean>("restart_as_admin");

/** 启动时是否应弹出管理员权限询问 */
export const shouldPromptAdmin = () => invoke<boolean>("should_prompt_admin");

export const getConfig = () => invoke<AppConfig>("get_config");

export const saveConfig = (
  config: AppConfig,
  trafficMonitorEnabled?: boolean,
  interfaceAnimationsEnabled?: boolean,
) =>
  invoke<void>("save_config_cmd", { config, trafficMonitorEnabled, interfaceAnimationsEnabled });

export const onTrafficMonitorChanged = (cb: (enabled: boolean) => void) =>
  listen<boolean>("traffic-monitor-changed", (e) => cb(e.payload));

export const checkAdmin = () => invoke<boolean>("check_admin");

export const openDevTools = () => invoke<void>("open_devtools");

export const setWindowTheme = (dark: boolean) =>
  invoke<void>("set_window_theme", { dark });

export const showWidget = () => invoke<void>("show_widget");

export const hideWidget = () => invoke<void>("hide_widget");
export const restoreMainWindow = () => invoke<void>("restore_main_window");
export const getWidgetPinned = () => invoke<boolean>("widget_pinned");
export const setWidgetAdapter = (name: string) => invoke<void>("set_widget_adapter", { name });

export const onMainVisibilityChanged = (cb: (visible: boolean) => void) =>
  getCurrentWindow().listen<boolean>("main-visibility-changed", (e) => cb(e.payload));

export const onWidgetAdapterChanged = (cb: (name: string) => void) =>
  getCurrentWindow().listen<string>("widget-adapter-changed", (e) => cb(e.payload));

export const setWidgetOpacity = (opacity: number) =>
  invoke<void>("set_widget_opacity", { opacity });

export const setWidgetTheme = (theme: "light" | "dark") =>
  invoke<void>("set_widget_theme", { theme });

export const setWidgetProfile = (id: string | null) =>
  invoke<void>("set_widget_profile", { id });

export const saveWidgetSize = (width: number, height: number) =>
  invoke<void>("save_widget_size", { width, height });

export const setWidgetPinned = (pinned: boolean) =>
  invoke<void>("set_widget_pinned", { pinned });

export const setAutostart = (enabled: boolean) =>
  invoke<void>("set_autostart", { enabled });

export const getAutostart = () => invoke<boolean>("get_autostart");

/// 挂件固定/穿透状态变化（托盘菜单或挂件图标触发）
export function onWidgetPinChanged(cb: (pinned: boolean) => void): Promise<UnlistenFn> {
  return listen<boolean>("widget-pin-changed", (e) => cb(e.payload));
}

/// 两个窗口直接复用后端发布的网卡快照。
export function onAdaptersChanged(cb: (snapshot: AdapterSnapshot) => void): Promise<UnlistenFn> {
  return listen<AdapterSnapshot>("adapters-changed", (e) => cb(e.payload));
}

/// 广播配置（方案 / 默认网卡等）已变化，挂件收到后重载配置
export function emitConfigChanged() {
  void emit("config-changed", null);
}

/// 挂件订阅配置变化事件
export function onConfigChanged(cb: () => void): Promise<UnlistenFn> {
  return listen("config-changed", () => cb());
}

export type DiagLinePayload = { task_id: string; line: string };
export type DiagDonePayload = { task_id: string; code: number };
export type TrayResultPayload = { ok: boolean; message: string };

export function onDiagLine(
  cb: (p: DiagLinePayload) => void
): Promise<UnlistenFn> {
  return getCurrentWindow().listen<DiagLinePayload>("diag-line", (e) => cb(e.payload));
}

export function onDiagDone(
  cb: (p: DiagDonePayload) => void
): Promise<UnlistenFn> {
  return getCurrentWindow().listen<DiagDonePayload>("diag-done", (e) => cb(e.payload));
}

export function onTrayApplyResult(
  cb: (p: TrayResultPayload) => void
): Promise<UnlistenFn> {
  return listen<TrayResultPayload>("tray-apply-result", (e) => cb(e.payload));
}

/** 检查 GitHub Release 是否存在更新 */
export const checkUpdate = () => invoke<UpdateInfo>("check_update");

/** 下载更新包到临时目录，返回本地临时文件路径 */
export const downloadUpdate = (
  url: string,
  fileName: string,
  digest: string | null,
  expectedSize: number
) =>
  invoke<string>("download_update", { url, fileName, digest, expectedSize });

/** 请求取消当前进行中的更新包下载 */
export const cancelDownload = () => invoke<void>("cancel_download");

/** 应用更新：安装版拉起安装器，绿色版退出后由辅助进程覆盖并重启 */
export const applyUpdate = (assetPath: string, assetName: string) =>
  invoke<void>("apply_update", { assetPath, assetName });

/** 订阅更新包下载进度 */
export const onUpdateProgress = (cb: (p: UpdateProgress) => void) =>
  listen<UpdateProgress>("update-download-progress", (e) => cb(e.payload));

export type { IpProfile };
export type { UnlistenFn } from "@tauri-apps/api/event";
