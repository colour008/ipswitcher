<script setup lang="ts">
import { computed } from 'vue';
import CompactTooltip from './CompactTooltip.vue';
import type { AdapterInfo } from '@/types';

const props = defineProps<{ adapter: AdapterInfo | null; compactTip?: boolean }>();

const adapterKind = computed(() => {
	const identity = `${props.adapter?.name ?? ''} ${props.adapter?.description ?? ''}`.toLowerCase();
	if (/bluetooth|蓝牙|personal area network|\bpan\b/.test(identity)) {
		return { kind: 'bluetooth', label: '蓝牙网络' };
	}
	if (/wi-?fi|wlan|wireless|802\.11|无线网络|无线网卡/.test(identity)) {
		return { kind: 'wifi', label: '无线网络' };
	}
	if (/cellular|mobile broadband|wwan|\b(?:4g|5g|lte|nr)\b|蜂窝网络|移动宽带/.test(identity)) {
		return { kind: 'cellular', label: '移动网络' };
	}
	if (/rndis|usb tether|usb network|网络共享|usb 网卡/.test(identity)) {
		return { kind: 'usb', label: 'USB 网络' };
	}
	if (/virtual|vmnet|hyper-v|\bvethernet\b|\btap\b|\btun\b|vpn|wireguard|openvpn|zerotier|tailscale|loopback|docker|wsl|虚拟网卡|虚拟以太网|隧道/.test(identity)) {
		return { kind: 'virtual', label: '虚拟网络' };
	}
	if (/ethernet|有线|以太网|local area connection|\blan\b|\d+(?:\.\d+)?\s*gbe\b|\bgigabit\b|fast ethernet|realtek/.test(identity)) {
		return { kind: 'wired', label: '有线网络' };
	}
	if (/\busb\b/.test(identity)) {
		return { kind: 'usb', label: 'USB 网络' };
	}
	return { kind: 'default', label: '网络设备' };
});
</script>

<template>
	<CompactTooltip :text="compactTip ? adapterKind.label : undefined">
		<span
			class="adapter-kind-icon"
			:class="['kind-' + adapterKind.kind, { 'is-disconnected': adapter?.status !== 'connected' }]"
			role="img"
			:title="compactTip ? undefined : adapterKind.label"
			:aria-label="adapterKind.label">
			<svg v-if="adapterKind.kind === 'wired'" viewBox="0 0 24 24" aria-hidden="true">
				<rect x="4" y="4" width="16" height="16" rx="3" />
				<path d="M8 4v5m4-5v5m4-5v5M4 11h16M9 15h.01M12 15h.01M15 15h.01" />
			</svg>
			<svg v-else-if="adapterKind.kind === 'wifi'" viewBox="0 0 24 24" aria-hidden="true">
				<path d="M4.5 9a12 12 0 0 1 15 0M7.5 12a7.5 7.5 0 0 1 9 0M10.5 15a3 3 0 0 1 3 0" />
				<circle cx="12" cy="18" r="1" />
			</svg>
			<svg v-else-if="adapterKind.kind === 'bluetooth'" viewBox="0 0 24 24" aria-hidden="true">
				<path d="m7 7 10 10-5 4V3l5 4L7 17" />
			</svg>
			<svg v-else-if="adapterKind.kind === 'cellular'" viewBox="0 0 24 24" aria-hidden="true">
				<path d="M4 20v-4m5 4v-7m5 7V9m5 11V4" />
			</svg>
			<svg v-else-if="adapterKind.kind === 'usb'" viewBox="0 0 24 24" aria-hidden="true">
				<path d="M12 21V5m0 0L8.5 8.5M12 5l3.5 3.5M12 13l-4 4m4-4 4 4" />
				<circle cx="12" cy="3" r="1.5" />
				<rect x="14.5" y="16" width="3" height="3" rx=".5" />
				<circle cx="7" cy="18" r="1.5" />
			</svg>
			<svg v-else-if="adapterKind.kind === 'virtual'" viewBox="0 0 24 24" aria-hidden="true">
				<rect x="4" y="4" width="16" height="6" rx="2" />
				<rect x="4" y="14" width="16" height="6" rx="2" />
				<path d="M8 7h.01M8 17h.01M12 10v4" />
			</svg>
			<svg v-else viewBox="0 0 24 24" aria-hidden="true">
				<circle cx="12" cy="12" r="3" />
				<circle cx="5" cy="6" r="1.5" />
				<circle cx="19" cy="6" r="1.5" />
				<circle cx="5" cy="18" r="1.5" />
				<circle cx="19" cy="18" r="1.5" />
				<path d="m9.5 10-3-3m8 3 3-3m-8 7-3 3m8-3 3 3" />
			</svg>
		</span>
	</CompactTooltip>
</template>

<style scoped>
.adapter-kind-icon {
	display: inline-grid;
	place-items: center;
	width: 17px;
	height: 17px;
	flex: none;
}
.adapter-kind-icon svg {
	width: 100%;
	height: 100%;
	fill: none;
	stroke: currentColor;
	stroke-width: 1.8;
	stroke-linecap: round;
	stroke-linejoin: round;
}
.kind-wired {
	color: #169b63;
}
.kind-wifi {
	color: #3478e5;
}
.kind-bluetooth {
	color: #7756d8;
}
.kind-cellular {
	color: #0b91b2;
}
.kind-usb {
	color: #138e9e;
}
.kind-virtual {
	color: #8862d7;
}
.kind-default {
	color: var(--text-secondary);
}
.is-disconnected {
	opacity: 0.55;
}
</style>
