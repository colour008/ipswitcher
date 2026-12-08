<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, ref } from 'vue';
import { getCurrentWindow } from '@tauri-apps/api/window';
import appIcon from '../src-tauri/icons/128x128.png';
import { ElMessage, ElMessageBox, ElConfigProvider } from 'element-plus';
import zhCn from 'element-plus/es/locale/lang/zh-cn';
import {
	getConfig,
	saveConfig,
	checkAdmin,
	restartAsAdmin,
	shouldPromptAdmin,
	showWidget,
	hideWidget,
	setWindowTheme,
	onAdaptersChanged,
	onMainVisibilityChanged,
	onTrafficMonitorChanged,
	onWidgetAdapterChanged,
	onConfigChanged,
	getAutostart,
	setAutostart,
	emitConfigChanged,
	openDevTools,
	checkUpdate,
} from '@/api/ipc';
import type { UpdateInfo } from '@/types';
import {
	appConfig,
	adapters,
	currentName,
	refreshAdapters,
	applyAdapterSnapshot,
	normalizeConfig,
} from '@/composables/useStore';
import { useScopedListeners } from '@/composables/useScopedListeners';
import AdapterList from '@/components/AdapterList.vue';
import TrafficMonitor from '@/components/TrafficMonitor.vue';
import AdapterDetail from '@/components/AdapterDetail.vue';
import wechatDonationQr from '@/assets/donation/wechat-qr.png';
import alipayDonationQr from '@/assets/donation/alipay-qr.png';
import catAnimation from '@/assets/cat-animation.svg';
import supportCat from '@/assets/support-cat.svg';

import {
	Setting,
	Sunny,
	Moon,
	Refresh,
	Key,
	Monitor,
	Timer,
	DataLine,
	Close,
	Minus,
	FullScreen,
	CopyDocument,
	Download,
} from '@element-plus/icons-vue';

const Diagnostics = defineAsyncComponent(() => import('@/components/Diagnostics.vue'));
const CommonDns = defineAsyncComponent(() => import('@/components/CommonDns.vue'));
const NetworkScan = defineAsyncComponent(() => import('@/components/NetworkScan.vue'));
const UpdateDialog = defineAsyncComponent(() => import('@/components/UpdateDialog.vue'));

const admin = ref(false);
const appVersion = __APP_VERSION__;
const settingsVisible = ref(false);
const settingsSaving = ref(false);
const settingsPosition = ref<Record<string, string>>({
	top: '48px',
	right: '12px',
	maxHeight: 'calc(100vh - 60px)',
});
const activeTab = ref('ip');
const defaultAdapter = ref('');
const closeAction = ref<'exit' | 'tray'>('tray');
const widgetVisible = ref(true);
const trafficMonitorEnabled = ref(true);
const savedTrafficMonitorEnabled = ref<boolean>();
const interfaceAnimationsEnabled = ref(false);
const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
const prefersReducedMotion = ref(reducedMotion.matches);

function syncReducedMotion() {
	prefersReducedMotion.value = reducedMotion.matches;
}
const autostart = ref(true);
const updateVisible = ref(false);
const updateInfo = ref<UpdateInfo | null>(null);
const updateAvailable = ref(false);
const checkingUpdate = ref(false);
const supportHovered = ref(false);
const supportPinned = ref(false);
const supportPopoverVisible = computed(() => supportHovered.value || supportPinned.value);
const sidebarWidth = ref(350);
const theme = ref<'light' | 'dark'>('dark');
const mainWindow = getCurrentWindow();
const windowShown = ref(true);
const windowMinimized = ref(false);
const pageVisible = ref(!document.hidden);
const monitoringActive = computed(() => windowShown.value && pageVisible.value && !windowMinimized.value);
const animationsActive = computed(() => monitoringActive.value
	&& appConfig.value.interface_animations_enabled === true && !prefersReducedMotion.value);
const windowMaximized = ref(false);
const bodyRef = ref<HTMLElement | null>(null);

/// 调试模式下自绘的极简右键菜单（仅保留「检查元素」）；生产模式不显示任何菜单
const devMenuVisible = ref(false);
const devMenuPos = ref({ x: 0, y: 0 });

/// 版本号展示：后端 tag_name 可能自带 v 前缀，统一为“至多一个 v”
function displayVersion(v?: string | null): string {
	const s = (v ?? '').trim();
	if (!s) return '';
	return /^[vV]/.test(s) ? s : `v${s}`;
}

function closeDevMenu() {
	devMenuVisible.value = false;
}

function onContextMenu(e: MouseEvent) {
	// 一律屏蔽 WebView2 原生整组右键菜单（复制 / 粘贴 / 后退 / 检查等）
	e.preventDefault();
	if (!import.meta.env.DEV) {
		closeDevMenu();
		return;
	}
	// 调试模式：在光标位置弹出仅含「检查元素」的自绘菜单，并防止超出视口
	const menuW = 116;
	const menuH = 34;
	devMenuPos.value = {
		x: Math.min(e.clientX, window.innerWidth - menuW - 8),
		y: Math.min(e.clientY, window.innerHeight - menuH - 8),
	};
	devMenuVisible.value = true;
}

