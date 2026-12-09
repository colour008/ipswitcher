<script setup lang="ts">
import { computed, onUnmounted, ref, shallowReactive, shallowRef, watch } from 'vue';
import { currentName, adapters } from '@/composables/useStore';
import { getAdapterTraffic, getSocketCounts } from '@/api/ipc';
import type { AdapterInfo, AdapterTrafficCounters, SocketCounts } from '@/types';
import { Bottom, Connection, RefreshRight, Share, Top } from '@element-plus/icons-vue';
import CompactTooltip from './CompactTooltip.vue';
import TrafficWave from './TrafficWave.vue';

const props = defineProps<{ active: boolean; animate?: boolean }>();

interface CounterBaseline {
	initial: number;
	retained: number;
}

interface TrafficSession {
	sent: CounterBaseline;
	received: CounterBaseline;
	latest: AdapterTrafficCounters;
	startedAt: number;
}

const sessions = shallowReactive(new Map<string, TrafficSession>());
const uploadRate = ref(0);
const downloadRate = ref(0);
const HISTORY_WINDOW_SECONDS = 60;
const TRAFFIC_SAMPLE_MS = 1000;
const SOCKET_SAMPLE_MS = 2000;
const historyEpoch = ref(0);
const emptyHistory = () => Array<number>(HISTORY_WINDOW_SECONDS + 1).fill(0);
const uploadHistory = shallowRef(emptyHistory());
const downloadHistory = shallowRef(emptyHistory());
const AXIS_INTERVALS = 4;
const axisStep = computed(() => {
	const peak = Math.max(1024, ...uploadHistory.value, ...downloadHistory.value);
	return 2 ** Math.ceil(Math.log2(peak / AXIS_INTERVALS));
});
const axisLabels = computed(() => Array.from({ length: AXIS_INTERVALS + 1 }, (_, index) => ({
	text: formatRate((AXIS_INTERVALS - index) * axisStep.value),
	position: (index * 25) + '%',
})));
const plot = computed(() => {
	const max = axisStep.value * AXIS_INTERVALS;
	return { upload: sparkline(uploadHistory.value, max), download: sparkline(downloadHistory.value, max) };
});
const reading = ref(false);
const unavailable = ref(false);
const clock = ref(Date.now());
const socketCounts = shallowRef<SocketCounts | null>(null);
const countFormat = new Intl.NumberFormat();
const sampleTimeFormat = new Intl.DateTimeFormat(undefined, { timeStyle: 'medium' });
const socketHint = computed(() => {
	const timestamp = socketCounts.value?.sampled_at_ms;
	return '整机 IPv4 和 IPv6' + (timestamp == null ? '' : ` · 采样于 ${sampleTimeFormat.format(timestamp)}`);
});

const adapter = computed(
	() => adapters.value.find((item) => item.name === currentName.value) ?? null,
);
const adapterLabel = computed(() => [adapter.value?.name, adapter.value?.description].filter(Boolean).join(' · '));
const adapterKey = computed(() => adapter.value ? trafficKey(adapter.value) : null);
const session = computed(() =>
	adapterKey.value ? sessions.get(adapterKey.value) ?? null : null,
);
const monitoring = computed(() => Boolean(adapter.value
	? session.value && !unavailable.value
	: socketCounts.value?.tcp_established != null || socketCounts.value?.udp_endpoints != null));
const uploadedText = computed(() => {
	const current = session.value;
	return formatBytes(current ? counterTotal(current.sent, current.latest.sent_bytes) : 0);
});
const downloadedText = computed(() => {
	const current = session.value;
	return formatBytes(current ? counterTotal(current.received, current.latest.received_bytes) : 0);
});
const metricSeries = computed(() => [
	{ label: '上传', icon: Top, rate: uploadRate.value, total: uploadedText.value },
	{ label: '下载', icon: Bottom, rate: downloadRate.value, total: downloadedText.value, download: true },
]);
const monitoredFor = computed(() =>
	session.value?.startedAt
		? formatDuration(Math.floor((clock.value - session.value.startedAt) / 1000))
		: '00:00',
);
const monitorLabel = computed(() => {
	if (!props.active) return '已暂停';
	if (monitoring.value) return session.value ? `监控时长 ${monitoredFor.value}` : '监测中';
	if (unavailable.value) return '暂不可用';
	return reading.value ? '连接中' : '等待数据';
});

