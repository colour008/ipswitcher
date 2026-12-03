<script setup lang="ts">
import { computed, reactive, ref, shallowReactive, shallowRef, watch } from 'vue';
import { ElMessage, ElMessageBox } from 'element-plus';
import { CircleClose, EditPen, Lightning, Plus } from '@element-plus/icons-vue';
import AdapterKindIcon from './AdapterKindIcon.vue';
import CompactTooltip from './CompactTooltip.vue';
import ProtocolSwitch from './ProtocolSwitch.vue';
import { appConfig, currentAdapter, refreshAdapters, scheduleDelayedRefresh } from '@/composables/useStore';
import { applyDns, elevateAction, emitConfigChanged, probeDnsServers, saveDnsPresets, saveDnsProfiles } from '@/api/ipc';
import defaultDnsPresets from '@/data/dns-presets.json';
import type { DnsCustomItem, DnsPresetItem, DnsProbeResult, DnsProbeStatus, DnsProbeTarget, DnsRegion, DnsTransport } from '@/types';

const probeRounds = 5;
const coldBaseMaxLength = 244; // 253 minus the 8-character label and its dot.
const regions = [
	{ id: 'domestic', title: '国内 DNS', short: '国内', domain: 'www.baidu.com' },
	{ id: 'international', title: '国际 DNS', short: '国际', domain: 'www.cloudflare.com' },
] as const;
const metricLabels = [
	{ text: '延迟', hint: '平均延迟（毫秒）', unit: 'ms' },
	{ text: '极差', hint: '最慢与最快的延迟差（毫秒）', unit: 'ms' },
	{ text: '超时', hint: '超时轮数 / 总轮数', unit: '' },
];
type DnsListItem = DnsPresetItem & { key: string };

const adapter = computed(currentAdapter);
const adapterKey = computed(() => JSON.stringify([
	adapter.value?.name, adapter.value?.if_index, adapter.value?.interface_guid,
	adapter.value?.status, adapter.value?.ipv4,
]));
const connected = computed(() => adapter.value?.status === 'connected' && !!adapter.value.ipv4.length);
const domains = reactive<Record<DnsRegion, string>>({ domestic: regions[0].domain, international: regions[1].domain });
const sortByLatency = ref(true);
const transport = ref<DnsTransport>('udp');
const protocolOptions = [
	{ value: 'udp', label: 'UDP' },
	{ value: 'tcp', label: 'TCP' },
] as const;
const coldQuery = ref(true);
const compactRegion = ref<DnsRegion>('domestic');
const slots = reactive({ primary: '', secondary: '' });
const dnsFields = [
	{ key: 'primary', id: 'pending-primary-dns', role: '主', label: '首选 DNS' },
	{ key: 'secondary', id: 'pending-secondary-dns', role: '备', label: '备用 DNS' },
] as const;
const selectedAddress = ref<string | null>(null);
const applying = ref(false);
const results = shallowReactive(new Map<string, DnsProbeResult>());
const running = ref<Set<string>>(new Set());
const activeProbe = ref('');
const completed = ref(0);
const total = ref(0);
let generation = 0;

const custom = computed(() => appConfig.value.custom_dns_profiles ?? []);
const builtInPresets = (defaultDnsPresets as unknown[]).filter(isDnsPreset);
const configuredPresets = computed(() => {
	const value = appConfig.value.dns_presets;
	if (value == null) return undefined;
	if (!Array.isArray(value) || !value.every(isDnsPreset)) return null;
	return new Set(value.map(item => item.id)).size === value.length ? value : null;
});
const presets = computed(() => configuredPresets.value ?? builtInPresets);
const entries = computed<DnsListItem[]>(() => [
	...presets.value.map(item => ({ ...item, secondary: item.secondary || undefined, key: 'preset:' + item.id })),
	...custom.value.map(item => ({ ...item, secondary: item.secondary || undefined, key: 'custom:' + item.id, isCustom: true })),
]);

function isIpv4(value: string) {
	const parts = value.split('.');
	return parts.length === 4 && Number(parts[0]) > 0 && Number(parts[0]) < 224
		&& parts.every(part => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255);
}

function isDnsPreset(value: unknown): value is DnsCustomItem {
	if (!value || typeof value !== 'object') return false;
	const { id, region, name, vendor, primary, secondary } = value as Partial<DnsCustomItem>;
	return typeof id === 'string' && !!id.trim()
		&& (region === 'domestic' || region === 'international')
		&& typeof name === 'string' && !!name.trim()
		&& typeof vendor === 'string' && !!vendor.trim()
		&& typeof primary === 'string' && isIpv4(primary)
		&& (secondary == null || (typeof secondary === 'string' && isIpv4(secondary) && secondary !== primary));
}

const effectiveDomain = (region: DnsRegion) => domains[region].trim().toLowerCase().replace(/\.$/, '');
const validDomain = (domain: string) => domain.length <= 253
	&& domain.split('.').every(label => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(label));

function target(ip: string, region: DnsRegion, protocol = transport.value): DnsProbeTarget {
	const domain = effectiveDomain(region);
	return { id: protocol + '/' + ip + '/' + domain, ip, domain };
}

function entryTargets(entry: DnsPresetItem) {
	return [entry.primary, entry.secondary].filter((ip): ip is string => !!ip)
		.map(ip => target(ip, entry.region));
}

const currentDnsIps = computed(() => [...new Set((adapter.value?.dns ?? []).filter(isIpv4))]);
const backupOnly = computed(() => !slots.primary.trim() && !!slots.secondary.trim());
const retainedPrimary = computed(() => backupOnly.value ? currentDnsIps.value[0] : undefined);
const primaryPlaceholder = computed(() => {
	if (retainedPrimary.value) return '保留 ' + retainedPrimary.value;
	return backupOnly.value ? '请先填写首选 DNS' : '输入或点选地址';
});
const currentDnsModeLabel = computed(() => {
	switch (adapter.value?.ipv4_dns_mode) {
		case 'static': return '手动配置';
		case 'dhcp': return 'DHCP 获取';
		case 'automatic': return '自动获取';
		default: return '未识别';
	}
});
const currentDnsRows = computed(() => {
	const ips = currentDnsIps.value;
	return Array.from({ length: Math.max(ips.length, dnsFields.length) }, (_, index) => {
		const ip = ips[index];
		return {
			ip,
			role: dnsFields[index]?.role ?? '备 ' + index,
			targets: ip ? regions.map(region => target(ip, region.id)) : [],
		};
	});
});
const currentDnsTargets = computed(() => currentDnsRows.value.flatMap(row => row.targets));

const lowUdpResults = computed(() => !coldQuery.value && transport.value === 'udp' && presets.value.filter(item => {
	const ms = results.get(target(item.primary, item.region).id)?.avg_ms;
	return ms != null && ms < 3;
}).length >= 3);

function chooseAddress(key: string) {
	selectedAddress.value = selectedAddress.value === key ? null : key;
}

function assignAddress(ip: string, slot: 'primary' | 'secondary') {
	if (applying.value) return;
	const other = slot === 'primary' ? 'secondary' : 'primary';
	if (slots[other].trim() === ip) slots[other] = '';
	slots[slot] = ip;
}

function addressRole(ip: string) {
	if (slots.primary.trim() === ip) return '主 DNS';
	if (slots.secondary.trim() === ip) return '备用 DNS';
	return '';
}

function clearSelection() {
	selectedAddress.value = null;
	slots.primary = slots.secondary = '';
}

function clearDnsField(field: (typeof dnsFields)[number]) {
	slots[field.key] = '';
	document.getElementById(field.id)?.focus();
}

function average(probe: DnsProbeTarget) {
	return running.value.has(probe.id) ? Infinity : results.get(probe.id)?.avg_ms ?? Infinity;
}