function handleOpenDevTools() {
	closeDevMenu();
	void openDevTools();
}

function onDocPointerDown(e: MouseEvent) {
	const target = e.target as HTMLElement | null;
	if (supportPopoverVisible.value
		&& !target?.closest('.settings-support-trigger')
		&& !target?.closest('.support-donation-popover')) {
		closeSupportPopover();
	}
	if (devMenuVisible.value
		&& !target?.closest('.dev-context-menu')) closeDevMenu();
}

function onDocKeydown(e: KeyboardEvent) {
	if (e.key === 'Escape') {
		closeDevMenu();
		closeSupportPopover();
	}
}

function onSupportVisibilityChange(visible: boolean) {
	supportHovered.value = visible;
}

function toggleSupportPopover() {
	if (supportPinned.value) {
		closeSupportPopover();
	} else {
		supportPinned.value = true;
	}
}

function closeSupportPopover() {
	supportPinned.value = false;
	supportHovered.value = false;
}

function closeSettings() {
	settingsVisible.value = false;
	closeSupportPopover();
}

const DEFAULT_SIDEBAR_WIDTH = 350;
const MIN_WIDTH = 220;
const MAX_WIDTH = 520;
const MIN_MAIN_WIDTH = 320;

let themeApplyId = 0;
type ThemeViewTransition = {
	finished: Promise<void>;
};
type ThemeTransitionHost = {
	startViewTransition?: (callback: () => void) => ThemeViewTransition;
};
let themeRevealLocked = false;

function canUseThemeReveal() {
	const documentHost = document as Document & ThemeTransitionHost;
	return (
		typeof documentHost.startViewTransition === 'function' &&
		!window.matchMedia('(prefers-reduced-motion: reduce)').matches &&
		(navigator.hardwareConcurrency || 0) >= 8
	);
}

function applyTheme(t: 'light' | 'dark', revealFrom?: { x: number; y: number }) {
	const root = document.documentElement;
	const currentApplyId = ++themeApplyId;
	const documentHost = document as Document & ThemeTransitionHost;

	const updateTheme = () => {
		// 根主题与 Vue 状态在同一个更新回调中提交，控件不再分别渐变颜色。
		root.classList.add('theme-switching');
		theme.value = t;
		root.classList.toggle('dark', t === 'dark');
		void setWindowTheme(t === 'dark');
	};
	const scheduleTransitionRestore = () => {
		requestAnimationFrame(() => {
			requestAnimationFrame(() => {
				if (currentApplyId === themeApplyId) {
					root.classList.remove('theme-switching');
				}
			});
		});
	};

	if (revealFrom && canUseThemeReveal() && documentHost.startViewTransition) {
		// 对整窗做一次圆形揭示，避免局部快照与页面其它区域出现主题不一致。
		const originX = revealFrom.x;
		const originY = revealFrom.y;
		const farthestX = Math.max(originX, window.innerWidth - originX);
		const farthestY = Math.max(originY, window.innerHeight - originY);
		root.style.setProperty('--theme-origin-x', `${originX}px`);
		root.style.setProperty('--theme-origin-y', `${originY}px`);
		root.style.setProperty(
			'--theme-reveal-radius',
			`${Math.hypot(farthestX, farthestY) + 24}px`,
		);

		try {
			const transition = documentHost.startViewTransition!(updateTheme);
			themeRevealLocked = true;
			scheduleTransitionRestore();
			void transition.finished
				.catch(() => undefined)
				.finally(async () => {
					root.style.removeProperty('--theme-origin-x');
					root.style.removeProperty('--theme-origin-y');
					root.style.removeProperty('--theme-reveal-radius');
					// 给 WebView 留出一帧清理转场快照，再开放下一次主题切换。
					await new Promise(resolve => window.setTimeout(resolve, 0));
					themeRevealLocked = false;
				});
			return;
		} catch {
			root.style.removeProperty('--theme-origin-x');
			root.style.removeProperty('--theme-origin-y');
			root.style.removeProperty('--theme-reveal-radius');
		}
	}

	updateTheme();
	scheduleTransitionRestore();
}

function toggleTheme(event: MouseEvent) {
	if (themeRevealLocked) return;
	const nextTheme = theme.value === 'dark' ? 'light' : 'dark';
	applyTheme(nextTheme, { x: event.clientX, y: event.clientY });
	appConfig.value.theme = nextTheme;
	void saveConfig(appConfig.value).then(() => emitConfigChanged());
}

async function toggleMaximize() {
	windowMaximized.value = await mainWindow.isMaximized();
	if (windowMaximized.value) {
		await mainWindow.unmaximize();
	} else {
		await mainWindow.maximize();
	}
	windowMaximized.value = await mainWindow.isMaximized();
}