let timer: number | undefined;
let sampling = false;
let sampleGeneration = 0;
let lastRateSample: AdapterTrafficCounters | null = null;
let disposed = false;

function trafficKey(selected: AdapterInfo): string {
	return selected.interface_guid
		? 'guid:' + selected.interface_guid.toLowerCase()
		: 'name:' + selected.name + ':' + (selected.mac ?? selected.if_index ?? '');
}

function sparkline(values: number[], max: number) {
	const points = values.map((value, index) => ({
		x: index * 120 / (HISTORY_WINDOW_SECONDS - 1),
		y: 29.75 - (Math.max(0, value) / max) * 29.25,
	}));
	// 二次曲线只柔化折点，采样点本身仍来自真实速率，不做均值滤波。
	let path = `M${points[0].x.toFixed(2)} ${points[0].y.toFixed(2)}`;
	for (let i = 1; i < points.length - 1; i++) {
		const midX = (points[i].x + points[i + 1].x) / 2;
		const midY = (points[i].y + points[i + 1].y) / 2;
		path += ` Q${points[i].x.toFixed(2)} ${points[i].y.toFixed(2)} ${midX.toFixed(2)} ${midY.toFixed(2)}`;
	}
	const last = points[points.length - 1];
	return path + ` L${last.x.toFixed(2)} ${last.y.toFixed(2)}`;
}

function pushHistory() {
	if (uploadHistory.value.some((rate) => rate !== uploadRate.value)) {
		uploadHistory.value = [...uploadHistory.value.slice(1), uploadRate.value];
	}
	if (downloadHistory.value.some((rate) => rate !== downloadRate.value)) {
		downloadHistory.value = [...downloadHistory.value.slice(1), downloadRate.value];
	}
}

function resetHistory() {
	uploadRate.value = 0;
	downloadRate.value = 0;
	historyEpoch.value++;
	uploadHistory.value = emptyHistory();
	downloadHistory.value = emptyHistory();
}

function newSession(counters: AdapterTrafficCounters, startedAt = counters.sampled_at): TrafficSession {
	return {
		sent: { initial: counters.sent_bytes, retained: 0 },
		received: { initial: counters.received_bytes, retained: 0 },
		latest: counters,
		startedAt,
	};
}

function counterTotal(baseline: CounterBaseline, latest: number): number {
	return baseline.retained + (latest - baseline.initial);
}

function updateBaseline(baseline: CounterBaseline, previous: number, latest: number): CounterBaseline {
	// 网卡或驱动重置计数时，保留已观察到的累计，从新计数继续。
	return latest < previous ? { initial: latest, retained: counterTotal(baseline, previous) } : baseline;
}

async function sample() {
	const selected = adapter.value;
	const key = adapterKey.value;
	if (!selected || !key || sampling || !props.active || disposed) return;
	const { name, if_index } = selected;
	const generation = sampleGeneration;
	clock.value = Date.now();
	sampling = true;
	if (!session.value) reading.value = true;
	try {
		const counters = await getAdapterTraffic(name, if_index);
		if (generation !== sampleGeneration || !props.active || adapterKey.value !== key) return;

		const current = sessions.get(key);
		const previous = current?.latest;
		if (!current || !previous) {
			sessions.set(key, newSession(counters));
		} else if (previous.sampled_at !== counters.sampled_at) {
			sessions.set(key, {
				sent: updateBaseline(current.sent, previous.sent_bytes, counters.sent_bytes),
				received: updateBaseline(current.received, previous.received_bytes, counters.received_bytes),
				latest: counters,
				startedAt: current.startedAt,
			});
		}
		unavailable.value = false;

		const rateBaseline = lastRateSample;
		if (rateBaseline?.sampled_at === counters.sampled_at) return;
		lastRateSample = counters;
		if (!rateBaseline) return;

		const elapsed = (counters.sampled_at - rateBaseline.sampled_at) / 1000;
		if (elapsed <= 0 || elapsed > 3) {
			resetHistory();
			return;
		}
		uploadRate.value = Math.max(0, counters.sent_bytes - rateBaseline.sent_bytes) / elapsed;
		downloadRate.value = Math.max(0, counters.received_bytes - rateBaseline.received_bytes) / elapsed;
		pushHistory();
	} catch {
		if (generation === sampleGeneration && props.active && adapterKey.value === key) {
			unavailable.value = true;
			lastRateSample = null;
			uploadRate.value = 0;
			downloadRate.value = 0;
			pushHistory();
		}
	} finally {
		reading.value = false;
		sampling = false;
		// 恢复窗口或切换网卡时，等旧请求结束就读取当前网卡。
		if (generation !== sampleGeneration) void sample();
	}
}