const fastestPair = computed(() => {
	const ranked = entries.value.flatMap(entry => entryTargets(entry).flatMap(probe => {
		const result = results.get(probe.id);
		if (!result || result.avg_ms == null || !result.success_count) return [];
		return [{
			ip: probe.ip,
			vendor: entry.vendor.trim().toLowerCase(),
			successRate: result.success_count / result.total_rounds,
			latency: result.avg_ms,
		}];
	})).sort((a, b) => b.successRate - a.successRate || a.latency - b.latency);

	const primary = ranked[0];
	if (!primary) return null;
	const backups = ranked.filter(candidate => candidate.ip !== primary.ip);
	const next = backups[0];
	const secondary = backups.find(candidate =>
		candidate.successRate === next?.successRate && candidate.vendor !== primary.vendor,
	) ?? next;
	return { primary: primary.ip, secondary: secondary?.ip ?? '' };
});

function fillFastestPair() {
	const pair = fastestPair.value;
	if (!canProbe.value || !pair) return;
	selectedAddress.value = null;
	Object.assign(slots, pair);
}

const columns = computed(() => regions.map(region => {
	const list = entries.value.filter(entry => entry.region === region.id);
	const items = sortByLatency.value ? list
		: [...new Set(list.map(item => item.vendor))].flatMap(vendor => list.filter(item => item.vendor === vendor));
	const rows = items.flatMap(item => entryTargets(item).map(probe => ({
		key: item.key + ':' + probe.ip,
		item,
		probe,
		latency: average(probe),
	})));
	if (sortByLatency.value) {
		rows.sort((a, b) => a.latency === b.latency ? 0 : a.latency - b.latency);
	}
	const fastest = rows.reduce<(typeof rows)[number] | undefined>((best, row) =>
		row.latency < (best?.latency ?? Infinity) ? row : best, undefined);
	return { ...region, fastestAddress: fastest?.key, rows };
}));

const dnsLists = ref<HTMLUListElement[]>([]);
const sharedScrollDrag = shallowRef<{
	pointerId: number;
	startY: number;
	lists: { element: HTMLUListElement; startTop: number }[];
	moved: boolean;
} | null>(null);

function scrollBothLists(delta: number) {
	for (const list of dnsLists.value) list.scrollTop += delta;
}

function startSharedScroll(event: PointerEvent) {
	if (event.button !== 0 || sharedScrollDrag.value) return;
	const track = event.currentTarget as HTMLElement;
	track.setPointerCapture(event.pointerId);
	sharedScrollDrag.value = {
		pointerId: event.pointerId,
		startY: event.clientY,
		lists: dnsLists.value.map(element => ({ element, startTop: element.scrollTop })),
		moved: false,
	};
}

function moveSharedScroll(event: PointerEvent) {
	const drag = sharedScrollDrag.value;
	if (!drag || drag.pointerId !== event.pointerId) return;
	const delta = event.clientY - drag.startY;
	if (!drag.moved && Math.abs(delta) < 3) return;
	drag.moved = true;
	for (const { element, startTop } of drag.lists) element.scrollTop = startTop + delta;
}

function finishSharedScroll(event: PointerEvent) {
	const drag = sharedScrollDrag.value;
	if (!drag || drag.pointerId !== event.pointerId) return;
	sharedScrollDrag.value = null;
	if (event.type !== 'pointerup' || drag.moved) return;
	const { top, height } = (event.currentTarget as HTMLElement).getBoundingClientRect();
	scrollBothLists((event.clientY < top + height / 2 ? -1 : 1) * height / 2);
}

function wheelSharedScroll(event: WheelEvent) {
	const unit = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 16
		: event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? (event.currentTarget as HTMLElement).clientHeight : 1;
	scrollBothLists(event.deltaY * unit);
}

function latencyNumber(ms: number) {
	return ms > 0 && ms < 0.1 ? '<0.1' : ms.toFixed(1);
}

function latencyText(ms: number) {
	return latencyNumber(ms) + ' ms';
}

type ProbeMetric = {
	text: string;
	status: DnsProbeStatus;
	detail: string;
	spread?: string;
	note?: string;
	partial?: boolean;
	timeout?: { count: number; text: string };
};

function shortProbeError(result: DnsProbeResult) {
	const error = result.error_msg?.split(' · ', 1)[0] ?? '';
	if (error === 'NXDOMAIN') return '域名不存在';
	if (/^(FORMERR|SERVFAIL|NOTIMP|REFUSED|解析错误)$/.test(error)) return error;
	if (error.includes('截断')) return '响应截断';
	if (error.includes('超时')) return '超时';
	if (error.includes('域名')) return '域名无效';
	if (error.includes('IPv4')) return '地址无效';
	if (error.includes('事务 ID')) return '事务 ID 错误';
	if (error.includes('不匹配')) return '响应不匹配';
	return error.split(/[：:]/, 1)[0] || (result.status === 'timeout' ? '超时' : '');
}

function describeResult(result: DnsProbeResult): ProbeMetric {
	const sample = result.success_count + '/' + result.total_rounds;
	const partial = result.success_count > 0 && result.success_count < result.total_rounds;
	const spread = result.success_count > 1 && result.min_ms != null && result.max_ms != null
		? result.max_ms - result.min_ms : null;
	const reason = shortProbeError(result);
	const timeout = result.timeout_count == null ? undefined : {
		count: result.timeout_count,
		text: result.timeout_count + '/' + result.total_rounds,
	};
	const detail = [
		result.domain, sample + ' 轮有效响应',
		result.min_ms == null ? '' : '最快 ' + latencyText(result.min_ms),
		result.max_ms == null ? '' : '最慢 ' + latencyText(result.max_ms),
		spread == null ? '' : '极差 ' + latencyText(spread),
		timeout ? '超时 ' + timeout.text + ' 轮（单轮上限 ' + result.timeout_ms + ' ms）' : '',
		result.nxdomain_count > 0 ? result.nxdomain_count + ' 轮 NXDOMAIN（随机子域名不存在，已计入响应耗时）' : '',
		result.error_msg,
	]
		.filter(Boolean).join(' · ');
	if (result.avg_ms == null) {
		const timedOut = result.status === 'timeout';
		return { text: timedOut ? '-' : reason || '无有效响应', spread: timedOut ? '-' : undefined, status: result.status, detail, timeout };
	}
	const note = reason === '超时' ? undefined : [partial ? sample : '', reason].filter(Boolean).join(' · ');
	return {
		text: latencyNumber(result.avg_ms),
		status: result.status,
		detail,
		spread: spread == null ? '-' : latencyNumber(spread),
		note,
		partial,
		timeout,
	};
}

const settledMetrics = computed(() => new Map(Array.from(results, ([id, result]) => [id, describeResult(result)] as const)));

function metric(probe: DnsProbeTarget): ProbeMetric {
	if (running.value.has(probe.id)) return { text: '测速中', status: 'running', detail: probe.domain };
	return settledMetrics.value.get(probe.id) ?? { text: '-', spread: '-', status: 'idle', detail: '暂无结果 · ' + probe.domain };
}

const canProbe = computed(() => connected.value && !activeProbe.value && !applying.value);

async function runProbe(task: string, targets: DnsProbeTarget[]) {
	const nic = adapter.value;
	if (!nic || !canProbe.value || !targets.length) return;
	if (targets.some(item => !validDomain(item.domain))) {
		ElMessage.warning('请填写有效的测速域名，例如 www.example.com');
		return;
	}
	if (coldQuery.value && targets.some(item => item.domain.length > coldBaseMaxLength)) {
		ElMessage.warning('冷查询需要拼接随机子域名，基础域名最多 ' + coldBaseMaxLength + ' 字符');
		return;
	}
	const unique = [...new Map(targets.map(item => [item.id, item])).values()]
		.map(item => ({ ...item, rounds: probeRounds, cold_query: coldQuery.value }));
	generation++;
	const startedOn = generation;
	activeProbe.value = task;
	completed.value = 0;
	total.value = unique.length;
	running.value = new Set(unique.map(item => item.id));
	try {
		await probeDnsServers(nic.name, nic.if_index, transport.value, unique, (result) => {
			if (startedOn !== generation) return;
			completed.value++;
			if (running.value.delete(result.id) && regions.some(region => effectiveDomain(region.id) === result.domain)) {
				results.set(result.id, result);
			}
		});
	} catch (error) {
		if (startedOn === generation) ElMessage.error(String(error));
	} finally {
		if (startedOn === generation) {
			running.value = new Set();
			activeProbe.value = '';
		}
	}
}

