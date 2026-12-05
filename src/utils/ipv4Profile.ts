import type { AdapterInfo, IpProfile, Ipv4Entry } from '@/types';

const ipv4Pattern = /^(\d{1,3}\.){3}\d{1,3}$/;

export function validIpv4(value: string): boolean {
	return ipv4Pattern.test(value)
		&& value.split('.').every((part) => String(Number(part)) === part && Number(part) <= 255);
}

export function validIpv4Mask(value: string): boolean {
	return validIpv4(value) && /^1*0*$/.test(
		value.split('.').map((part) => Number(part).toString(2).padStart(8, '0')).join(''),
	);
}

function splitList(value: string): string[] {
	return value.trim().split(/\s*[,，、;；]\s*|\s+/);
}

export function ipv4DraftRows(ip: string, mask: string): Ipv4Entry[] {
	const ips = splitList(ip);
	const masks = splitList(mask);
	return Array.from({ length: Math.max(ips.length, masks.length) }, (_, index) => ({
		ip: ips[index] ?? '',
		mask: masks.length === 1 ? masks[0] : masks[index] ?? '',
	}));
}

export function adapterIpv4Rows(adapter?: AdapterInfo | null): Ipv4Entry[] {
	if (!adapter) return [];
	return adapter.advanced_ipv4?.addresses.length
		? adapter.advanced_ipv4.addresses
		: adapter.ipv4.map((ip, index) => ({ ip, mask: adapter.subnet_mask[index] ?? '' }));
}

export type Ipv4Addresses = Ipv4Entry & { extra_ips: Ipv4Entry[] };

export type Ipv4ListResult =
	| { ok: true; addresses: Ipv4Addresses }
	| { ok: false; field: 'ip' | 'mask'; message: string; index?: number };

export function parseIpv4Addresses(ip: string, mask: string): Ipv4ListResult {
	if (!ip.trim()) return { ok: false, field: 'ip', message: '请填写 IPv4 地址' };
	const ips = splitList(ip);
	const seen = new Set<string>();
	for (const [index, address] of ips.entries()) {
		if (!validIpv4(address)) return { ok: false, field: 'ip', index, message: `第 ${index + 1} 个 IPv4 地址无效` };
		if (seen.has(address)) return { ok: false, field: 'ip', index, message: `第 ${index + 1} 个 IPv4 地址重复` };
		seen.add(address);
	}

	if (!mask.trim()) return { ok: false, field: 'mask', message: '请填写子网掩码' };
	const masks = splitList(mask);
	if (masks.length !== 1 && masks.length !== ips.length) {
		return {
			ok: false,
			field: 'mask',
			message: ips.length === 1 ? '一个 IPv4 地址只能对应一个掩码' : `请填 1 个共用掩码，或按顺序填 ${ips.length} 个掩码`,
		};
	}
	const invalidMask = masks.findIndex((value) => !validIpv4Mask(value));
	if (invalidMask !== -1) return { ok: false, field: 'mask', index: invalidMask, message: `第 ${invalidMask + 1} 个子网掩码无效` };

	return {
		ok: true,
		addresses: {
			ip: ips[0],
			mask: masks[0],
			extra_ips: ips.slice(1).map((address, index) => ({ ip: address, mask: masks[index + 1] ?? masks[0] })),
		},
	};
}

export function ipv4AddressFields(entries: Ipv4Entry[]): Ipv4Entry {
	// 有地址或掩码缺失时保留空项的位置，避免误用其他地址的掩码。
	const separator = entries.some(({ ip, mask }) => !ip.trim() || !mask.trim()) ? '、' : '\n';
	return {
		ip: entries.map((entry) => entry.ip).join(separator),
		mask: entries.map((entry) => entry.mask).join(separator),
	};
}

export function profileAddressFields(profile: IpProfile): Ipv4Entry {
	const ip = profile.ip ?? '';
	const mask = profile.mask ?? '';
	// 旧版可能把列表写进主字段，同时误存当前网卡的附加 IP。明确录入的列表优先。
	if (splitList(ip).length > 1 || splitList(mask).length > 1) return { ip, mask };
	return ipv4AddressFields([{ ip, mask }, ...(profile.extra_ips ?? [])]);
}

export function readProfileAddresses(profile: IpProfile): Ipv4ListResult {
	const { ip, mask } = profileAddressFields(profile);
	return parseIpv4Addresses(ip, mask);
}