function resetSession() {
	const key = adapterKey.value;
	const current = session.value;
	if (!key || !current) return;
	const now = Date.now();
	sessions.set(key, newSession(current.latest, now));
	clock.value = now;
}

function formatRate(value: number): string {
	if (!Number.isFinite(value) || value < 1024) return `${Math.max(0, value).toFixed(0)} B/s`;
	const units = ['KB/s', 'MB/s', 'GB/s', 'TB/s'];
	let amount = value / 1024;
	let unit = 0;
	while (amount >= 1024 && unit < units.length - 1) {
		amount /= 1024;
		unit++;
	}
	return `${amount.toFixed(amount >= 100 ? 0 : 1)} ${units[unit]}`;
}

function formatBytes(value: number): string {
	if (!Number.isFinite(value) || value < 1024) return `${Math.max(0, value).toFixed(0)} B`;
	const units = ['KB', 'MB', 'GB', 'TB', 'PB'];
	let amount = value / 1024;
	let unit = 0;
	while (amount >= 1024 && unit < units.length - 1) {
		amount /= 1024;
		unit++;
	}
	return `${amount.toFixed(amount >= 100 ? 0 : 1)} ${units[unit]}`;
}

function formatDuration(totalSeconds: number): string {
	const safe = Math.max(0, totalSeconds);
	const hours = Math.floor(safe / 3600);
	const minutes = Math.floor((safe % 3600) / 60);
	const seconds = safe % 60;
	return hours > 0
		? `${String(hours).padStart(2, '0')}:${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`
		: `${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`;
}

watch(adapters, (available) => {
	const keys = new Set(available.map(trafficKey));
	for (const key of sessions.keys()) {
		if (!keys.has(key)) sessions.delete(key);
	}
});

watch(() => props.active, (active, _, onCleanup) => {
	if (!active) return;
	let pending = false;
	let cancelled = false;
	async function refreshSockets() {
		if (pending) return;
		pending = true;
		try {
			const counts = await getSocketCounts();
			if (!cancelled) socketCounts.value = counts;
		} catch {
			if (!cancelled) socketCounts.value = null;
		} finally {
			pending = false;
		}
	}
	void refreshSockets();
	const interval = window.setInterval(refreshSockets, SOCKET_SAMPLE_MS);
	onCleanup(() => {
		cancelled = true;
		window.clearInterval(interval);
	});
}, { immediate: true });

watch([() => props.active, adapterKey, () => adapter.value?.name, () => adapter.value?.if_index], ([active, key]) => {
	sampleGeneration++;
	lastRateSample = null;
	window.clearInterval(timer);
	timer = undefined;
	if (active) {
		resetHistory();
		unavailable.value = false;
	}
	if (active && key) {
		void sample();
		timer = window.setInterval(() => void sample(), TRAFFIC_SAMPLE_MS);
	}
}, { immediate: true });

onUnmounted(() => {
	disposed = true;
	sampleGeneration++;
	window.clearInterval(timer);
});
</script>