const probeColumn = (region: DnsRegion) => runProbe(region, entries.value.filter(item => item.region === region).flatMap(entryTargets));
const probeAll = () => runProbe('all', [...entries.value.flatMap(entryTargets), ...currentDnsTargets.value]);
const probeCurrent = () => runProbe('current', currentDnsTargets.value);

function resetProbeResults() {
	generation++;
	results.clear();
	running.value = new Set();
	activeProbe.value = '';
	completed.value = 0;
	total.value = 0;
}

watch(adapterKey, () => {
	resetProbeResults();
	clearSelection();
}, { flush: 'sync' });

watch([adapterKey, () => currentDnsIps.value.join('/'), applying], () => {
	if (!canProbe.value) return;
	const pending = currentDnsTargets.value.filter(probe => !results.has(probe.id));
	void runProbe('current', pending);
}, { immediate: true });

watch([() => effectiveDomain('domestic'), () => effectiveDomain('international')], (activeDomains) => {
	for (const [id, result] of results) {
		if (!activeDomains.includes(result.domain)) results.delete(id);
	}
	for (const id of running.value) {
		if (!activeDomains.includes(id.slice(id.lastIndexOf('/') + 1))) running.value.delete(id);
	}
}, { flush: 'sync' });

watch([transport, coldQuery], resetProbeResults, { flush: 'sync' });

function validPair(primary: string, secondary: string) {
	if (!isIpv4(primary) || (secondary && !isIpv4(secondary))) {
		ElMessage.warning('请填写有效的 IPv4 DNS 地址');
		return false;
	}
	if (primary === secondary) {
		ElMessage.warning('首选和备用 DNS 需要使用不同地址');
		return false;
	}
	return true;
}

async function applySelection() {
	const nic = adapter.value;
	if (!nic || applying.value || activeProbe.value) return;
	const primary = slots.primary.trim() || retainedPrimary.value || '';
	const secondary = slots.secondary.trim();
	if (backupOnly.value && !primary) {
		ElMessage.warning('当前网卡没有首选 DNS，请先填写首选地址');
		document.getElementById(dnsFields[0].id)?.focus();
		return;
	}
	if (!validPair(primary, secondary)) return;
	applying.value = true;
	let elevated = false;
	try {
		try {
			await applyDns(nic.name, primary, secondary || null);
			ElMessage.success('已更新「' + nic.name + '」的 IPv4 DNS');
		} catch (error) {
			if (String(error) !== 'ELEVATION_REQUIRED') throw error;
			await elevateAction({ kind: 'Dns', names: [nic.name], dns1: primary, dns2: secondary || null });
			elevated = true;
			ElMessage.info('已提交管理员权限操作，请查看系统提示');
		}
	} catch (error) {
		ElMessage.error(String(error));
	} finally {
		scheduleDelayedRefresh();
		if (!elevated) await refreshAdapters().catch(() => {});
		applying.value = false;
	}
}

const editing = ref(false);
const editingItem = ref<DnsListItem | null>(null);
const saving = ref(false);
let confirmingRemoval = false;
const saveError = ref('');
const draft = reactive({ region: 'domestic' as DnsRegion, vendor: '', name: '', primary: '', secondary: '' });
const draftFields = [
	{ key: 'name', label: '方案名称', placeholder: '例如 家庭 DNS', maxlength: 48 },
	{ key: 'vendor', label: '厂商分组（可选）', placeholder: '自定义', maxlength: 32 },
	{ key: 'primary', label: '首选 DNS', placeholder: 'IPv4 地址', maxlength: 15 },
	{ key: 'secondary', label: '备用 DNS（可选）', placeholder: 'IPv4 地址', maxlength: 15 },
] as const;
const touchedFields = reactive({ name: false, vendor: false, primary: false, secondary: false });
const draftErrors = computed(() => {
	const primary = draft.primary.trim();
	const secondary = draft.secondary.trim();
	return {
		name: draft.name.trim() ? '' : '请输入方案名称',
		vendor: '',
		primary: isIpv4(primary) ? '' : '请输入有效的首选 IPv4 地址',
		secondary: !secondary ? '' : !isIpv4(secondary) ? '请输入有效的备用 IPv4 地址'
			: secondary === primary ? '备用地址需与首选地址不同' : '',
	};
});

function openDnsEditor(region: DnsRegion, item: DnsListItem | null = null) {
	if (saving.value) return;
	editingItem.value = item;
	saveError.value = '';
	for (const { key } of draftFields) touchedFields[key] = false;
	Object.assign(draft, {
		region,
		vendor: item?.vendor ?? '',
		name: item?.name ?? '',
		primary: item?.primary ?? '',
		secondary: item?.secondary ?? '',
	});
	editing.value = true;
}

async function persistProfiles(profiles: DnsCustomItem[], isPreset = false) {
	saving.value = true;
	saveError.value = '';
	try {
		if (isPreset) {
			await saveDnsPresets(profiles);
			appConfig.value.dns_presets = profiles;
		} else {
			await saveDnsProfiles(profiles);
			appConfig.value.custom_dns_profiles = profiles;
		}
		emitConfigChanged();
		return true;
	} catch (error) {
		if (editing.value) saveError.value = String(error);
		else ElMessage.error(String(error));
		return false;
	} finally {
		saving.value = false;
	}
}

async function saveDnsEntry() {
	if (saving.value) return;
	const firstInvalid = draftFields.find(({ key }) => draftErrors.value[key]);
	if (firstInvalid) {
		for (const { key } of draftFields) touchedFields[key] = true;
		document.getElementById('dns-entry-' + firstInvalid.key)?.focus();
		return;
	}
	const item = editingItem.value;
	const isPreset = item !== null && !item.isCustom;
	const list = isPreset ? presets.value : custom.value;
	if (item && ((isPreset && configuredPresets.value === null) || !list.some(row => row.id === item.id))) {
		saveError.value = '清单已变更，请关闭后重新打开此条目';
		return;
	}
	const entry: DnsCustomItem = {
		id: item?.id ?? crypto.randomUUID(),
		region: draft.region,
		vendor: draft.vendor.trim() || '自定义',
		name: draft.name.trim(),
		primary: draft.primary.trim(),
		secondary: draft.secondary.trim() || null,
	};
	const updated = item ? list.map(row => row.id === item.id ? entry : row) : [...list, entry];
	if (!await persistProfiles(updated, isPreset)) return;
	if (item && (item.region !== entry.region || item.primary !== entry.primary || (item.secondary ?? null) !== entry.secondary)) {
		clearEntrySelection(item);
	}
	editing.value = false;
}

function clearEntrySelection(item: DnsListItem) {
	if (selectedAddress.value === item.key + ':' + item.primary || selectedAddress.value === item.key + ':' + item.secondary) {
		selectedAddress.value = null;
	}
}

async function removeCustom(item: DnsListItem) {
	if (!item.isCustom || saving.value || confirmingRemoval) return;
	confirmingRemoval = true;
	try {
		await ElMessageBox.confirm(`确定删除「${item.name}」？`, '删除自定义 DNS', {
			cancelButtonText: '取消',
			confirmButtonText: '确认删除',
			confirmButtonType: 'danger',
			type: 'warning',
			autofocus: false,
			customClass: 'dns-confirm-box',
			closeOnClickModal: false,
			distinguishCancelAndClose: true,
		});
	} catch {
		return;
	} finally {
		confirmingRemoval = false;
	}
	const profiles = custom.value.filter(row => row.id !== item.id);
	if (saving.value || profiles.length === custom.value.length || !await persistProfiles(profiles)) return;
	clearEntrySelection(item);
	ElMessage.success(`已删除「${item.name}」`);
}
</script>