async function syncWindowMaximized() {
	const [maximized, minimized] = await Promise.all([mainWindow.isMaximized(), mainWindow.isMinimized()]);
	windowMaximized.value = maximized;
	windowMinimized.value = minimized;
}

function onTitlebarDoubleClick(event: MouseEvent) {
	if ((event.target as HTMLElement).closest('button, .header-right')) return;
	void toggleMaximize();
}

async function init() {
	appConfig.value = normalizeConfig(await getConfig());
	savedTrafficMonitorEnabled.value ??= appConfig.value.traffic_monitor_enabled ?? true;
	sidebarWidth.value = appConfig.value.sidebar_width ?? 350;
	widgetVisible.value = appConfig.value.widget_visible ?? true;
	try {
		autostart.value = await getAutostart();
	} catch {
		autostart.value = appConfig.value.autostart ?? true;
	}
	applyTheme(appConfig.value.theme === 'light' ? 'light' : 'dark');
	admin.value = await checkAdmin();
	await refreshAdapterList(false);
	if (!currentName.value) {
		currentName.value =
			adapters.value.find((a) => a.name === appConfig.value.default_adapter)?.name ??
			adapters.value[0]?.name ?? null;
	}
}

const registerListener = useScopedListeners();
let windowStateSyncTimer: ReturnType<typeof setTimeout> | null = null;

async function refreshAdapterList(force = true) {
	try {
		await refreshAdapters(force);
	} catch (error) {
		ElMessage.error(String(error));
	}
}

function onPageVisibilityChanged() {
	pageVisible.value = !document.hidden;
	if (pageVisible.value) void syncWindowMaximized().catch(() => undefined);
}

async function minimizeMain() {
	windowMinimized.value = true;
	try {
		await mainWindow.minimize();
	} catch (error) {
		windowMinimized.value = false;
		ElMessage.error(String(error));
	}
}

onMounted(async () => {
	reducedMotion.addEventListener('change', syncReducedMotion);
	syncReducedMotion();
	document.addEventListener('visibilitychange', onPageVisibilityChanged);
	document.addEventListener('pointerdown', onDocPointerDown);
	document.addEventListener('keydown', onDocKeydown);
	window.addEventListener('resize', updateSettingsPosition);
	await Promise.all([
		registerListener(onAdaptersChanged(applyAdapterSnapshot)),
		registerListener(onMainVisibilityChanged((visible) => {
			windowShown.value = visible;
			if (visible) windowMinimized.value = false;
		})),
		registerListener(onTrafficMonitorChanged((enabled) => {
			const previous = savedTrafficMonitorEnabled.value ?? true;
			savedTrafficMonitorEnabled.value = enabled;
			if (!settingsVisible.value || trafficMonitorEnabled.value === previous) {
				trafficMonitorEnabled.value = enabled;
			}
		})),
		registerListener(onWidgetAdapterChanged((name) => {
			appConfig.value.default_adapter = name;
			appConfig.value.widget_adapter = name;
		})),
		registerListener(onConfigChanged(() => {
			void getConfig()
				.then((cfg) => {
					appConfig.value.theme = cfg.theme;
						appConfig.value.interface_animations_enabled = cfg.interface_animations_enabled;
					applyTheme(cfg.theme === 'light' ? 'light' : 'dark');
				})
				.catch(() => undefined);
		})),
		registerListener(mainWindow.onResized(() => {
			if (windowStateSyncTimer) clearTimeout(windowStateSyncTimer);
			windowStateSyncTimer = setTimeout(() => {
				void syncWindowMaximized().catch(() => undefined);
				windowStateSyncTimer = null;
			}, 100);
		})),
		registerListener(mainWindow.onFocusChanged(({ payload: focused }) => {
			if (focused) windowMinimized.value = false;
		})),
	]);
	await init();
	await syncWindowMaximized();
	// 先处理权限询问（内部已吞掉取消/异常），结束后再静默检查更新，避免弹窗叠加
	await promptAdminIfNeeded();
	void silentCheckUpdate();
});

const isResizingSidebar = ref(false);
let resizeStartX = 0;
let resizeStartWidth = 0;
let resizeRafId: number | null = null;
let pendingWidth: number | null = null;

function getEffectiveMaxWidth(): number {
	const containerWidth = bodyRef.value?.clientWidth ?? window.innerWidth;
	return Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, containerWidth - MIN_MAIN_WIDTH));
}

function clampSidebarWidth(target: number): number {
	return Math.round(Math.min(getEffectiveMaxWidth(), Math.max(MIN_WIDTH, target)));
}

function commitSidebarWidth() {
	resizeRafId = null;
	if (pendingWidth === null) return;
	sidebarWidth.value = pendingWidth;
	pendingWidth = null;
}

function onSidebarPointerMove(e: PointerEvent) {
	if (!isResizingSidebar.value) return;
	const deltaX = e.clientX - resizeStartX;
	pendingWidth = clampSidebarWidth(resizeStartWidth + deltaX);
	if (resizeRafId === null) {
		resizeRafId = requestAnimationFrame(commitSidebarWidth);
	}
}