<template>
	<section class="traffic-card panel">
		<div class="traffic-header">
			<span class="traffic-title">网络监控</span>
			<span class="monitor-state" :class="{ unavailable: active && unavailable, 'is-live': active && monitoring }">
				<i aria-hidden="true"></i>{{ monitorLabel }}
			</span>
		</div>
		<CompactTooltip v-if="adapter" :text="adapterLabel">
			<div class="traffic-adapter" tabindex="0">{{ adapterLabel }}</div>
		</CompactTooltip>
		<div v-else class="traffic-adapter muted">请选择网卡以查看流量</div>

		<dl class="traffic-series" aria-label="当前网卡流量">
			<div v-for="metric in metricSeries" :key="metric.label" class="metric-summary" :class="{ 'is-download': metric.download }">
				<dt class="metric-label"><el-icon aria-hidden="true"><component :is="metric.icon" /></el-icon>{{ metric.label }}</dt>
				<dd class="metric-value">{{ !session || unavailable ? '—' : formatRate(metric.rate) }}</dd>
				<dt class="metric-total-label">累计</dt>
				<dd class="metric-total">{{ session ? metric.total : '—' }}</dd>
			</div>
		</dl>

		<figure class="traffic-plot">
			<figcaption class="traffic-plot-caption">最近 {{ HISTORY_WINDOW_SECONDS }} 秒</figcaption>
			<div class="traffic-chart">
				<div class="traffic-axis" aria-hidden="true">
					<span v-for="tick in axisLabels" :key="tick.position" :style="{ top: tick.position }">{{ tick.text }}</span>
				</div>
				<TrafficWave
					:plot="plot"
					:visible-samples="HISTORY_WINDOW_SECONDS"
					:sample-ms="TRAFFIC_SAMPLE_MS"
					:epoch="historyEpoch"
					:animate="active && animate"
				/>
			</div>
		</figure>

		<div class="traffic-footnote">
			<CompactTooltip :text="socketHint">
				<dl class="socket-counts" aria-label="整机网络统计" tabindex="0">
					<div class="socket-count">
						<dt><el-icon aria-hidden="true"><Connection /></el-icon>TCP 已建立</dt>
						<dd>{{ socketCounts?.tcp_established == null ? '—' : countFormat.format(socketCounts.tcp_established) }}</dd>
					</div>
					<div class="socket-count socket-count--udp">
						<dt><el-icon aria-hidden="true"><Share /></el-icon>UDP 端点</dt>
						<dd>{{ socketCounts?.udp_endpoints == null ? '—' : countFormat.format(socketCounts.udp_endpoints) }}</dd>
					</div>
				</dl>
			</CompactTooltip>
			<CompactTooltip text="重置本次累计。关闭监控或退出软件后清零。">
				<button type="button" class="reset-button" aria-label="重置本次累计" :disabled="!session" @click="resetSession">
					<el-icon aria-hidden="true"><RefreshRight /></el-icon>
				</button>
			</CompactTooltip>
		</div>
	</section>
</template>