<template>
	<div class="dns-page">
		<div class="dns-content">
			<section class="dns-overview" aria-label="网卡 DNS">
				<header class="adapter-overview">
					<AdapterKindIcon :adapter="adapter" compact-tip />
					<div class="adapter-identity">
						<CompactTooltip :text="adapter?.name">
							<strong>{{ adapter?.name ?? '未选择网卡' }}</strong>
						</CompactTooltip>
					</div>
					<CompactTooltip v-if="adapter?.description" :text="adapter.description">
						<span class="muted adapter-description">（{{ adapter.description }}）</span>
					</CompactTooltip>
					<span v-if="adapter" class="adapter-status" :class="{ connected }">
						{{ connected ? 'IPv4 已连接' : adapter.status === 'connected' ? '无 IPv4 地址' : '未连接' }}
					</span>
				</header>

				<div class="overview-grid" :style="{ '--dns-overview-address-rows': currentDnsRows.length }">
					<section class="baseline" aria-labelledby="current-dns-title">
						<header class="baseline-head">
							<div class="dns-group-head">
								<h2 id="current-dns-title">当前 DNS</h2>
								<CompactTooltip v-if="adapter" text="当前网卡的 IPv4 DNS 配置方式">
									<span class="dns-mode" :data-mode="adapter.ipv4_dns_mode">{{ currentDnsModeLabel }}</span>
								</CompactTooltip>
								<el-button v-if="currentDnsTargets.length" class="baseline-probe-button" size="small" link type="primary"
									:loading="activeProbe === 'current'" :disabled="!canProbe"
									aria-label="当前 DNS 测速" @click="probeCurrent">测速</el-button>
							</div>
							<div v-for="region in regions" :key="region.id" class="baseline-region">
								<div class="baseline-region-title">{{ region.short }}</div>
								<div class="metric-pair baseline-labels">
									<CompactTooltip v-for="label in metricLabels" :key="label.text" :text="label.hint">
										<span tabindex="0">{{ label.text }}</span>
									</CompactTooltip>
								</div>
							</div>
						</header>
						<div v-for="(row, rowIndex) in currentDnsRows" :key="row.role" class="baseline-row">
							<div class="baseline-address">
								<span class="dns-role" :class="{ 'is-primary': rowIndex === 0 }">{{ row.role }}</span>
								<code v-if="row.ip" class="baseline-ip">{{ row.ip }}</code>
								<span v-else class="baseline-empty">未配置</span>
							</div>
							<CompactTooltip v-for="(probe, index) in row.targets" :key="regions[index].id" :text="metric(probe).detail">
								<div class="metric-pair baseline-metric" :class="{ 'is-partial': metric(probe).partial }" tabindex="0" role="group"
									:aria-label="metric(probe).status === 'idle' ? '暂无测速结果' : undefined">
									<strong class="latency" :class="metric(probe).status">{{ metric(probe).text }}</strong>
									<span v-if="metric(probe).spread" class="latency-spread">{{ metric(probe).spread }}</span>
									<span class="timeout-count" :class="{ 'has-timeouts': metric(probe).timeout?.count }">{{ metric(probe).timeout?.text ?? '-' }}</span>
									<small v-if="metric(probe).note" class="latency-note">{{ metric(probe).note }}</small>
								</div>
							</CompactTooltip>
						</div>
					</section>
					<form class="configure" aria-labelledby="pending-dns-title" @submit.prevent="applySelection">
						<header class="dns-group-head">
							<h2 id="pending-dns-title">待应用 DNS</h2>
						</header>
						<div v-for="field in dnsFields" :key="field.key" class="configuration-row">
							<div class="dns-slot">
								<label class="dns-role" :class="{ 'is-primary': field.key === 'primary' }" :for="field.id">{{ field.role }}</label>
								<el-input :id="field.id" v-model="slots[field.key]" :aria-label="field.label"
									size="small" maxlength="15" :placeholder="field.key === 'primary' ? primaryPlaceholder : '输入或点选地址'">
									<template #suffix>
										<CompactTooltip v-if="slots[field.key]" :text="'清除' + field.label">
											<button type="button" class="clear-dns-field" :aria-label="'清除' + field.label"
												:disabled="applying" @mousedown.prevent @click="clearDnsField(field)">
												<CircleClose aria-hidden="true" />
											</button>
										</CompactTooltip>
									</template>
								</el-input>
							</div>
							<el-button v-if="field.key === 'primary'" size="small" type="primary" native-type="submit" :loading="applying"
								:disabled="!adapter || (!slots.primary.trim() && !slots.secondary.trim()) || !!activeProbe">应用</el-button>
							<el-button v-else size="small" native-type="button" aria-label="清除待应用 DNS"
								:disabled="applying || (!slots.primary && !slots.secondary && !selectedAddress)"
								@click="clearSelection">清除</el-button>
						</div>
					</form>
				</div>
			</section>

			<div class="dns-lists">
				<div class="list-toolbar">
					<div class="toolbar-main">
						<div class="toolbar-actions">
							<el-button size="small" type="primary" :icon="Lightning" :loading="activeProbe === 'all'"
								:disabled="!canProbe" @click="probeAll">全部测速</el-button>
							<CompactTooltip text="按成功率和平均延迟填入。同等成功率下，备用优先选不同厂商。">
								<el-button class="fill-fastest" size="small" type="success" plain :disabled="!canProbe || !fastestPair"
									@click="fillFastestPair">填入最快主/备</el-button>
							</CompactTooltip>
						</div>
						<div class="toolbar-feedback" role="status">
							<span v-if="activeProbe" class="progress-status">{{ completed }} / {{ total }} 已测</span>
							<CompactTooltip v-else-if="lowUdpResults" text="低延迟可能与缓存、就近节点或 DNS 转发有关，可用 TCP 对照。">
								<span class="muted probe-note">UDP 延迟接近，可用 TCP 复测</span>
							</CompactTooltip>
						</div>
					</div>
					<div class="toolbar-options">
						<label class="sort-control">
							<span>按延迟排序</span>
							<el-switch v-model="sortByLatency" size="small" aria-label="按每个 DNS 地址的平均延迟排序" />
						</label>
						<div class="toolbar-query">
							<CompactTooltip text="每轮查询不同的随机子域名。域名不存在的响应也计入耗时。">
								<label class="sort-control">
									<span>冷查询</span>
									<el-switch v-model="coldQuery" size="small" aria-label="冷查询" :disabled="!!activeProbe" />
								</label>
							</CompactTooltip>
							<CompactTooltip :text="(transport === 'udp' ? 'UDP 查询响应耗时' : 'TCP 建连及查询响应耗时') + ' · ' + probeRounds + ' 轮采样'">
								<ProtocolSwitch v-model="transport" :options="protocolOptions" label="测速协议" :disabled="!!activeProbe" />
							</CompactTooltip>
						</div>
					</div>
				</div>

				<p v-if="configuredPresets === null" class="dns-config-note" role="status">
					厂商清单格式有误，已显示默认清单。请修正 config.json 中的 dns_presets 后重启。
				</p>
				<el-radio-group v-model="compactRegion" size="small" class="compact-regions" aria-label="DNS 分组">
					<el-radio-button v-for="region in regions" :key="region.id" :value="region.id">{{ region.title }}</el-radio-button>
				</el-radio-group>
				<div class="dns-columns">
					<section v-for="column in columns" :key="column.id" class="dns-column"
						:class="['is-' + column.id, { 'compact-hidden': compactRegion !== column.id }]">
						<header class="column-header">
							<h2>{{ column.title }}</h2>
							<el-button size="small" link type="primary" :icon="Plus" :disabled="saving" @click="openDnsEditor(column.id)">添加自定义</el-button>
							<form class="domain-controls" @submit.prevent="probeColumn(column.id)">
								<el-input v-model="domains[column.id]" size="small" maxlength="254" :placeholder="column.domain" aria-label="测速域名" />
								<el-button class="probe-column-button" size="small" native-type="submit" :loading="activeProbe === column.id"
									:disabled="!canProbe || !column.rows.length">测本栏</el-button>
							</form>
							<div class="column-labels">
								<span>DNS 地址</span>
								<div class="metric-pair column-metrics">
									<CompactTooltip v-for="label in metricLabels" :key="label.text" :text="label.hint">
										<span tabindex="0">{{ label.text }} <small v-if="label.unit" class="metric-unit">{{ label.unit }}</small></span>
									</CompactTooltip>
								</div>
							</div>
						</header>
						<ul :id="'dns-' + column.id + '-list'" ref="dnsLists" class="entry-list" :aria-label="column.title + ' 列表'">
							<li v-if="!column.rows.length" class="dns-empty-list">暂无 DNS 条目</li>
							<li v-for="({ key, item, probe }, index) in column.rows" :key="key" class="entry"
								:class="{ 'ends-group': column.rows[index + 1]?.item.key !== item.key }">
								<header v-if="column.rows[index - 1]?.item.key !== item.key" class="entry-heading">
									<div class="entry-title" :class="{ 'is-custom': item.isCustom }">
										<h3>
											<button type="button" class="entry-edit-button" :disabled="saving || (!item.isCustom && configuredPresets === null)"
												:aria-label="'编辑 ' + item.name" :aria-description="item.isCustom ? '自定义 DNS' : undefined"
												@click="openDnsEditor(item.region, item)">
												<span class="entry-edit-label">{{ item.name }}</span>
												<EditPen aria-hidden="true" />
											</button>
										</h3>
										<CompactTooltip v-if="item.isCustom && item.vendor && item.vendor !== '自定义'" :text="item.vendor">
											<span class="muted vendor">{{ item.vendor }}</span>
										</CompactTooltip>
									</div>
									<div v-if="item.isCustom" class="entry-actions">
										<el-button size="small" link type="danger" :disabled="saving"
											:aria-label="'删除 ' + item.name" @click="removeCustom(item)">删除</el-button>
									</div>
								</header>
								<div class="entry-address" :class="{ 'is-selected': selectedAddress === key, 'is-fastest': column.fastestAddress === key }">
									<button type="button" class="address-choice" :aria-pressed="selectedAddress === key" @click="chooseAddress(key)">
										<span class="address-indicator" aria-hidden="true"></span>
										<code>{{ probe.ip }}</code>
										<span v-if="addressRole(probe.ip)" class="address-role">{{ addressRole(probe.ip) }}</span>
									</button>
									<div v-if="selectedAddress === key" class="address-actions">
										<el-button size="small" link type="primary" :disabled="applying || slots.primary.trim() === probe.ip"
											:aria-label="'将 ' + probe.ip + ' 设为主 DNS'"
											@click="assignAddress(probe.ip, 'primary')">设为主</el-button>
										<el-button size="small" link type="primary" :disabled="applying || slots.secondary.trim() === probe.ip"
											:aria-label="'将 ' + probe.ip + ' 设为备用 DNS'"
											@click="assignAddress(probe.ip, 'secondary')">设为备</el-button>
									</div>
									<CompactTooltip :text="column.fastestAddress === key ? '本栏最低平均延迟 · ' + metric(probe).detail : metric(probe).detail">
										<div class="metric-pair column-metrics entry-metric" :class="{ 'is-partial': metric(probe).partial }" tabindex="0" role="group"
											:aria-label="column.fastestAddress === key ? '本栏最低平均延迟' : metric(probe).status === 'idle' ? '暂无测速结果' : undefined">
											<strong class="latency" :class="metric(probe).status">{{ metric(probe).text }}</strong>
											<span v-if="metric(probe).spread" class="latency-spread">{{ metric(probe).spread }}</span>
											<span class="timeout-count" :class="{ 'has-timeouts': metric(probe).timeout?.count }">{{ metric(probe).timeout?.text ?? '-' }}</span>
											<small v-if="metric(probe).note" class="latency-note">{{ metric(probe).note }}</small>
										</div>
									</CompactTooltip>
								</div>
							</li>
						</ul>
					</section>
					<div class="shared-scroll" :class="{ 'is-dragging': sharedScrollDrag }" tabindex="0" role="group"
						aria-label="同时滚动国内和国际 DNS 列表" aria-keyshortcuts="ArrowUp ArrowDown"
						aria-controls="dns-domestic-list dns-international-list"
						@pointerdown="startSharedScroll" @pointermove="moveSharedScroll"
						@pointerup="finishSharedScroll" @pointercancel="finishSharedScroll" @lostpointercapture="finishSharedScroll"
						@wheel.prevent="wheelSharedScroll" @keydown.up.prevent="scrollBothLists(-40)" @keydown.down.prevent="scrollBothLists(40)"></div>
				</div>
			</div>
		</div>

		<el-dialog v-model="editing" class="dns-edit-dialog" append-to-body width="420px"
			:close-on-click-modal="!saving" :close-on-press-escape="!saving" :show-close="!saving"
			:title="!editingItem ? '添加自定义 DNS' : editingItem.isCustom ? '编辑自定义 DNS' : '编辑厂商 DNS'">
			<form id="dns-entry-form" class="custom-form" @submit.prevent="saveDnsEntry">
				<div class="field custom-form-region">
					<span>所属分栏</span>
					<el-radio-group v-model="draft.region" aria-label="所属分栏" size="small" :disabled="saving">
						<el-radio-button v-for="region in regions" :key="region.id" :value="region.id">{{ region.short }}</el-radio-button>
					</el-radio-group>
				</div>
				<div v-for="field in draftFields" :key="field.key" class="field">
					<label :for="'dns-entry-' + field.key">{{ field.label }}</label>
					<el-input :id="'dns-entry-' + field.key" v-model="draft[field.key]" :disabled="saving"
						:maxlength="field.maxlength" :placeholder="field.placeholder"
						:aria-invalid="touchedFields[field.key] && !!draftErrors[field.key]"
						:aria-describedby="touchedFields[field.key] && draftErrors[field.key] ? 'dns-entry-error-' + field.key : undefined"
						@blur="touchedFields[field.key] = true" />
					<span v-if="touchedFields[field.key] && draftErrors[field.key]" :id="'dns-entry-error-' + field.key" class="field-error">
						{{ draftErrors[field.key] }}
					</span>
				</div>
				<p v-if="saveError" class="field-error custom-form-error" role="alert">{{ saveError }}</p>
			</form>
			<template #footer>
				<el-button :disabled="saving" @click="editing = false">取消</el-button>
				<el-button type="primary" native-type="submit" form="dns-entry-form" :loading="saving">{{ editingItem ? '保存' : '添加' }}</el-button>
			</template>
		</el-dialog>
	</div>