function cleanupSidebarResizeListeners() {
	window.removeEventListener('pointermove', onSidebarPointerMove);
	window.removeEventListener('pointerup', stopSidebarResize);
	window.removeEventListener('pointercancel', stopSidebarResize);
	document.body.classList.remove('is-resizing-sidebar');
}

function stopSidebarResize() {
	if (!isResizingSidebar.value) return;
	isResizingSidebar.value = false;
	cleanupSidebarResizeListeners();
	if (resizeRafId !== null) {
		cancelAnimationFrame(resizeRafId);
		resizeRafId = null;
	}
	if (pendingWidth !== null) {
		sidebarWidth.value = pendingWidth;
		pendingWidth = null;
	}
	if (sidebarWidth.value !== resizeStartWidth) {
		appConfig.value.sidebar_width = sidebarWidth.value;
		void saveConfig(appConfig.value);
	}
}

function startSidebarResize(e: PointerEvent) {
	if (e.pointerType === 'mouse' && e.button !== 0) return;
	e.preventDefault();
	isResizingSidebar.value = true;
	resizeStartX = e.clientX;
	resizeStartWidth = sidebarWidth.value;
	document.body.classList.add('is-resizing-sidebar');
	window.addEventListener('pointermove', onSidebarPointerMove);
	window.addEventListener('pointerup', stopSidebarResize);
	window.addEventListener('pointercancel', stopSidebarResize);
}

function resetSidebarWidth() {
	const next = clampSidebarWidth(DEFAULT_SIDEBAR_WIDTH);
	if (sidebarWidth.value === next) return;
	sidebarWidth.value = next;
	appConfig.value.sidebar_width = next;
	void saveConfig(appConfig.value);
}

onUnmounted(() => {
	cleanupSidebarResizeListeners();
	if (resizeRafId !== null) {
		cancelAnimationFrame(resizeRafId);
		resizeRafId = null;
	}
	document.removeEventListener('pointerdown', onDocPointerDown);
	document.removeEventListener('keydown', onDocKeydown);
	reducedMotion.removeEventListener('change', syncReducedMotion);
	document.removeEventListener('visibilitychange', onPageVisibilityChanged);
	window.removeEventListener('resize', updateSettingsPosition);
	if (windowStateSyncTimer) clearTimeout(windowStateSyncTimer);
});

async function openSettings() {
	appConfig.value.widget_visible = (await getConfig()).widget_visible;
	defaultAdapter.value = appConfig.value.default_adapter ?? '';
	closeAction.value =
		appConfig.value.close_action === 'exit' ? 'exit' : 'tray';
	widgetVisible.value = appConfig.value.widget_visible ?? true;
	trafficMonitorEnabled.value = savedTrafficMonitorEnabled.value ?? true;
	interfaceAnimationsEnabled.value = appConfig.value.interface_animations_enabled ?? false;
	try {
		autostart.value = await getAutostart();
	} catch {
		autostart.value = appConfig.value.autostart ?? true;
	}
	settingsVisible.value = true;
	await nextTick();
	updateSettingsPosition();
}

function updateSettingsPosition() {
	if (!settingsVisible.value) return;
	const anchor = document.querySelector<HTMLElement>('.settings-trigger');
	if (!anchor) return;
	const rect = anchor.getBoundingClientRect();
	const dialogWidth = Math.min(440, window.innerWidth - 24);
	const maxRight = Math.max(12, window.innerWidth - dialogWidth - 12);
	const anchorRight = Math.max(12, window.innerWidth - rect.right);
	const right = Math.min(anchorRight, maxRight);
	const top = Math.max(
		8,
		Math.min(rect.bottom + 6, window.innerHeight - 320),
	);
	settingsPosition.value = {
		top: `${top}px`,
		right: `${right}px`,
		width: `${dialogWidth}px`,
		maxHeight: `${window.innerHeight - top - 12}px`,
	};
}

async function saveDefaultAdapter() {
	if (settingsSaving.value) return;
	settingsSaving.value = true;
	const showDesktopWidget = widgetVisible.value;
	const trafficChange = trafficMonitorEnabled.value === (savedTrafficMonitorEnabled.value ?? true)
		? undefined : trafficMonitorEnabled.value;
	const animationChange = interfaceAnimationsEnabled.value === (appConfig.value.interface_animations_enabled ?? false)
		? undefined : interfaceAnimationsEnabled.value;
	const changes = {
		default_adapter: defaultAdapter.value || null,
		close_action: closeAction.value,
		autostart: autostart.value,
	};
	try {
		await saveConfig({ ...appConfig.value, ...changes }, trafficChange, animationChange);
		if (animationChange !== undefined) appConfig.value.interface_animations_enabled = animationChange;
		Object.assign(appConfig.value, changes);
		emitConfigChanged();
		if (showDesktopWidget) await showWidget();
		else await hideWidget();
		appConfig.value.widget_visible = showDesktopWidget;
		await setAutostart(changes.autostart);
		ElMessage.success('设置已保存');
		closeSettings();
	} catch (error) {
		ElMessage.error(String(error));
	} finally {
		settingsSaving.value = false;
	}
}