<style scoped>
.traffic-card {
	--traffic-surface: color-mix(in srgb, var(--panel-bg), var(--text-primary) 4%);
	container-type: inline-size;
	flex: none;
	padding: 12px;
	border-radius: var(--radius);
	background: var(--panel-glass);
}
.traffic-header {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 8px;
}
.traffic-title {
	font-size: 13px;
	font-weight: 650;
	letter-spacing: 0.02em;
}
.monitor-state {
	display: inline-flex;
	flex: none;
	align-items: center;
	gap: 5px;
	padding: 2px 7px;
	border-radius: 999px;
	background: var(--traffic-surface);
	color: var(--text-secondary);
	font-size: 10px;
	font-variant-numeric: tabular-nums;
}
.monitor-state i {
	flex: none;
	width: 6px;
	height: 6px;
	border-radius: 50%;
	background: currentColor;
}
.monitor-state.is-live i {
	background: var(--state-live);
}
.monitor-state.is-live {
	background: color-mix(in srgb, var(--state-live) 9%, var(--panel-bg));
}
.monitor-state.unavailable {
	color: var(--danger);
}
.reset-button {
	display: grid;
	place-items: center;
	width: 25px;
	height: 25px;
	margin-inline-start: auto;
	border: 0;
	border-radius: 6px;
	background: transparent;
	color: var(--text-secondary);
	cursor: pointer;
	transition: color 0.15s;
}
.reset-button:hover:not(:disabled) {
	color: var(--accent);
}
.reset-button:focus-visible,
.traffic-adapter:focus-visible,
.socket-counts:focus-visible {
	outline: 2px solid var(--accent);
	outline-offset: 2px;
}
.reset-button:disabled {
	opacity: 0.45;
	cursor: not-allowed;
}
.traffic-adapter {
	margin-top: 5px;
	color: var(--text-secondary);
	font-size: 10px;
	overflow: hidden;
	text-overflow: ellipsis;
	white-space: nowrap;
}
.traffic-series {
	display: grid;
	grid-template-columns: repeat(2, minmax(0, 1fr));
	column-gap: 8px;
	margin: 8px 0 0;
}
.metric-summary {
	--metric-color: var(--accent);
	display: grid;
	grid-template-columns: minmax(0, 1fr) auto;
	gap: 2px 6px;
	min-width: 0;
	padding: 7px 9px;
	border-radius: 6px;
	background: var(--traffic-surface);
}
.metric-summary.is-download {
	--metric-color: var(--success);
}
.socket-counts {
	display: flex;
	flex-wrap: wrap;
	gap: 4px 12px;
	margin: 0;
}
.socket-count {
	--socket-color: var(--accent);
	display: flex;
	align-items: baseline;
	gap: 5px;
	padding-block: 3px;
	color: color-mix(in srgb, var(--socket-color) 75%, var(--text-primary));
}
.socket-count--udp {
	--socket-color: var(--success);
}
.socket-count dt {
	display: inline-flex;
	align-items: center;
	gap: 3px;
	font-size: 10px;
	font-weight: 550;
	white-space: nowrap;
}
.socket-count dd {
	margin: 0;
	font-size: 13px;
	font-weight: 650;
	font-variant-numeric: tabular-nums;
}
.traffic-plot-caption {
	margin-bottom: 7px;
	color: var(--text-secondary);
	font-size: 9px;
}
.traffic-plot {
	margin: 8px 0 0;
	padding: 7px 8px;
	border-radius: 6px;
	background: var(--traffic-surface);
}
.traffic-chart {
	display: grid;
	grid-template-columns: 48px minmax(0, 1fr);
	column-gap: 6px;
}
.traffic-axis {
	position: relative;
	color: var(--text-secondary);
	font-size: 9px;
	font-variant-numeric: tabular-nums;
}
.traffic-axis span {
	position: absolute;
	inset-inline-end: 0;
	transform: translateY(-50%);
	white-space: nowrap;
}
.metric-label {
	grid-area: 1 / 1;
	display: inline-flex;
	align-items: center;
	gap: 4px;
	color: var(--metric-color);
	font-size: 10px;
	font-weight: 600;
	line-height: 1.4;
}
.metric-label :deep(.el-icon) {
	color: var(--metric-color);
	font-size: 11px;
}
.metric-value {
	grid-area: 2 / 1;
	margin: 0;
	color: var(--metric-color);
	font-size: 15px;
	font-weight: 500;
	line-height: 1.25;
	font-variant-numeric: tabular-nums;
}
.metric-total-label {
	grid-area: 1 / 2;
	color: var(--text-secondary);
	font-size: 10px;
	line-height: 1.4;
	text-align: end;
}
.metric-value,
.metric-total {
	align-self: last baseline;
}
.metric-total {
	grid-area: 2 / 2;
	margin: 0;
	color: var(--text-primary);
	font-size: 12px;
	font-weight: 500;
	text-align: end;
	font-variant-numeric: tabular-nums;
	white-space: nowrap;
}
.traffic-footnote {
	display: flex;
	align-items: center;
	justify-content: space-between;
	flex-wrap: wrap;
	gap: 4px 8px;
	margin-top: 7px;
	padding-top: 5px;
	border-top: 1px solid var(--panel-border);
	color: var(--text-secondary);
	font-size: 9px;
}
@container (max-width: 280px) {
	.traffic-header {
		flex-wrap: wrap;
	}
	.metric-value {
		font-size: 14px;
	}
}
</style>