</template>

<style scoped>
.dns-page {
	height: 100%;
	min-height: 0;
	overflow: hidden;
	container-type: inline-size;
}
.dns-content {
	--dns-custom-title-color: light-dark(#784b6e, #d3a7c4);
	--dns-panel-inset: 12px;
	--dns-column-inset: 10px;
	--dns-column-gap: 12px;
	--dns-address-height: 25px;
	display: grid;
	grid-template-rows: auto minmax(0, 1fr);
	gap: 8px;
	height: 100%;
	min-height: 0;
}
.dns-overview, .dns-lists {
	min-width: 0;
	border: 1px solid var(--panel-border);
	border-radius: var(--radius);
	padding: 8px var(--dns-panel-inset);
	background: var(--panel-glass);
}
.adapter-overview {
	display: flex;
	align-items: center;
	gap: 8px;
	min-width: 0;
	min-height: 24px;
}
.adapter-identity {
	display: flex;
	align-items: center;
	gap: 8px;
	min-width: 0;
}
.adapter-identity > strong {
	font-size: 14px;
	font-weight: 700;
	color: var(--text-primary);
}
.adapter-description {
	flex: 1;
	min-width: 0;
	font-size: 12px;
	font-weight: 400;
	color: var(--text-secondary);
}
.adapter-identity > strong, .adapter-description, .entry-edit-label, .entry-title > .vendor, .probe-note {
	overflow: hidden;
	text-overflow: ellipsis;
	white-space: nowrap;
}
.adapter-status {
	flex: none;
	margin-left: auto;
	padding: 3px 9px;
	border-radius: 999px;
	font-size: 11px;
	font-weight: 500;
	color: var(--text-secondary);
	background: color-mix(in srgb, var(--text-secondary) 10%, transparent);
}
.adapter-status.connected {
	color: var(--success);
	background: color-mix(in srgb, var(--success) 13%, transparent);
}

.overview-grid {
	--dns-role-width: 28px;
	--dns-overview-heading-height: 42px;
	--dns-overview-row-height: 24px;
	--dns-overview-row-gap: 4px;
	--dns-overview-divider: color-mix(in srgb, var(--description-border) 72%, transparent);
	display: grid;
	grid-template-columns: minmax(0, 5fr) minmax(0, 3fr);
	grid-template-rows: auto repeat(var(--dns-overview-address-rows), minmax(var(--dns-overview-row-height), auto));
	row-gap: var(--dns-overview-row-gap);
	margin-top: 8px;
	padding-block-end: 1px;
	border-block-start: 1px solid var(--dns-overview-divider);
}
.baseline, .configure {
	display: grid;
	grid-row: 1 / -1;
	grid-template-rows: subgrid;
	align-content: start;
	gap: var(--dns-overview-row-gap);
	min-width: 0;
	padding: 3px var(--dns-column-inset) 3px;
}
.baseline {
	--dns-timeout-width: 26px;
	grid-column: 1;
	padding-inline-start: 0;
}
.dns-group-head, .entry-heading, .list-toolbar, .sort-control {
	display: flex;
	align-items: center;
	gap: 8px;
}
.dns-group-head {
	min-height: 20px;
}
.dns-group-head h2 {
	margin: 0;
	font-size: 13px;
	font-weight: 650;
	line-height: 20px;
	color: var(--text-primary);
	white-space: nowrap;
}
.baseline-head, .baseline-row {
	--dns-region-width: minmax(82px, 118px);
	display: grid;
	grid-template-columns: minmax(min(160px, 43%), 1fr) var(--dns-region-width) 1px var(--dns-region-width);
	align-items: center;
	column-gap: 6px;
}
.baseline-head .baseline-region:last-child, .baseline-row .baseline-metric:last-child {
	grid-area: 1 / 4;
}
.baseline-head::after, .baseline-row::after {
	grid-area: 1 / 3;
	align-self: stretch;
	margin-bottom: calc(-1 * var(--dns-overview-row-gap));
	background: var(--dns-overview-divider);
	content: '';
}
.baseline-row:last-child::after {
	margin-bottom: 0;
}
.baseline-head,
.configure > .dns-group-head {
	min-height: var(--dns-overview-heading-height);
}
.baseline-head > .dns-group-head,
.configure > .dns-group-head {
	align-self: stretch;
	background: linear-gradient(90deg, color-mix(in srgb, var(--accent) 50%, transparent), transparent)
		left bottom 3px / min(100%, 72px) 1px no-repeat;
}
.baseline-head > .dns-group-head {
	align-content: center;
	flex-wrap: wrap;
	row-gap: 2px;
}
.dns-mode, .baseline-probe-button.el-button {
	font-family: inherit;
	font-size: 11px;
	font-weight: 400;
	line-height: 16px;
}
.dns-mode {
	--dns-mode-color: var(--text-secondary);
	color: color-mix(in srgb, var(--dns-mode-color) 55%, var(--text-primary));
	white-space: nowrap;
}
.dns-mode[data-mode="static"] {
	color: var(--state-live);
}
.dns-mode[data-mode="dhcp"] {
	--dns-mode-color: var(--success);
}
.dns-mode[data-mode="automatic"] {
	--dns-mode-color: var(--accent);
}
.baseline-row {
	align-items: start;
	min-height: var(--dns-overview-row-height);
	font-size: 12px;
}
.baseline-address, .dns-slot {
	display: grid;
	grid-template-columns: var(--dns-role-width) minmax(0, 1fr);
	align-items: center;
	gap: 6px;
}
.baseline-address {
	min-height: var(--dns-overview-row-height);
}
.dns-role {
	justify-self: start;
	color: var(--success);
	font-size: 11px;
	font-weight: 600;
	white-space: nowrap;
}
.dns-role.is-primary {
	color: color-mix(in srgb, var(--accent) 75%, var(--text-primary));
}
.baseline-ip {
	color: var(--text-primary);
	white-space: nowrap;
	line-height: 1;
}
.baseline-region-title {
	margin-bottom: 6px;
	color: var(--text-primary);
	font-size: 11px;
	font-weight: 600;
	text-align: center;
}
.baseline-labels {
	color: var(--text-secondary);
	font-size: 10px;
}
.baseline-empty {
	color: var(--text-secondary);
}

.configure {
	grid-column: 2;
	padding-inline-end: 0;
	border-inline-start: 1px solid var(--dns-overview-divider);
}
.address-actions :deep(.el-button + .el-button) {
	margin-left: 0;
}
.configuration-row {
	display: grid;
	grid-template-columns: minmax(0, 1fr) 52px;
	align-items: start;
	column-gap: 8px;
}
.configuration-row > .el-button {
	width: 100%;
}
.dns-slot {
	min-height: var(--dns-overview-row-height);
}
.dns-slot :deep(.el-input__inner) {
	font-variant-numeric: tabular-nums;
}
.dns-slot :deep(.el-input__suffix-inner) > .clear-dns-field {
	margin-left: 2px;
}
.clear-dns-field {
	display: grid;
	place-items: center;
	width: 20px;
	height: 20px;
	padding: 0;
	border: 0;
	border-radius: 4px;
	background: transparent;
	color: var(--text-secondary);
	cursor: pointer;
}
.clear-dns-field svg {
	width: 13px;
	height: 13px;
}
.clear-dns-field:hover:not(:disabled) {
	background: var(--adapter-hover-bg);
	color: var(--text-primary);
}
.clear-dns-field:focus-visible {
	outline: 2px solid var(--accent);
	outline-offset: -2px;
}
.clear-dns-field:disabled {
	opacity: 0.5;
	cursor: default;
}
.domain-controls {
	display: grid;
	grid-template-columns: minmax(0, 1fr) auto;
	align-items: center;
	gap: 6px;
	min-width: 0;
	grid-column: 1 / -1;
}
.probe-column-button.el-button {
	inline-size: 6.5em;
	padding-inline: 8px;
	--probe-text-color: color-mix(in srgb, var(--column-accent) 58%, var(--text-primary));
	--el-button-text-color: var(--probe-text-color);
	--el-button-bg-color: color-mix(in srgb, var(--column-accent) 13%, var(--panel-bg));
	--el-button-border-color: color-mix(in srgb, var(--column-accent) 28%, var(--panel-border));
	--el-button-hover-text-color: var(--probe-text-color);
	--el-button-hover-bg-color: color-mix(in srgb, var(--column-accent) 19%, var(--panel-bg));
	--el-button-hover-border-color: color-mix(in srgb, var(--column-accent) 52%, var(--panel-border));
	--el-button-active-bg-color: color-mix(in srgb, var(--column-accent) 24%, var(--panel-bg));
	--el-button-active-border-color: var(--column-accent);
	--el-button-outline-color: var(--column-accent);
	--el-button-disabled-text-color: color-mix(in srgb, var(--text-secondary) 68%, var(--panel-bg));
	--el-button-disabled-bg-color: color-mix(in srgb, var(--column-accent) 5%, var(--panel-bg));
	--el-button-disabled-border-color: color-mix(in srgb, var(--column-accent) 12%, var(--panel-border));
}
.field {
	display: grid;
	gap: 4px;
	min-width: 0;
	color: var(--text-secondary);
	font-size: 11px;
}
.field :deep(.el-input), .domain-controls :deep(.el-input), .dns-slot :deep(.el-input) {
	--el-input-bg-color: var(--input-bg);
	--el-input-border-color: var(--input-border);
	--el-input-focus-border-color: var(--accent);
}
.list-toolbar {
	min-width: 0;
	gap: 8px 14px;
	padding-bottom: 9px;
	border-bottom: 1px solid var(--panel-border);
	font-size: 11px;
}
.toolbar-main, .toolbar-actions, .toolbar-options, .toolbar-query {
	display: flex;
	align-items: center;
	min-width: 0;
	gap: 8px;
}
.toolbar-actions, .toolbar-query {
	flex: none;
}
.toolbar-options {
	flex: 1;
	justify-content: space-between;
	gap: 12px;
	padding-inline-start: 12px;
	border-inline-start: 1px solid var(--panel-border);
}
.list-toolbar .fill-fastest {
	--el-button-text-color: var(--success);
	--el-button-bg-color: color-mix(in srgb, var(--success) 8%, var(--panel-bg));
	--el-button-border-color: color-mix(in srgb, var(--success) 28%, var(--panel-border));
	--el-button-hover-text-color: var(--success);
	--el-button-hover-bg-color: color-mix(in srgb, var(--success) 15%, var(--panel-bg));
	--el-button-hover-border-color: var(--success);
	--el-button-active-text-color: var(--success);
	margin-left: 0;
}
.sort-control {
	flex: none;
	color: var(--text-secondary);
	white-space: nowrap;
}
.toolbar-feedback {
	display: grid;
	align-items: center;
	inline-size: clamp(92px, 16cqi, 144px);
	min-block-size: 1.5em;
	min-width: 0;
	text-align: end;
}
.progress-status {
	color: var(--accent);
	font-variant-numeric: tabular-nums;
	white-space: nowrap;
}
.dns-lists {
	display: flex;
	flex-direction: column;
	gap: var(--dns-column-gap);
	min-height: 0;
}
.dns-config-note, .dns-empty-list {
	margin: 0;
	color: var(--text-secondary);
	font-size: 11px;
}
.dns-empty-list {
	padding: 12px 6px;
}
.compact-regions { display: none; }
.dns-columns {
	flex: 1;
	display: grid;
	grid-template-columns: minmax(0, 1fr) var(--dns-column-gap) minmax(0, 1fr);
	grid-template-rows: auto minmax(0, 1fr);
	min-height: 0;
}
.shared-scroll {
	position: relative;
	grid-area: 2 / 2;
	border-radius: 4px;
	cursor: ns-resize;
	touch-action: none;
	user-select: none;
}
.shared-scroll::before, .shared-scroll::after {
	position: absolute;
	inset-inline-start: 50%;
	border-radius: 999px;
	opacity: 0;
	transform: translateX(-50%);
	transition: opacity 140ms ease;
	pointer-events: none;
	content: '';
}
.shared-scroll::before {
	inset-block: 4px;
	width: 2px;
	background: color-mix(in srgb, var(--text-secondary) 26%, transparent);
}
.shared-scroll::after {
	inset-block-start: 50%;
	width: 5px;
	height: min(26px, 70%);
	background: var(--text-secondary);
	transform: translate(-50%, -50%);
}
.shared-scroll:is(:hover, :focus-visible, .is-dragging)::before,
.shared-scroll:is(:hover, :focus-visible, .is-dragging)::after {
	opacity: 1;
}
.shared-scroll:focus-visible {
	outline: 2px solid var(--accent);
	outline-offset: -2px;
}
.shared-scroll.is-dragging::after {
	background: var(--accent);
}
@media (prefers-reduced-motion: reduce) {
	.shared-scroll::before, .shared-scroll::after { transition: none; }
}
.dns-column {
	--dns-result-width: 120px;
	--column-accent: var(--accent);
	display: grid;
	grid-area: 1 / 1 / -1;
	grid-template-rows: subgrid;
	min-height: 0;
	min-width: 0;
	padding: 8px var(--dns-column-inset) 0;
	border-radius: var(--radius-sm);
	background: color-mix(in srgb, var(--text-primary) 2%, transparent);
}
.dns-column.is-international {
	--column-accent: var(--success);
	grid-column: 3;
}
.column-header {
	display: grid;
	grid-template-columns: minmax(0, 1fr) auto;
	align-items: center;
	gap: 8px;
}
.column-header h2 {
	display: flex;
	align-items: center;
	gap: 7px;
	margin: 0;
	color: var(--text-primary);
	font-size: 15px;
	font-weight: 700;
	white-space: nowrap;
}
.column-header h2::before {
	flex: none;
	inline-size: 3px;
	block-size: 0.8em;
	border-radius: 999px;
	background: var(--column-accent);
	content: '';
}
.column-labels, .entry-address {
	display: grid;
	grid-template-columns: minmax(0, 1fr) auto var(--dns-result-width);
	align-items: center;
	column-gap: 5px;
}
.column-labels, .entry-heading, .entry-address {
	padding-inline-start: 6px;
}
.column-labels {
	grid-column: 1 / -1;
	min-height: 23px;
	border-bottom: 1px solid var(--panel-border);
	overflow: hidden;
	color: var(--text-secondary);
	font-size: 11px;
}
/* Keep the column labels aligned when only one list needs a scrollbar. */
.column-labels, .entry-list {
	padding-right: 4px;
	scrollbar-gutter: stable;
}
.entry-list {
	display: grid;
	align-content: start;
	min-height: 0;
	margin: 0;
	padding-top: 0;
	padding-bottom: 0;
	padding-left: 0;
	overflow-x: hidden;
	overflow-y: auto;
	overscroll-behavior: contain;
	list-style: none;
}
.entry-list::-webkit-scrollbar-button {
	display: none;
}
.entry-list::-webkit-scrollbar-track {
	margin-block: 3px;
}
.entry-list::-webkit-scrollbar-thumb {
	min-height: 24px;
	border: 2px solid transparent;
	border-radius: 999px;
	background: transparent;
	background-clip: padding-box;
}
:where(.dns-column:hover) > .entry-list::-webkit-scrollbar-thumb {
	background-color: color-mix(in srgb, var(--text-secondary) 40%, transparent);
}
.entry-list::-webkit-scrollbar-thumb:hover {
	background-color: color-mix(in srgb, var(--text-secondary) 65%, transparent);
}
.entry-list::-webkit-scrollbar-thumb:active {
	background-color: var(--accent);
}
.entry {
	display: grid;
	grid-auto-rows: minmax(var(--dns-address-height), auto);
	min-width: 0;
}
.entry:has(> .entry-heading) {
	grid-template-rows: 24px;
	padding-block-start: 5px;
}
.entry.ends-group {
	padding-block-end: 5px;
	border-bottom: 1px solid var(--panel-border);
}
.entry:last-child {
	border-bottom-color: transparent;
}
.entry-heading {
	min-width: 0;
	justify-content: space-between;
	padding-inline-end: 6px;
}
.entry-actions {
	display: flex;
	flex: none;
	align-items: center;
	gap: 6px;
}
.entry-actions > .el-button {
	margin: 0;
	font-size: 11px;
}
.entry-edit-button {
	display: flex;
	align-items: center;
	max-inline-size: 100%;
	min-inline-size: 24px;
	min-block-size: 24px;
	gap: 5px;
	padding: 0;
	border: 0;
	border-radius: 4px;
	background: transparent;
	color: inherit;
	font: inherit;
	text-align: start;
	cursor: pointer;
}
.entry-edit-button svg {
	flex: none;
	inline-size: 10px;
	block-size: 10px;
	color: color-mix(in srgb, var(--text-secondary) 84%, transparent);
}
.entry-edit-button:is(:hover:not(:disabled), :focus-visible) svg {
	color: var(--accent);
}
.entry-edit-button:is(:hover:not(:disabled), :focus-visible) .entry-edit-label {
	text-decoration: underline;
	text-decoration-thickness: 1px;
	text-underline-offset: 3px;
}
.entry-edit-button:focus-visible {
	outline: 2px solid var(--accent);
	outline-offset: 1px;
}
.entry-edit-button:disabled {
	cursor: default;
}
.entry-edit-button:disabled svg {
	opacity: 0.45;
}
.entry-title {
	display: flex;
	flex: 1;
	align-items: center;
	gap: 2px 7px;
	min-width: 0;
}
.entry-title h3 {
	min-inline-size: 0;
	margin: 0;
	color: color-mix(in srgb, var(--text-primary) 55%, var(--text-secondary));
	font-size: 12px;
	font-weight: 600;
}
.entry-title.is-custom h3 {
	color: var(--dns-custom-title-color);
}
.vendor {
	max-inline-size: 35%;
	color: var(--text-secondary);
	font-size: 10px;
}
.entry-address {
	min-width: 0;
	border-radius: 5px;
	font-size: 12px;
}
.entry-address.is-fastest {
	background: color-mix(in srgb, var(--success) 9%, transparent);
	box-shadow: inset 2px 0 var(--success);
}
.entry-address:hover, .entry-address:focus-within {
	background: var(--adapter-hover-bg);
}
.entry-address.is-selected {
	background: var(--accent-soft);
}
.address-choice {
	display: flex;
	align-items: center;
	gap: 6px;
	min-width: 0;
	height: 100%;
	overflow: hidden;
	padding: 0;
	border: 0;
	border-radius: inherit;
	background: transparent;
	color: var(--text-primary);
	font: inherit;
	text-align: left;
	white-space: nowrap;
	cursor: pointer;
}
.address-choice:focus-visible {
	outline: 2px solid var(--accent);
	outline-offset: -2px;
}
.address-choice code, .address-role {
	overflow: hidden;
	text-overflow: ellipsis;
}
.address-choice code {
	flex-shrink: 0;
	line-height: 1;
}
.address-actions {
	display: flex;
	align-items: center;
	flex: none;
	gap: 6px;
	white-space: nowrap;
}
.address-actions > .el-button {
	font-size: 11px;
}
.address-indicator {
	display: grid;
	place-items: center;
	width: 11px;
	height: 11px;
	border: 1px solid color-mix(in srgb, var(--text-secondary) 55%, var(--input-border));
	border-radius: 50%;
	flex: none;
	transform: translateY(1px);
}
.address-choice[aria-pressed="true"] .address-indicator {
	border-color: var(--accent);
}
.address-choice[aria-pressed="true"] .address-indicator::after {
	content: '';
	width: 5px;
	height: 5px;
	border-radius: 50%;
	background: var(--accent);
}
.address-role {
	color: var(--accent);
	font-size: 10px;
	line-height: 1;
}
code { font: inherit; font-variant-numeric: tabular-nums; }
.metric-pair {
	display: grid;
	grid-template-columns: repeat(2, minmax(0, 1fr)) var(--dns-timeout-width, 28px);
	align-items: center;
	column-gap: 2px;
	font-variant-numeric: tabular-nums;
	text-align: center;
}
.metric-unit {
	color: var(--text-secondary);
	font-size: 10px;
	font-weight: 400;
}
.latency {
	grid-area: 1 / 1;
	color: var(--text-secondary);
	font-weight: 400;
	overflow-wrap: anywhere;
}
.column-metrics {
	grid-column: 3;
}
.column-labels .column-metrics {
	white-space: nowrap;
}
.entry-metric {
	line-height: 1.2;
}
.baseline-metric {
	grid-template-rows: var(--dns-overview-row-height) auto;
	font-size: 11px;
}
.latency-spread, .latency-note {
	color: var(--text-secondary);
}
.latency-spread {
	grid-area: 1 / 2;
}
.latency-note {
	grid-row: 2;
	grid-column: 1 / -1;
	font-size: 10px;
	line-height: 1.2;
	overflow-wrap: anywhere;
}
.latency:is(.running, .error) {
	grid-column: 1 / 3;
}
.latency.ok {
	color: var(--success);
	font-weight: 600;
}
.is-partial .latency,
.is-partial .latency-note { color: var(--update-accent); }
.latency.error { color: var(--danger); }
.latency.running { color: var(--accent); }
.timeout-count {
	grid-area: 1 / 3;
	color: var(--text-secondary);
	white-space: nowrap;
}
.timeout-count.has-timeouts {
	color: color-mix(in srgb, var(--update-accent) 65%, var(--text-primary));
}
.latency.idle, .latency.idle ~ :is(.latency-spread, .timeout-count) {
	color: color-mix(in srgb, var(--text-secondary) 82%, transparent);
}

.custom-form {
	display: grid;
	grid-template-columns: repeat(2, minmax(0, 1fr));
	gap: 12px;
}
.custom-form-region, .custom-form-error {
	grid-column: 1 / -1;
}
.custom-form > .field {
	align-content: start;
}
.field-error {
	margin: 0;
	color: var(--state-live);
	font-size: 11px;
}
:global(.dns-edit-dialog.el-dialog) {
	max-width: calc(100vw - 32px);
	border: 1px solid var(--panel-border);
	border-radius: var(--radius);
}
:global(.dns-confirm-box.el-message-box) {
	width: 300px;
	max-width: calc(100vw - 32px);
	padding: 14px 16px 12px;
	border: 1px solid var(--panel-border);
	border-radius: var(--radius-sm);
	box-shadow: 0 16px 44px rgba(0, 0, 0, 0.22);
}
:global(.dns-confirm-box .el-message-box__header) {
	margin: 0 0 8px;
	padding: 0;
}
:global(.dns-confirm-box .el-message-box__title) {
	font-size: 13px;
	font-weight: 600;
	color: var(--text-primary);
}
:global(.dns-confirm-box .el-message-box__status) {
	width: 18px;
	height: 18px;
	font-size: 12px;
	margin-top: 1px;
}
:global(.dns-confirm-box .el-message-box__close) {
	font-size: 14px;
}
:global(.dns-confirm-box .el-message-box__content) {
	padding: 0;
	font-size: 12px;
	color: var(--text-secondary);
}
:global(.dns-confirm-box .el-message-box__message) {
	font-size: 12px;
	line-height: 1.5;
}
:global(.dns-confirm-box .el-message-box__btns) {
	display: flex;
	justify-content: flex-end;
	gap: 8px;
	margin-top: 14px;
	padding: 0;
}
:global(.dns-confirm-box .el-message-box__btns .el-button) {
	margin-left: 0;
	height: 28px;
	padding: 0 12px;
	font-size: 12px;
}
:global(.dns-confirm-box .el-message-box__btns .el-button + .el-button) {
	margin-left: 0;
}
@container (max-width: 744px) {
	.dns-columns { grid-template-columns: minmax(0, 1fr); }
	.compact-regions { display: inline-flex; }
	.dns-column.is-international { grid-column: 1; }
	.dns-column.compact-hidden, .shared-scroll { display: none; }
}
@container (max-width: 650px) {
	.list-toolbar {
		flex-direction: column;
		align-items: stretch;
	}
	.toolbar-feedback {
		flex: 1;
		inline-size: auto;
	}
	.toolbar-options {
		padding-inline-start: 0;
		border-inline-start: 0;
	}
	.overview-grid {
		grid-template-columns: minmax(0, 1fr);
		grid-template-rows: auto;
		row-gap: 0;
	}
	.baseline, .configure {
		grid-area: auto;
		grid-template-rows: none;
		padding-inline: 0;
	}
	.configure {
		border-block-start: 1px solid var(--dns-overview-divider);
		border-inline-start: 0;
	}
}
@container (max-width: 480px) {
	.adapter-description { display: none; }
}
@container (max-width: 420px) {
	.dns-column { --dns-result-width: 110px; }
}
@media (max-width: 400px) {
	.custom-form { grid-template-columns: minmax(0, 1fr); }
}
</style>