/// 启动时若非管理员，询问是否以管理员身份重启；提权拉起的实例不再重复弹
async function promptAdminIfNeeded() {
	let need = false;
	try {
		need = await shouldPromptAdmin();
	} catch {
		return;
	}
	if (!need) return;
	try {
		await ElMessageBox.confirm(
			'当前为标准权限，修改网卡 IP/DNS、启用或禁用网卡等操作需要管理员权限。是否以管理员身份重启？',
			'权限提示',
			{
				confirmButtonText: '以管理员重启',
				cancelButtonText: '暂不',
				type: 'warning',
				distinguishCancelAndClose: true,
			}
		);
		await restartAsAdmin();
	} catch {
		// 用户选择“暂不”或关闭弹窗：记录偏好，后续启动不再自动询问，可在设置页手动启用
		appConfig.value.admin_prompt_dismissed = true;
		void saveConfig(appConfig.value);
	}
}

/// 设置页：以管理员身份重启（成功后当前进程由后端退出；UAC 取消则留在标准权限）
async function onRestartAsAdmin() {
	try {
		await restartAsAdmin();
	} catch (e) {
		ElMessage.error(typeof e === 'string' ? e : '提权重启失败');
	}
}

/// 启动时静默检查更新：有新版才弹窗，失败（断网 / 限流 / 异常）静默忽略不打扰
async function silentCheckUpdate() {
	try {
		const info = await checkUpdate();
		updateAvailable.value = info.hasUpdate && !!info.assetUrl;
		if (updateAvailable.value) {
			updateInfo.value = info;
			// 已选择“不再提示”时不自动弹窗，仅保留设置齿轮红点；手动检查仍可打开
			if (!appConfig.value.update_snoozed) updateVisible.value = true;
		}
	} catch {
		// 静默忽略
	}
}

/// 设置页手动检查更新：失败 / 已是最新 / 无匹配资产均给出明确提示
async function manualCheckUpdate() {
	if (checkingUpdate.value) return;
	checkingUpdate.value = true;
	try {
		const info = await checkUpdate();
		if (!info.hasUpdate) {
			updateAvailable.value = false;
			ElMessage.success('已是最新版本');
			return;
		}
		if (!info.assetUrl) {
			updateAvailable.value = false;
			ElMessage.warning(info.message ?? '暂未匹配到更新包');
			return;
		}
		updateAvailable.value = true;
		updateInfo.value = info;
		updateVisible.value = true;
	} catch (e) {
		ElMessage.error(typeof e === 'string' ? e : '检查更新失败，请稍后重试');
	} finally {
		checkingUpdate.value = false;
	}
}

/// 已有更新时，从设置页打开更新弹窗进入下载流程
function openUpdateDialog() {
	updateVisible.value = true;
}

/// 记录“不再自动提示更新”偏好并持久化；取消勾选后恢复启动自动弹窗
function onUpdateSnoozed(snoozed: boolean) {
	appConfig.value.update_snoozed = snoozed;
	void saveConfig(appConfig.value);
}
</script>

