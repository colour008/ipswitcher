# IPSwitcher 网卡 IP 快速切换工具

基于 **Tauri v2 + Vue 3 + TypeScript + Vite + Element Plus** 的 Windows 桌面工具，支持网卡 IP/DNS 快速切换、单网卡多 IP / 多网关与接口跃点管理、多网卡批量管理、配置库保存与新建、主机扫描、常用 DNS 测速对比、网络监控（含速率趋势曲线与 TCP/UDP 连接统计）、常用网络诊断，并支持应用内检查版本更新。

## 界面预览

**主窗口 · IP 配置**

| 浅色主题 | 深色主题 |
| --- | --- |
| <img src="./screenshots/main-window.png" width="440" alt="主窗口 IP 配置（浅色）" /> | <img src="./screenshots/main-window-dark.png" width="440" alt="主窗口 IP 配置（深色）" /> |

**高级 IP 设置**

<img src="./screenshots/advanced-ip.png" width="560" alt="高级 IP 设置：多 IP / 多网关 / 接口跃点" />

**主机扫描**

<img src="./screenshots/network-scan.png" width="900" alt="网段主机扫描" />

**网络诊断**

<img src="./screenshots/diagnostics.png" width="900" alt="网络诊断" />

**常用 DNS**

<img src="./screenshots/common-dns.png" width="900" alt="常用 DNS 测速对比" />

**桌面挂件**

| 挂件 · 浅色主题实色| 挂件 · 深色主题透明|
|--------------------------------------------------------------------|-----------------------------------------------------------------------|
| <img src="./screenshots/widget.png" width="220" alt="桌面挂件（半透明）" /> | <img src="./screenshots/widget-alt.png" width="220" alt="桌面挂件（实色）" /> |

## 技术栈

- 桌面框架：Tauri v2（Rust 后端，Windows 原生接口 / netsh / CIM-WMI）
- 前端：Vue 3 + TypeScript + Vite + Element Plus
- 适配系统：Windows 10 / Windows 11 x64

## 快速开始

### 环境要求

- Node.js 20.19+ / 22 LTS
- Rust 1.77+（MSVC 工具链，Visual Studio 生成工具）
- WebView2 运行时

### 命令

```bash
# 安装前端依赖
npm install

# 开发模式（启动 Vite 与 Tauri 窗口）
npm run app:dev

# 仅构建前端静态产物
npm run build

# 发布构建（编译 release 并生成 NSIS 安装包）
npm run app:build
```

## 核心后端命令

| 命令 | 说明 |
| --- | --- |
| `list_adapters` | 枚举网卡及当前配置（CIM/WMI + Get-NetAdapter） |
| `get_adapter_traffic` | 读取网卡累计收发字节（Windows IP Helper API） |
| `apply_static` | 应用静态 IP（可同步 DNS） |
| `apply_dhcp` | 切换 DHCP，可选同时恢复 DNS 自动获取 |
| `apply_dns` | 仅修改 DNS 服务器 |
| `set_adapter_enabled` | 启用 / 禁用指定网卡 |
| `rename_adapter` | 重命名网卡 |
| `open_network_connections` | 打开系统「网络连接」面板（ncpa.cpl） |
| `run_diagnostic` / `stop_diagnostic` | 异步执行诊断命令并支持停止，逐行回流 `diag-line` 事件 |
| `run_host_scan` / `stop_host_scan` | 异步探测主机并支持停止 |
| `elevate_action` | 落盘待决操作并以管理员身份重启执行（UAC） |
| `get_config` / `save_config_cmd` | 读取 / 保存本地配置 |
| `check_admin` | 判断当前是否具备管理员权限 |
| `set_autostart` / `get_autostart` | 读写开机自启状态 |
| `check_update` | 检查 GitHub Release 是否存在新版本，并按当前分发形态匹配更新资产；直连失败自动回退内置加速节点 |
| `download_update` | 下载更新包到临时目录，流式回传下载进度；直连失败依次回退加速节点，优先校验 SHA256、缺失时回退校验大小 |
| `apply_update` | 应用更新：安装版拉起安装器，绿色 / 便携版退出后覆盖主程序并重启 |

> 挂件显隐、透明度、尺寸固定、主题切换等内部命令由前端挂件组件直接调用，未在上表列出。

## 配置持久化

- 便携版和绿色单文件版：可执行文件同级目录 `config.json`
- 安装版：`%APPDATA%\com.jamhoo.ipswitcher\config.json`

常用 DNS 页内可以编辑厂商预置、添加和编辑自定义条目。编辑厂商条目时，完整厂商清单会写入 `dns_presets`；自定义条目仍保存在 `custom_dns_profiles`。保存条目只更新清单，需要点击「应用」才会更改网卡 DNS。

旧配置缺少 `dns_presets` 时会使用[内置清单](src/data/dns-presets.json)；手动设为 `[]` 可以清空厂商预置，自定义条目仍可使用。手动修改文件后重启应用即可生效。厂商条目的 `id` 需在清单内唯一，`region` 为 `domestic` 或 `international`，`vendor` 和 `name` 分别为厂商和方案名称，`primary` 为 IPv4 地址，`secondary` 可省略或设为 `null`。

## 下载产物

最新版本见 [Releases](https://github.com/colour008/ipswitcher/releases)，当前 v2.4.3 产物如下：

| 产物 | 文件 | 说明 |
| --- | --- | --- |
| NSIS 安装包 | [IPSwitcher_2.4.3_x64-setup.exe](https://github.com/colour008/ipswitcher/releases/download/v2.4.3/IPSwitcher_2.4.3_x64-setup.exe) | x64 安装包，可选安装路径、创建桌面快捷方式 |
| 绿色便携版 | [IPSwitcher_v2.4.3_portable.zip](https://github.com/colour008/ipswitcher/releases/download/v2.4.3/IPSwitcher_v2.4.3_portable.zip) | 解压即用，配置保存在程序同级目录 |
| 免安装单文件 | [IPSwitcher.exe](https://github.com/colour008/ipswitcher/releases/download/v2.4.3/IPSwitcher.exe) | 单文件可执行程序 |

## 版本产品线

项目自 v2.5.0 起分为 **Pro** 与 **lite** 两条维护线：

- **lite 版（本仓库当前线，v2.4.3）**：保留网卡 IP/DNS 切换等常用功能，后续只维护发现的已知问题，不再新增功能。
- **Pro 版（独立私有仓库 `ipswitcher-pro`，分支 `pro/2.5.0`）**：在 lite 常用功能基础上，加入内置诊断终端、本机状态监控、网卡识别增强、侧边栏折叠等较多新功能，后续功能持续增加。

详细使用说明见 [使用说明.md](./使用说明.md)。

## ☕ 支持作者

如果 IPSwitcher 对你有帮助，欢迎请作者喝杯咖啡，或补贴一点电费。感谢支持！

<table>
  <tr>
    <td align="center">
      <img src="./src/assets/donation/wechat-qr.png" width="200" alt="微信收款码" />
      <br /><strong>微信</strong>
    </td>
    <td align="center">
      <img src="./src/assets/donation/alipay-qr.png" width="200" alt="支付宝收款码" />
      <br /><strong>支付宝</strong>
    </td>
  </tr>
</table>