<template>
	<el-config-provider :locale="zhCn">
	<div class="app-shell" @contextmenu="onContextMenu">
		<teleport to="body">
			<div
				v-if="devMenuVisible"
				class="dev-context-menu"
				:style="{ left: devMenuPos.x + 'px', top: devMenuPos.y + 'px' }"
				@contextmenu.stop.prevent>
				<div class="dev-menu-item" @click="handleOpenDevTools">
					检查元素
				</div>
			</div>
		</teleport>
		<header
			class="app-header"
			data-tauri-drag-region
			@dblclick="onTitlebarDoubleClick">
			<div class="brand" data-tauri-drag-region>
				<img class="brand-logo" :src="appIcon" alt="IPSwitcher" />
				<div class="brand-text">
					<div class="brand-title">IPSwitcher</div>
					<div class="brand-sub-row">
						<span class="brand-separator" aria-hidden="true">·</span>
						<span class="muted">网卡 IP 快速切换工具</span>
						<span class="brand-version">v{{ appVersion }}</span>
						<el-tag
							class="header-admin-tag"
							:type="admin ? 'success' : 'warning'"
							size="small">
							{{ admin ? '管理员权限' : '标准权限' }}
						</el-tag>
					</div>
				</div>
			</div>
			<div class="header-right">
				<el-tooltip
					:visible="supportPopoverVisible"
					placement="bottom-end"
					:show-after="120"
					:hide-after="120"
					:enterable="true"
					:show-arrow="false"
					:teleported="true"
					popper-class="support-donation-popover"
					@update:visible="onSupportVisibilityChange">
					<template #content>
						<div class="support-donation-content" role="dialog" aria-label="支持作者">
							<div class="support-donation-heading">
								<div>
									<strong>☕ 请作者喝杯咖啡</strong>
									<span>感谢支持 IPSwitcher 的开发与维护</span>
								</div>
								<button type="button" aria-label="关闭收款码" @click.stop="closeSupportPopover">×</button>
							</div>
							<div class="support-donation-options">
								<div class="support-donation-option">
									<img :src="wechatDonationQr" alt="微信收款码" />
									<strong>微信</strong>
								</div>
								<div class="support-donation-option">
									<img :src="alipayDonationQr" alt="支付宝收款码" />
									<strong>支付宝</strong>
								</div>
							</div>
						</div>
					</template>
					<el-button
						class="titlebar-action-button settings-support-trigger support-cat-trigger"
						text
						aria-haspopup="dialog"
						:aria-expanded="supportPopoverVisible"
						aria-label="支持作者"
						@click.stop="toggleSupportPopover">
						<img class="support-cat-icon" :src="animationsActive ? catAnimation : supportCat" alt="" aria-hidden="true" />
					</el-button>
				</el-tooltip>
				<el-tooltip
					:content="theme === 'dark' ? '切换到浅色主题' : '切换到深色主题'"
					placement="bottom"
					popper-class="app-tip">
					<el-button
						class="titlebar-action-button theme-toggle-button"
						:icon="theme === 'dark' ? Sunny : Moon"
						@click="toggleTheme" />
				</el-tooltip>
        <el-tooltip
            content="软件设置"
            placement="bottom"
            popper-class="app-tip">
          <el-badge :is-dot="true" :hidden="!updateAvailable" class="settings-badge">
            <el-button
                class="titlebar-action-button settings-trigger"
                :icon="Setting"
                @click="openSettings" />
          </el-badge>
        </el-tooltip>
				<div class="window-controls">
					<el-tooltip content="最小化" placement="bottom" popper-class="app-tip">
						<button
							class="window-control"
							aria-label="最小化"
							@click="minimizeMain">
							<el-icon><Minus /></el-icon>
						</button>
					</el-tooltip>
					<el-tooltip
						:content="windowMaximized ? '还原' : '最大化'"
						placement="bottom"
						popper-class="app-tip">
						<button
							class="window-control"
							:aria-label="windowMaximized ? '还原' : '最大化'"
							@click="toggleMaximize">
							<el-icon>
								<component :is="windowMaximized ? CopyDocument : FullScreen" />
							</el-icon>
						</button>
					</el-tooltip>
					<el-tooltip content="关闭" placement="bottom" popper-class="app-tip">
						<button
							class="window-control close-control"
							aria-label="关闭"
							@click="mainWindow.close()">
							<el-icon><Close /></el-icon>
						</button>
					</el-tooltip>
				</div>
			</div>
		</header>

		<div class="app-body" ref="bodyRef">
			<aside
				class="sidebar"
				:class="{ 'is-resizing': isResizingSidebar }"
				:style="{ width: sidebarWidth + 'px' }">
				<AdapterList class="sidebar-adapter-list" @refresh="refreshAdapterList()" />
				<TrafficMonitor v-if="savedTrafficMonitorEnabled" :active="monitoringActive" :animate="animationsActive" />
				<div
					class="sidebar-edge-handle"
					role="separator"
					aria-orientation="vertical"
					title="拖动调整宽度，双击恢复默认"
					@pointerdown="startSidebarResize"
					@dblclick.stop="resetSidebarWidth" />
			</aside>
			<section class="main">
				<el-tabs v-model="activeTab" class="main-tabs">
					<el-tab-pane label="IP 配置" name="ip">
						<AdapterDetail />
					</el-tab-pane>
					<el-tab-pane label="主机扫描" name="scan" lazy>
						<NetworkScan :active="activeTab === 'scan' && monitoringActive" />
					</el-tab-pane>
					<el-tab-pane label="网络诊断" name="diag" lazy>
						<Diagnostics />
					</el-tab-pane>
					<el-tab-pane label="常用 DNS" name="dns" lazy>
						<CommonDns />
					</el-tab-pane>
				</el-tabs>
			</section>
		</div>

		<el-dialog
			v-model="settingsVisible"
			width="440px"
			:style="settingsPosition"
			class="settings-dialog"
			modal-class="settings-overlay"
			:show-close="false"
			destroy-on-close>
			<template #header>
				<div class="settings-header">
					<div class="settings-header-mark"><el-icon><Setting /></el-icon></div>
					<div class="settings-header-copy">
						<div class="settings-title">软件设置</div>
					</div>
					<el-button
						class="settings-close"
						:icon="Close"
						circle
						aria-label="关闭设置"
						@click="closeSettings" />
				</div>
			</template>
			<div class="settings-content">
				<section class="settings-section">
					<div class="settings-section-heading">
						<span class="settings-section-title">默认网卡</span>
					</div>
					<el-select
						v-model="defaultAdapter"
						placeholder="请选择网卡"
						clearable
						:fit-input-width="true"
						popper-class="settings-select-popper"
						class="settings-default-select">
						<el-option
							v-for="a in adapters"
							:key="a.name"
							:label="a.name"
							:value="a.name">
							<div class="settings-adapter-option">
								<span class="settings-adapter-option-name">{{ a.name }}</span>
								<span class="settings-adapter-option-description">{{ a.description }}</span>
							</div>
						</el-option>
					</el-select>
				</section>

				<section class="settings-section">
					<div class="settings-section-heading">
						<span class="settings-section-title">常规</span>
					</div>
					<div class="settings-toggle-list">
						<div class="settings-row settings-toggle-row">
							<span class="settings-row-icon"><el-icon><Monitor /></el-icon></span>
							<span class="settings-row-text">桌面挂件</span>
							<el-switch v-model="widgetVisible" size="small" class="settings-row-control" />
						</div>
						<div class="settings-row settings-toggle-row">
							<span class="settings-row-icon"><el-icon><Timer /></el-icon></span>
							<span class="settings-row-text">开机自启</span>
							<el-switch v-model="autostart" size="small" class="settings-row-control" />
						</div>
						<div class="settings-row settings-toggle-row">
							<span class="settings-row-icon"><el-icon><DataLine /></el-icon></span>
							<span class="settings-row-text">流量监控</span>
							<el-switch v-model="trafficMonitorEnabled" size="small" aria-label="流量监控" class="settings-row-control" />
						</div>
						<div class="settings-row settings-animation-row">
							<div>
								<span class="settings-row-text">界面动画</span>
								<div class="settings-animation-description">
									开启后显示标题栏猫咪、仪表和流量曲线动效。
								</div>
							</div>
							<el-switch v-model="interfaceAnimationsEnabled" size="small" aria-label="界面动画" />
						</div>
					</div>
					<div class="settings-row">
						<span class="settings-row-label">关闭按钮</span>
						<el-radio-group v-model="closeAction" class="settings-close-radios">
							<el-radio value="tray">最小化到托盘</el-radio>
							<el-radio value="exit">退出软件</el-radio>
						</el-radio-group>
					</div>
				</section>

				<section class="settings-section">
					<div class="settings-section-heading">
						<span class="settings-section-title">权限</span>
					</div>
					<div class="settings-permission-list">
						<div class="settings-row settings-permission-row">
							<div class="settings-permission-mark" :class="{ enabled: admin }">
								<el-icon><Key /></el-icon>
							</div>
							<div class="settings-permission-copy">
								<div class="settings-permission-heading">
									<strong>管理员权限</strong>
								</div>
								<span>修改 IP、DNS 和网卡状态</span>
							</div>
							<el-tag v-if="admin" type="success" effect="dark" round>已启用</el-tag>
							<el-button
								v-else
								class="settings-secondary-button"
								:icon="Key"
								@click="onRestartAsAdmin">启用</el-button>
						</div>
					</div>
				</section>
			</div>
			<template #footer>
				<div class="settings-footer-row">
					<div class="settings-update-group">
						<el-button
							class="settings-update-button"
							:icon="Refresh"
							:loading="checkingUpdate"
							@click="manualCheckUpdate">检查更新</el-button>
						<el-button
							v-if="updateAvailable"
							class="settings-update-button has-update"
							:icon="Download"
							@click="openUpdateDialog">
							下载 {{ displayVersion(updateInfo?.latestVersion) }}
						</el-button>
					</div>
					<div class="settings-footer-actions">
						<el-button class="settings-cancel-button" @click="closeSettings">取消</el-button>
						<el-button type="primary" class="settings-save-button" :loading="settingsSaving" @click="saveDefaultAdapter">保存设置</el-button>
					</div>
				</div>
			</template>
		</el-dialog>

		<UpdateDialog
			v-if="updateVisible"
			v-model:visible="updateVisible"
			:info="updateInfo"
			:snoozed="!!appConfig.update_snoozed"
			@update:snoozed="onUpdateSnoozed"
		/>
	</div>
	</el-config-provider>
</template>

<style scoped>
.app-shell {
	--window-frame-width: 1px;
	height: 100%;
	display: flex;
	flex-direction: column;
	background: var(--app-bg);
	border: var(--window-frame-width) solid var(--panel-border);
}
.app-header {
	height: 40px;
	flex: none;
	display: flex;
	align-items: center;
	justify-content: space-between;
	padding: 0 0 0 12px;
	border-bottom: 1px solid var(--panel-border);
}
.brand {
	display: flex;
	align-items: center;
	gap: 8px;
}
.brand-logo {
	width: 18px;
	height: 18px;
	flex: none;
	object-fit: contain;
}
.brand-text {
	min-width: 0;
	display: flex;
	align-items: center;
	gap: 6px;
}
.brand-title {
	font-weight: 600;
	font-size: 13px;
	line-height: 1.2;
	white-space: nowrap;
}
.brand-sub-row {
	display: flex;
	align-items: center;
	gap: 6px;
	font-size: 10px;
	white-space: nowrap;
}
.brand-separator {
	color: var(--text-secondary);
	opacity: 0.72;
}
.brand-version {
	font-size: 10px;
	line-height: 1.4;
	color: var(--text-secondary);
	background: var(--accent-soft);
	border-radius: var(--radius-sm);
	padding: 2px 8px;
}
/* 齿轮更新红点：缩小并贴合图标右上角齿尖，橙红色 */
.settings-badge :deep(.el-badge__content.is-fixed.is-dot) {
	width: 6px;
	height: 6px;
	border: none;
	background: var(--update-accent);
	box-shadow: 0 0 0 1px var(--panel-border);
	top: 13px;
	right: 13px;
	transform: translate(50%, -50%);
}
.header-right {
	height: 100%;
	display: flex;
	align-items: center;
	gap: 1px;
	-webkit-app-region: no-drag;
}
.header-right :deep(*) {
	-webkit-app-region: no-drag;
}
.brand-sub-row :deep(.header-admin-tag.el-tag) {
	height: 20px;
	padding: 0 6px;
	border-radius: 6px;
	font-size: 10px;
	line-height: 18px;
}
.header-right :deep(.titlebar-action-button.el-button) {
	width: 40px;
	height: 40px;
	flex: none;
	margin: 0;
	padding: 0;
	border: 0 !important;
	border-radius: 0;
	background: transparent !important;
	box-shadow: none !important;
	color: var(--text-secondary);
}
.header-right :deep(.titlebar-action-button.el-button:hover) {
	border: 0 !important;
	background: color-mix(in srgb, var(--text-primary) 9%, transparent) !important;
	color: var(--text-primary);
}
.header-right :deep(.support-cat-trigger.el-button) {
	margin-right: 12px;
}
.header-right :deep(.support-cat-trigger.el-button:hover) {
	background: transparent !important;
}
.settings-animation-row {
	justify-content: space-between;
	gap: 12px;
}
.settings-animation-description {
	margin-top: 3px;
	color: var(--text-secondary);
	font-size: 11px;
}
.support-cat-icon {
	display: block;
	height: 22px;
	width: auto;
	object-fit: contain;
}
.window-controls {
	height: 100%;
	display: flex;
	align-items: stretch;
	margin-left: -1px;
}
.window-control {
	width: 44px;
	height: 40px;
	display: grid;
	place-items: center;
	padding: 0;
	border: 0;
	background: transparent;
	color: var(--text-secondary);
	cursor: pointer;
}
.window-control .el-icon {
	font-size: 14px;
}
.window-control:hover {
	background: color-mix(in srgb, var(--text-primary) 9%, transparent);
	color: var(--text-primary);
}
.window-control.close-control {
	width: calc(48px + var(--window-frame-width));
	height: calc(40px + var(--window-frame-width));
	margin-top: calc(-1 * var(--window-frame-width));
	margin-right: calc(-1 * var(--window-frame-width));
	padding-top: var(--window-frame-width);
	padding-right: var(--window-frame-width);
}
.window-control.close-control:hover {
	background: #c42b1c;
	color: #fff;
}
.app-body {
	flex: 1;
	display: flex;
	gap: 10px;
	padding: 10px 10px 20px;
	min-height: 0;
}
.sidebar {
	position: relative;
	flex-shrink: 0;
	min-width: 0;
	display: flex;
	flex-direction: column;
	gap: 10px;
	overflow: visible;
	width: 100%;
}
.sidebar-adapter-list {
	flex: 1;
	min-height: 0;
	height: auto;
	width: 100%;
}
.sidebar-edge-handle {
	position: absolute;
	top: 0;
	right: -7px;
	width: 8px;
	height: 100%;
	cursor: ew-resize;
	touch-action: none;
	z-index: 5;
}
.main {
	flex: 1;
	min-width: 0;
	display: flex;
	flex-direction: column;
}
.main-tabs {
	flex: 1;
	display: flex;
	flex-direction: column;
	min-height: 0;
}
.main-tabs :deep(.el-tabs__header) {
	margin: 0 0 10px;
	border-bottom: 1px solid var(--panel-border);
}
.main-tabs :deep(.el-tabs__nav-wrap)::after {
	background: transparent;
}
.main-tabs :deep(.el-tabs__item) {
	color: var(--text-secondary);
	font-size: 14px;
	height: 38px;
	line-height: 38px;
}
.main-tabs :deep(.el-tabs__item:hover) {
	color: var(--accent);
}
.main-tabs :deep(.el-tabs__item.is-active) {
	color: var(--accent);
	font-weight: 600;
}
.main-tabs :deep(.el-tabs__active-bar) {
	background: var(--accent);
	height: 2px;
	border-radius: 2px;
}
.main-tabs :deep(.el-tabs__content),
.main-tabs :deep(.el-tab-pane) {
	flex: 1;
	height: 100%;
	min-height: 0;
}

.el-button+.el-button {
    margin-left: 0px;
}
</style>
