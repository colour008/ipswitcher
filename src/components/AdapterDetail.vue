<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, useId, watch } from 'vue';
import { ElMessage, ElMessageBox, type TooltipInstance } from 'element-plus';
import AdapterKindIcon from './AdapterKindIcon.vue';
import AddressRollValue from './AddressRollValue.vue';
import CompactTooltip from './CompactTooltip.vue';
import ProtocolSwitch from './ProtocolSwitch.vue';
import { useAddressRotation } from '@/composables/useAddressRotation';
import { useBubbleIndicator } from '@/composables/useBubbleIndicator';
import {
  applyDhcp,
  applyDns,
  applyStatic,
  addIpv4Address,
  deleteIpv4Address,
  editIpv4Address,
  addGateway,
  editGateway,
  deleteGateway,
  setInterfaceMetric,
  elevateAction,
  saveConfig,
  emitConfigChanged,
} from '@/api/ipc';
import {
  appConfig,
  currentAdapter,
  refreshAdapters,
  scheduleDelayedRefresh,
} from '@/composables/useStore';
import type { GatewayEntry, IpProfile, Ipv4Entry, PendingAction, StaticInput } from '@/types';
import {
  adapterIpv4Rows,
  ipv4AddressFields,
  ipv4DraftRows,
  parseIpv4Addresses,
  profileAddressFields,
  readProfileAddresses,
  validIpv4 as validAdvIpv4,
  validIpv4Mask,
  type Ipv4Addresses,
  type Ipv4ListResult,
} from '@/utils/ipv4Profile';
import { ArrowDown, ArrowUp, DocumentCopy, Operation, Plus } from '@element-plus/icons-vue';

const mode = ref<'dhcp' | 'static'>('dhcp');
const form = reactive({ gateway: '', dns1: '', dns2: '' });
const formAddressRows = ref<Ipv4Entry[]>([{ ip: '', mask: '' }]);
const formAddressIndex = ref(0);
const activeFormAddress = computed(() => formAddressRows.value[formAddressIndex.value]);
const addressFieldLabels = { ip: 'IP 地址', mask: '子网掩码' } as const;
const addressList = ref<HTMLElement | null>(null);
const addressListExpanded = ref(false);
const addressListDraft = ref<Ipv4Entry | null>(null);
const visibleAddressFields = computed(() => addressListExpanded.value && addressListDraft.value
    ? addressListDraft.value : activeFormAddress.value);
let addressPointerDown = false;
const outgoingAddress = ref<Ipv4Entry | null>(null);
let addressFlip = 0;
let addressAnimations: Animation[] = [];
const dnsOnly = reactive({ dns1: '', dns2: '' });
const applying = ref(false);
const profileId = ref('');
const editVisible = ref(false);
const editProfileId = ref('');
const creatingProfile = ref(false);
const editForm = reactive({
  name: '',
  mode: 'dhcp' as 'dhcp' | 'static',
  ip: '',
  mask: '',
  gateway: '',
  dns1: '',
  dns2: '',
});

type ProfileRouting = Pick<StaticInput, 'extra_gateways' | 'auto_metric' | 'interface_metric'>;
const pendingRouting = ref<ProfileRouting>({});
const editRouting = ref<ProfileRouting>({});
const showStaticErrors = ref(false);
const showProfileErrors = ref(false);
const savingProfile = ref(false);
const profileFieldsId = useId();

const staticAddressFields = computed(() => addressListDraft.value ?? ipv4AddressFields(formAddressRows.value));
const staticAddresses = computed(() => parseIpv4Addresses(staticAddressFields.value.ip, staticAddressFields.value.mask));
const profileAddresses = computed(() => parseIpv4Addresses(editForm.ip, editForm.mask));
const profileCards = computed(() => appConfig.value.profiles.map((profile) => ({ profile, ...profileSummary(profile) })));
const profilePreviewTips = ref<TooltipInstance[]>([]);
const {
  containerRef: profileListRef,
  indicatorRef: indicatorEl,
  refresh: syncProfileIndicator,
} = useBubbleIndicator({
  direction: 'vertical',
  activeSelector: '.profile-item.active',
  watchSources: () => [profileId.value, appConfig.value.profiles],
});
const ipv4ListHint = '多项用顿号、逗号或换行分隔。掩码可共用一个，或按 IP 顺序填写。';
const nameTouched = ref(false);
const defaultName = computed(() => suggestedProfileName(editForm.mode, profileAddresses.value));

function suggestedProfileName(currentMode: 'dhcp' | 'static', result: Ipv4ListResult): string {
  if (currentMode === 'dhcp') return 'DHCP';
  if (!result.ok) return '固定 IP';
  const { ip, extra_ips } = result.addresses;
  return extra_ips.length ? `固定 IP ${ip} +${extra_ips.length}` : `固定 IP ${ip}`;
}

function profileRouting(profile: IpProfile): ProfileRouting {
  return {
    extra_gateways: profile.extra_gateways,
    auto_metric: profile.auto_metric,
    interface_metric: profile.interface_metric,
  };
}

function staticSettings(fields: typeof form, addresses: Ipv4Addresses, routing: ProfileRouting): Omit<StaticInput, 'name'> {
  const gateway = fields.gateway.trim() || null;
  return {
    ...routing,
    ...addresses,
    gateway,
    dns1: fields.dns1.trim() || null,
    dns2: fields.dns2.trim() || null,
    extra_gateways: routing.extra_gateways?.filter((entry) => entry.gateway !== gateway),
  };
}

function addressFieldError(result: Ipv4ListResult, field: 'ip' | 'mask', show: boolean, index?: number): string {
  return show && !result.ok && result.field === field
  && (index === undefined || result.index === undefined || result.index === index)
      ? result.message : '';
}

async function focusAddressError(result: Extract<Ipv4ListResult, { ok: false }>, scope: 'static' | 'profile') {
  if (scope === 'static' && !addressListExpanded.value && result.index !== undefined) {
    cancelAddressFlip();
    formAddressIndex.value = Math.min(result.index, formAddressRows.value.length - 1);
  }
  await nextTick();
  document.getElementById(`${profileFieldsId}-${scope}-${result.field}`)?.focus();
}

function replaceAddressRows(rows: Ipv4Entry[], resetIndex: boolean) {
  formAddressRows.value = rows.length ? rows.map((entry) => ({ ...entry })) : [{ ip: '', mask: '' }];
  formAddressIndex.value = resetIndex ? 0 : Math.min(formAddressIndex.value, formAddressRows.value.length - 1);
}

function setStaticRows(rows: Ipv4Entry[], resetIndex = true) {
  cancelAddressFlip();
  addressListExpanded.value = false;
  addressListDraft.value = null;
  replaceAddressRows(rows, resetIndex);
}

async function expandAddressList(field: keyof Ipv4Entry, event: FocusEvent) {
  if (addressListExpanded.value) return;
  cancelAddressFlip();
  const input = event.target;
  const visibleValue = activeFormAddress.value[field];
  addressListDraft.value ??= ipv4AddressFields(formAddressRows.value);
  addressListExpanded.value = true;
  if (addressListDraft.value[field] === visibleValue || !(input instanceof HTMLTextAreaElement)) return;

  const entries = [...addressListDraft.value[field].matchAll(/[^\s,，、;；]+/g)];
  const entry = entries[formAddressIndex.value] ?? entries[entries.length - 1];
  await nextTick();
  if (document.activeElement === input && entry) {
    const end = (entry.index ?? 0) + entry[0].length;
    input.setSelectionRange(end, end);
  }
}

function collapseAddressList() {
  if (!addressListExpanded.value || !addressListDraft.value) return;
  const { ip, mask } = addressListDraft.value;
  replaceAddressRows(ipv4DraftRows(ip, mask), false);
  addressListExpanded.value = false;
}

function onAddressFocusout(event: FocusEvent) {
  if (addressPointerDown) return;
  if (event.relatedTarget instanceof Node && addressList.value?.contains(event.relatedTarget)) return;
  collapseAddressList();
}

watch(addressListExpanded, (expanded, _, onCleanup) => {
  if (!expanded) return;
  let collapseTimer: number | undefined;
  let startedInAddressWhitespace = false;
  const trackPointerDown = (event: PointerEvent) => {
    addressPointerDown = true;
    const target = event.target;
    startedInAddressWhitespace = target instanceof Element && !!addressList.value?.contains(target)
        && !target.closest('.address-input-shell, label');
  };
  const trackPointerEnd = () => {
    addressPointerDown = false;
    const clickedWhitespace = startedInAddressWhitespace;
    startedInAddressWhitespace = false;
    window.clearTimeout(collapseTimer);
    // Wait for the click before shifting controls below the address fields.
    collapseTimer = window.setTimeout(() => {
      const focused = document.activeElement;
      if (clickedWhitespace && focused instanceof HTMLElement && addressList.value?.contains(focused)) {
        focused.blur();
      }
      if (!addressList.value?.contains(document.activeElement)) collapseAddressList();
    });
  };
  window.addEventListener('pointerdown', trackPointerDown, true);
  window.addEventListener('pointerup', trackPointerEnd, true);
  window.addEventListener('pointercancel', trackPointerEnd, true);
  onCleanup(() => {
    addressPointerDown = false;
    window.clearTimeout(collapseTimer);
    window.removeEventListener('pointerdown', trackPointerDown, true);
    window.removeEventListener('pointerup', trackPointerEnd, true);
    window.removeEventListener('pointercancel', trackPointerEnd, true);
  });
});

function cancelAddressFlip() {
  addressFlip += 1;
  for (const animation of addressAnimations) animation.cancel();
  addressAnimations = [];
  outgoingAddress.value = null;
}

async function stepStaticAddress(direction: -1 | 1) {
  const count = formAddressRows.value.length;
  if (count <= 1) return;
  cancelAddressFlip();
  const animate = !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (animate) outgoingAddress.value = { ...activeFormAddress.value };
  formAddressIndex.value = (formAddressIndex.value + direction + count) % count;
  if (!animate) return;

  const flip = addressFlip;
  await nextTick();
  if (flip !== addressFlip) return;
  const distance = direction * 100;
  const timing = { duration: 230, easing: 'cubic-bezier(0.22, 0.72, 0.32, 1)', fill: 'both' } as const;
  for (const field of Object.keys(addressFieldLabels)) {
    const incoming = document.getElementById(`${profileFieldsId}-static-${field}`);
    const outgoing = document.getElementById(`${profileFieldsId}-outgoing-${field}`);
    if (!incoming || !outgoing) continue;
    addressAnimations.push(
        incoming.animate([
          { transform: `translateY(${distance}%)`, opacity: 0 },
          { transform: 'translateY(0)', opacity: 1 },
        ], timing),
        outgoing.animate([
          { transform: 'translateY(0)', opacity: 1 },
          { transform: `translateY(${-distance}%)`, opacity: 0 },
        ], timing),
    );
  }
  await Promise.allSettled(addressAnimations.map((animation) => animation.finished));
  if (flip === addressFlip) cancelAddressFlip();
}

onUnmounted(cancelAddressFlip);

const adapter = computed(() => currentAdapter());

// ===== 高级 IP 设置（多地址增删改）=====
const advVisible = ref(false);
const activeAdvancedEditor = ref<'ipv4' | 'gateway' | null>(null);
const advList = ref<Ipv4Entry[]>([]);
const advEditor = ref<Ipv4Entry | 'add' | null>(null);
const advEditorOpen = computed(() => activeAdvancedEditor.value === 'ipv4');
const advAdding = computed(() => advEditorOpen.value && advEditor.value === 'add');
const advEditing = computed(() => advEditor.value && advEditor.value !== 'add' ? advEditor.value.ip : null);
const advForm = reactive({ ip: '', mask: '' });
const advFields = { ip: 'IPv4 地址', mask: '子网掩码' } as const;
const advExamples = { ip: '192.168.1.100', mask: '255.255.255.0' };
const advUnchanged = computed(() => {
  const entry = advEditor.value;
  return entry !== null && entry !== 'add' && entry.ip === advForm.ip && entry.mask === advForm.mask;
});
const advShowErrors = ref(false);
const advBusy = ref(false);
const advFormId = useId();
const advErrors = computed(() => {
  const { ip, mask } = advForm;
  const duplicate = advList.value.some((entry) => entry.ip === ip && entry.ip !== advEditing.value);
  return {
    ip: !ip ? '请输入 IPv4 地址' : !validAdvIpv4(ip) ? '请输入有效的 IPv4 地址' : duplicate ? '该 IP 地址已存在' : '',
    mask: !mask ? '请输入子网掩码' : !validIpv4Mask(mask) ? '请输入有效的子网掩码' : '',
  };
});

// ===== 默认网关（多网关 + 网关跃点）=====
const gwList = ref<GatewayEntry[]>([]);
const gwEditor = ref<GatewayEntry | 'add' | null>(null);
const gwEditorOpen = computed(() => activeAdvancedEditor.value === 'gateway');
const gwAdding = computed(() => gwEditorOpen.value && gwEditor.value === 'add');
const gwEditing = computed(() => gwEditor.value === 'add' ? null : gwEditor.value);
const gwForm = reactive({ gateway: '', autoMetric: true, metric: '' });
const gwShowErrors = ref(false);
const gwMetric = computed(() => gwForm.autoMetric ? null : metricManualNumSafe(gwForm.metric));
const gwUnchanged = computed(() => {
  const entry = gwEditing.value;
  if (!entry || entry.gateway !== gwForm.gateway) return false;
  return gwForm.autoMetric ? !entry.metric : gwMetric.value !== null && gwMetric.value === entry.metric;
});
const gwErrors = computed(() => {
  const gateway = gwForm.gateway;
  const duplicate = gateway !== gwEditing.value?.gateway && gwList.value.some((entry) => entry.gateway === gateway);
  return {
    gateway: !gateway
        ? '请输入默认网关地址'
        : !validAdvIpv4(gateway)
            ? '请输入有效的网关地址'
            : duplicate
                ? '该网关已存在'
                : '',
    metric: !gwForm.autoMetric && gwMetric.value === null ? '请输入 1 ~ 9999 的跃点数' : '',
  };
});

// ===== 接口跃点（自动 / 手动）=====
const metricAuto = ref(true);
const metricManual = ref('');
const metricShowErrors = ref(false);
const metricManualNum = computed(() => {
  const n = Number(metricManual.value.trim());
  return metricManual.value.trim() !== '' && Number.isInteger(n) && n >= 1 && n <= 9999 ? n : null;
});

function openAdvanced() {
  const a = adapter.value;
  if (!a) {
    ElMessage.warning('请先选择网卡');
    return;
  }
  const adv = a.advanced_ipv4;
  advList.value = (adv?.addresses ?? []).map((x) => ({ ...x }));
  gwList.value = (adv?.gateways ?? []).map((x) => ({ ...x }));
  metricAuto.value = adv?.auto_metric ?? true;
  metricManual.value = adv?.interface_metric != null ? String(adv.interface_metric) : '';
  metricShowErrors.value = false;
  resetAdvForm();
  resetGwForm();
  advVisible.value = true;
}

function resetAdvForm() {
  if (advEditorOpen.value) activeAdvancedEditor.value = null;
  advEditor.value = null;
}

async function openAdvEditor(entry: Ipv4Entry | 'add') {
  if (advBusy.value) return;
  const address = entry === 'add' ? null : entry.ip;
  if (!advEditor.value || advEditing.value !== address) {
    advEditor.value = entry;
    advShowErrors.value = false;
    Object.assign(advForm, entry === 'add' ? { ip: '', mask: '' } : { ip: entry.ip, mask: entry.mask });
  }
  activeAdvancedEditor.value = 'ipv4';
  await nextTick();
  focusAdvancedInput('ip', entry !== 'add');
}

function cancelAdvEditor() {
  if (advBusy.value) return;
  const address = advEditing.value;
  resetAdvForm();
  void focusAdvancedAction('ip', address);
}

function advancedInputId(field: string, inline: boolean) {
  return `${advFormId}-${inline ? 'row-' : ''}${field}`;
}

function focusAdvancedInput(field: string, inline: boolean) {
  const input = document.getElementById(advancedInputId(field, inline));
  if (input instanceof HTMLInputElement) {
    input.focus({ preventScroll: !inline });
    input.setSelectionRange(input.value.length, input.value.length);
  }
}

async function focusAdvancedAction(kind: 'ip' | 'gw', address?: string | null) {
  await nextTick();
  if (!advVisible.value || activeAdvancedEditor.value) return;
  const add = document.getElementById(`${advFormId}-add${kind === 'gw' ? '-gw' : ''}`);
  const edit = address && document.getElementById(`${advFormId}-edit-${kind}-${address}`);
  (edit || add)?.focus({ preventScroll: true });
}

function onAdvancedRowKeydown(event: KeyboardEvent, save: () => Promise<void>, cancel: () => void) {
  if (event.isComposing) return;
  if (event.key === 'Escape') {
    event.preventDefault();
    event.stopPropagation();
    cancel();
  } else if (event.key === 'Enter' && event.target instanceof HTMLInputElement && event.target.type === 'text') {
    event.preventDefault();
    void save();
  }
}

function deactivateAdvancedEditor(editor: Element) {
  editor.setAttribute('inert', '');
}

function showFocusedAdvancedField(editor: Element) {
  const field = document.activeElement;
  if (field && editor.contains(field)) {
    field.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }
}

async function fillAdvExample(field: keyof typeof advExamples) {
  if (advBusy.value || advForm[field]) return;
  const example = advExamples[field];
  advForm[field] = example;
  await nextTick();
  const input = document.getElementById(`${advFormId}-${field}`);
  if (input instanceof HTMLInputElement && input === document.activeElement) {
    input.setSelectionRange(example.length, example.length);
  }
}


async function handleAdvError(e: unknown, action: PendingAction) {
  const msg = typeof e === 'string' ? e : String(e);
  if (msg === 'ELEVATION_REQUIRED') {
    await elevateAction(action);
    ElMessage.info('已提交提权执行，请查看弹出的提示框');
    scheduleDelayedRefresh();
  } else {
    ElMessage.error(msg || '操作失败');
  }
}

async function saveAddress() {
  const a = adapter.value;
  if (!a || !advEditorOpen.value || advBusy.value || advUnchanged.value) return;
  const invalidField = advErrors.value.ip ? 'ip' : advErrors.value.mask ? 'mask' : null;
  if (invalidField) {
    advShowErrors.value = true;
    document.getElementById(advancedInputId(invalidField, Boolean(advEditing.value)))?.focus();
    return;
  }
  const { ip, mask } = advForm;
  const oldIp = advEditing.value;
  advBusy.value = true;
  try {
    if (oldIp) {
      await editIpv4Address(a.name, oldIp, ip, mask);
      ElMessage.success('IP 地址已修改');
    } else {
      await addIpv4Address(a.name, ip, mask);
      ElMessage.success('IP 地址已添加');
    }
    resetAdvForm();
    await refreshAdapters();
    scheduleDelayedRefresh();
  } catch (e) {
    const action: PendingAction = oldIp
        ? { kind: 'EditAddress', name: a.name, old_ip: oldIp, new_ip: ip, mask }
        : { kind: 'AddAddress', name: a.name, ip, mask };
    await handleAdvError(e, action);
  } finally {
    advBusy.value = false;
    if (!advEditor.value) void focusAdvancedAction('ip', oldIp ? ip : null);
  }
}

async function removeAddress(entry: Ipv4Entry) {
  const a = adapter.value;
  if (!a || advBusy.value) return;
  if (advList.value.length <= 1) {
    ElMessage.warning('至少保留一个 IPv4 地址；如需移除请切换为 DHCP');
    return;
  }
  try {
    await ElMessageBox.confirm(`确定删除 IP 地址 ${entry.ip} 吗？`, '删除 IP 地址', {
      type: 'warning',
      confirmButtonType: 'danger',
      confirmButtonText: '删除',
      cancelButtonText: '取消',
      autofocus: false,
    });
  } catch {
    return;
  }
  if (advBusy.value || adapter.value?.name !== a.name || advList.value.length <= 1) return;
  advBusy.value = true;
  try {
    await deleteIpv4Address(a.name, entry.ip);
    ElMessage.success('IP 地址已删除');
    if (advEditing.value === entry.ip) resetAdvForm();
    await refreshAdapters();
    scheduleDelayedRefresh();
  } catch (e) {
    await handleAdvError(e, { kind: 'DeleteAddress', name: a.name, ip: entry.ip });
  } finally {
    advBusy.value = false;
  }
}

async function openGwEditor(entry: GatewayEntry | 'add') {
  if (advBusy.value) return;
  const gateway = entry === 'add' ? '' : entry.gateway;
  if (!gwEditor.value || (gwEditing.value?.gateway ?? '') !== gateway) {
    gwEditor.value = entry;
    gwShowErrors.value = false;
    const metric = entry === 'add' ? null : entry.metric || null;
    gwForm.gateway = gateway;
    gwForm.autoMetric = metric === null;
    gwForm.metric = metric === null ? '' : String(metric);
  }
  activeAdvancedEditor.value = 'gateway';
  await nextTick();
  focusAdvancedInput('gw', entry !== 'add');
}

function resetGwForm() {
  if (gwEditorOpen.value) activeAdvancedEditor.value = null;
  gwEditor.value = null;
  gwShowErrors.value = false;
  gwForm.gateway = '';
  gwForm.autoMetric = true;
  gwForm.metric = '';
}

function cancelGwEditor() {
  if (advBusy.value) return;
  const gateway = gwEditing.value?.gateway;
  resetGwForm();
  void focusAdvancedAction('gw', gateway);
}

async function saveGateway() {
  const a = adapter.value;
  if (!a || !gwEditorOpen.value || advBusy.value || gwUnchanged.value) return;
  const invalidField = gwErrors.value.gateway ? 'gw' : gwErrors.value.metric ? 'gw-metric' : null;
  if (invalidField) {
    gwShowErrors.value = true;
    document.getElementById(advancedInputId(invalidField, Boolean(gwEditing.value)))?.focus();
    return;
  }
  const gateway = gwForm.gateway;
  const metric = gwMetric.value;
  const oldGateway = gwEditing.value?.gateway;
  advBusy.value = true;
  try {
    if (oldGateway) {
      await editGateway(a.name, a.if_index, oldGateway, gateway, metric);
      ElMessage.success('默认网关已修改');
    } else {
      await addGateway(a.name, a.if_index, gateway, metric);
      ElMessage.success('默认网关已添加');
    }
    resetGwForm();
    await refreshAdapters();
    scheduleDelayedRefresh();
  } catch (e) {
    const action: PendingAction = oldGateway
        ? { kind: 'EditGateway', name: a.name, if_index: a.if_index, old_gateway: oldGateway, new_gateway: gateway, metric }
        : { kind: 'AddGateway', name: a.name, if_index: a.if_index, gateway, metric };
    await handleAdvError(e, action);
  } finally {
    advBusy.value = false;
    if (!gwEditor.value) void focusAdvancedAction('gw', oldGateway ? gateway : null);
  }
}

function metricManualNumSafe(raw: string): number | null {
  const value = raw.trim();
  const n = Number(value);
  return /^\d+$/.test(value) && n >= 1 && n <= 9999 ? n : null;
}

async function removeGateway(entry: GatewayEntry) {
  const a = adapter.value;
  if (!a || advBusy.value) return;
  try {
    await ElMessageBox.confirm(`确定删除默认网关 ${entry.gateway} 吗？`, '删除默认网关', {
      type: 'warning',
      confirmButtonType: 'danger',
      confirmButtonText: '删除',
      cancelButtonText: '取消',
      autofocus: false,
    });
  } catch {
    return;
  }
  if (advBusy.value || adapter.value?.name !== a.name) return;
  advBusy.value = true;
  try {
    await deleteGateway(a.name, a.if_index, entry.gateway);
    ElMessage.success('默认网关已删除');
    if (gwEditing.value?.gateway === entry.gateway) resetGwForm();
    await refreshAdapters();
    scheduleDelayedRefresh();
  } catch (e) {
    await handleAdvError(e, { kind: 'DeleteGateway', name: a.name, if_index: a.if_index, gateway: entry.gateway });
  } finally {
    advBusy.value = false;
  }
}

function onAutoMetricChange(auto: boolean) {
  if (auto) void saveInterfaceMetric();
}

async function saveInterfaceMetric() {
  const a = adapter.value;
  if (!a || advBusy.value) return;
  let interfaceMetric: number | null = null;
  if (!metricAuto.value) {
    if (metricManualNum.value == null) {
      metricShowErrors.value = true;
      return;
    }
    interfaceMetric = metricManualNum.value;
  }
  advBusy.value = true;
  try {
    await setInterfaceMetric(a.name, a.if_index, metricAuto.value, interfaceMetric);
    ElMessage.success(metricAuto.value ? '已切换为自动跃点' : '接口跃点数已保存');
    await refreshAdapters();
    scheduleDelayedRefresh();
  } catch (e) {
    await handleAdvError(e, {
      kind: 'SetInterfaceMetric',
      name: a.name,
      if_index: a.if_index,
      auto_metric: metricAuto.value,
      interface_metric: interfaceMetric,
    });
  } finally {
    advBusy.value = false;
  }
}

watch(
    () => adapter.value?.advanced_ipv4,
    (adv) => {
      if (!advVisible.value || !adv) return;
      advList.value = (adv.addresses ?? []).map((x) => ({ ...x }));
      gwList.value = (adv.gateways ?? []).map((x) => ({ ...x }));
      if (advEditing.value && !advList.value.some((entry) => entry.ip === advEditing.value)) resetAdvForm();
      if (gwEditing.value && !gwList.value.some((entry) => entry.gateway === gwEditing.value?.gateway)) resetGwForm();
      metricAuto.value = adv.auto_metric ?? true;
      metricManual.value = adv.interface_metric != null ? String(adv.interface_metric) : '';
      metricShowErrors.value = false;
    },
    { deep: true },
);

/** 顶部信息表当前展示的协议族（IPv6 仅只读展示） */
const ipFamily = ref<'ipv4' | 'ipv6'>('ipv4');
const ipFamilies = [
  { value: 'ipv4', label: 'IPv4' },
  { value: 'ipv6', label: 'IPv6' },
] as const;

const adapterAddresses = computed(() => adapterIpv4Rows(adapter.value));
const ipv6Addresses = computed(() => {
  const a = adapter.value;
  return (a?.ipv6 ?? []).map((ip, index) => {
    const prefix = a?.ipv6_prefix?.[index];
    return { ip, mask: prefix ? `/${prefix}` : '' };
  });
});
const addressesByFamily = computed(() => ({ ipv4: adapterAddresses.value, ipv6: ipv6Addresses.value }));
const addressIndexes = reactive({ ipv4: 0, ipv6: 0 });
const {
  index: shownAddressIndex,
  paused: addressRotationPaused, hovering: addressRotationHovered,
  reducedMotion: addressRotationReduced, step: stepShownAddress, toggle: toggleShownAddress,
} = useAddressRotation(computed(() => addressesByFamily.value[ipFamily.value]), () => `${adapter.value?.name ?? ''}/${ipFamily.value}`);

watch([ipFamily, shownAddressIndex], ([family, index]) => {
  // Keep the last address on the panel sliding out of view.
  addressIndexes[family] = index;
});

const addressRotationLabel = computed(() => addressRotationReduced.value
    ? '下一组地址'
    : addressRotationPaused.value ? '继续地址轮播' : '暂停地址轮播');

function updateAddressRotationHover({ target }: MouseEvent) {
  addressRotationHovered.value = target instanceof Element
      && Boolean(target.closest('.desc:not([inert])'))
      && Boolean(target.closest('tr')?.querySelector('.address-rotation-cell'));
}

/** IPv4 多网关展示：网关 + 网关跃点；无结构化数据时回退首网关 */
const ipv4Gateways = computed(() => {
  const adv = adapter.value?.advanced_ipv4;
  if (adv && adv.gateways.length > 0) {
    return adv.gateways
        .map((g) =>
            g.metric != null ? `${g.gateway}（跃点 ${g.metric}）` : g.gateway,
        )
        .join('、');
  }
  return adapter.value?.gateway ?? '';
});

/** IPv4 接口跃点展示：自动跃点 / 手动指定数值 */
const ipv4InterfaceMetric = computed(() => {
  const adv = adapter.value?.advanced_ipv4;
  if (!adv || adv.auto_metric == null) return '';
  return adv.auto_metric
      ? '自动跃点'
      : `手动 ${adv.interface_metric ?? '-'}`;
});

const networkInfoPanels = computed(() => ipFamilies.map(({ value: family, label }) => {
  const a = adapter.value;
  const ipv6 = family === 'ipv6';
  const addresses = addressesByFamily.value[family];
  const index = addressIndexes[family];
  return {
    family,
    label,
    ipv6,
    index,
    address: addresses[index] ?? addresses[0],
    multiple: addresses.length > 1,
    connected: ipv6 ? addresses.length > 0 : a?.status === 'connected',
    gateway: ipv6 ? a?.ipv6_gateway : ipv4Gateways.value,
    dns: ipv6 ? a?.ipv6_dns : a?.dns,
  };
}));

function fillFromAdapter(resetIndex: boolean) {
  const a = adapter.value;
  const advanced = a?.advanced_ipv4;
  mode.value = a && !a.dhcp_enabled ? 'static' : 'dhcp';
  setStaticRows(adapterAddresses.value, resetIndex);
  Object.assign(form, {
    gateway: a?.gateway || advanced?.gateways[0]?.gateway || '',
    dns1: a?.dns[0] ?? '',
    dns2: a?.dns[1] ?? '',
  });
  pendingRouting.value = a?.dhcp_enabled === false && advanced
      ? {
        extra_gateways: advanced.gateways.filter((entry) => entry.gateway !== form.gateway),
        auto_metric: advanced.auto_metric,
        interface_metric: advanced.interface_metric,
      }
      : {};
  dnsOnly.dns1 = form.dns1;
  dnsOnly.dns2 = form.dns2;
  showStaticErrors.value = false;
}

watch(adapter, (current, previous) => {
  const switched = current?.name !== previous?.name;
  if (switched) profileId.value = '';
  if (switched || !addressListExpanded.value) fillFromAdapter(switched);
}, { immediate: true });

const targets = computed(() => (adapter.value ? [adapter.value.name] : []));

async function copyInfo() {
  const a = adapter.value;
  if (!a) {
    ElMessage.warning('请先选择网卡');
    return;
  }
  const mode = a.dhcp_enabled ? 'DHCP 自动获取' : '固定 IP';
  const status = a.status === 'connected' ? '已连接' : '未连接';
  const lines = [
    `网卡：${a.name}`,
    `设备：${a.description || '-'}`,
    `获取方式：${mode}`,
    `链路状态：${status}`,
    `IPv4 地址：${a.ipv4.join('、') || '-'}`,
    `子网掩码：${a.subnet_mask.join('、') || '-'}`,
    `默认网关：${a.gateway || '-'}`,
    `链路速率：${a.link_speed || '-'}`,
    `首选 DNS：${a.dns[0] || '-'}`,
    `备用 DNS：${a.dns[1] || '-'}`,
    `MAC 地址：${a.mac || '-'}`,
  ];
  try {
    await navigator.clipboard.writeText(lines.join('\n'));
    ElMessage.success('已复制网卡及网络信息');
  } catch {
    ElMessage.error('复制失败，请重试');
  }
}

async function handleApplyError(e: unknown, action: PendingAction) {
  const msg = typeof e === 'string' ? e : String(e);
  if (msg === 'ELEVATION_REQUIRED') {
    await elevateAction(action);
    ElMessage.info('已提交提权执行，请查看弹出的提示框');
    scheduleDelayedRefresh();
  } else {
    ElMessage.error(msg || '操作失败');
  }
}

async function handleApply() {
  if (applying.value) return;
  const names = targets.value;
  if (!names.length) {
    ElMessage.warning('请先选择网卡');
    return;
  }
  const result = mode.value === 'static' ? staticAddresses.value : null;
  if (result && !result.ok) {
    showStaticErrors.value = true;
    void focusAddressError(result, 'static');
    return;
  }
  const settings = result ? staticSettings(form, result.addresses, pendingRouting.value) : null;
  const action: PendingAction = settings
      ? { kind: 'Static', names, ...settings }
      : { kind: 'Dhcp', names, reset_dns: true };
  applying.value = true;
  try {
    for (const name of names) {
      if (settings) await applyStatic({ name, ...settings });
      else await applyDhcp(name, true);
    }
    ElMessage.success('配置已应用');
    await refreshAdapters();
    scheduleDelayedRefresh();
  } catch (e) {
    await handleApplyError(e, action);
  } finally {
    applying.value = false;
  }
}

async function applyDnsOnly() {
  const dns1 = dnsOnly.dns1.trim();
  const dns2 = dnsOnly.dns2.trim() || null;
  if (!dns1) {
    ElMessage.warning('请填写首选 DNS 服务器');
    return;
  }
  const names = targets.value;
  if (!names.length) {
    ElMessage.warning('请先选择网卡');
    return;
  }
  try {
    for (const name of names) await applyDns(name, dns1, dns2);
    ElMessage.success('DNS 服务器已更新');
    await refreshAdapters();
    scheduleDelayedRefresh();
  } catch (e) {
    await handleApplyError(e, { kind: 'Dns', names, dns1, dns2 });
  }
}

function selectProfile(id: string) {
  const profile = appConfig.value.profiles.find((entry) => entry.id === id);
  if (!profile) return;
  profileId.value = id;
  mode.value = profile.mode;
  const { ip, mask } = profileAddressFields(profile);
  setStaticRows(ipv4DraftRows(ip, mask));
  Object.assign(form, {
    gateway: profile.gateway ?? '',
    dns1: profile.dns1 ?? '',
    dns2: profile.dns2 ?? '',
  });
  pendingRouting.value = profileRouting(profile);
  showStaticErrors.value = false;
}

function openEdit(profile: IpProfile) {
  creatingProfile.value = false;
  editProfileId.value = profile.id;
  nameTouched.value = true;
  showProfileErrors.value = false;
  editRouting.value = profileRouting(profile);
  Object.assign(editForm, profileAddressFields(profile), {
    name: profile.name,
    mode: profile.mode,
    gateway: profile.gateway ?? '',
    dns1: profile.dns1 ?? '',
    dns2: profile.dns2 ?? '',
  });
  editVisible.value = true;
}

function openNewProfile() {
  creatingProfile.value = true;
  editProfileId.value = '';
  nameTouched.value = false;
  showProfileErrors.value = false;
  editRouting.value = pendingRouting.value;
  Object.assign(editForm, form, staticAddressFields.value, {
    name: suggestedProfileName(mode.value, staticAddresses.value),
    mode: mode.value,
  });
  editVisible.value = true;
}

watch(defaultName, (name) => {
  if (!nameTouched.value) editForm.name = name;
});

function profileSettings(fields: typeof form, result: Ipv4ListResult | null, routing: ProfileRouting) {
  if (result?.ok) return staticSettings(fields, result.addresses, routing);
  return { ip: null, mask: null, gateway: null, dns1: fields.dns1.trim() || null, dns2: fields.dns2.trim() || null };
}

async function persistProfile(profile: IpProfile): Promise<boolean> {
  if (savingProfile.value) return false;
  savingProfile.value = true;
  try {
    const config = appConfig.value;
    const exists = config.profiles.some((entry) => entry.id === profile.id);
    const profiles = exists
        ? config.profiles.map((entry) => entry.id === profile.id ? profile : entry)
        : [...config.profiles, profile];
    await saveConfig({ ...config, profiles });
    appConfig.value.profiles = profiles;
    void emitConfigChanged();
    return true;
  } catch (e) {
    ElMessage.error(`保存配置失败：${String(e)}`);
    return false;
  } finally {
    savingProfile.value = false;
  }
}

async function confirmEdit() {
  if (savingProfile.value) return;
  const result = editForm.mode === 'static' ? profileAddresses.value : null;
  if (result && !result.ok) {
    showProfileErrors.value = true;
    void focusAddressError(result, 'profile');
    return;
  }
  const creating = creatingProfile.value;
  const id = creating ? crypto.randomUUID() : editProfileId.value;
  if (!creating && !appConfig.value.profiles.some((entry) => entry.id === id)) {
    ElMessage.warning('配置不存在或已被删除');
    return;
  }
  const profile: IpProfile = {
    id,
    name: editForm.name.trim() || defaultName.value,
    mode: editForm.mode,
    ...profileSettings(editForm, result, editRouting.value),
  };
  if (await persistProfile(profile)) {
    ElMessage.success(creating ? '配置已新增' : '配置已更新');
    editVisible.value = false;
  }
}

function profileSummary(profile: IpProfile) {
  if (profile.mode === 'dhcp') return { label: '', count: 0, addresses: [], addressError: '' };
  const result = readProfileAddresses(profile);
  if (!result.ok) {
    const { ip, mask } = profileAddressFields(profile);
    return { label: '地址或掩码待修正', count: 0, addresses: ipv4DraftRows(ip, mask), addressError: result.message };
  }
  const { ip, mask, extra_ips } = result.addresses;
  return { label: `${ip}/${mask}`, count: extra_ips.length, addresses: [{ ip, mask }, ...extra_ips], addressError: '' };
}

function dismissProfilePreviews(event: KeyboardEvent) {
  if (event.key !== 'Escape') return;
  for (const tooltip of profilePreviewTips.value) tooltip.onClose(event);
}

onMounted(() => {
  window.addEventListener('keydown', dismissProfilePreviews);
});
onUnmounted(() => {
  window.removeEventListener('keydown', dismissProfilePreviews);
});

async function quickApply(profile: IpProfile) {
  if (applying.value) return;
  selectProfile(profile.id);
  await handleApply();
}

function removeProfile(id: string) {
  appConfig.value.profiles = appConfig.value.profiles.filter(
      (x) => x.id !== id,
  );
  if (profileId.value === id) profileId.value = '';
  saveConfig(appConfig.value);
  emitConfigChanged();
  ElMessage.success('配置已删除');
}

async function saveProfile() {
  if (!adapter.value || savingProfile.value) return;
  const currentMode = mode.value;
  const result = currentMode === 'static' ? staticAddresses.value : null;
  if (result && !result.ok) {
    showStaticErrors.value = true;
    void focusAddressError(result, 'static');
    return;
  }
  const settings = profileSettings(form, result, pendingRouting.value);
  const suggested = suggestedProfileName(currentMode, staticAddresses.value);
  let name: string;
  try {
    const ret = await ElMessageBox.prompt('请输入配置名称', '保存 IP 配置', {
      inputPlaceholder: suggested,
      inputValue: suggested,
    });
    name = ret.value?.trim() || suggested;
  } catch {
    return;
  }
  const profile: IpProfile = { id: crypto.randomUUID(), name, mode: currentMode, ...settings };
  if (await persistProfile(profile)) {
    profileId.value = profile.id;
    ElMessage.success('配置已保存');
  }
}
</script>

<template>
  <div class="detail-wrap">
    <div class="panel current-card">
      <div class="current-head">
        <div class="current-info">
          <div class="current-title">
            <AdapterKindIcon :adapter="adapter" />
            <span class="current-name">{{ adapter?.name || '未选择网卡' }}</span>
            <CompactTooltip v-if="adapter?.description" :text="adapter.description">
              <span class="current-sub">（{{ adapter.description }}）</span>
            </CompactTooltip>
            <ProtocolSwitch v-model="ipFamily" class="ip-family-switch" :options="ipFamilies" label="协议族切换" />
          </div>
        </div>
        <CompactTooltip text="复制网卡及网络信息">
          <button
              type="button" class="copy-btn" aria-label="复制网卡及网络信息"
              :disabled="!adapter"
              @click="copyInfo">
            <el-icon><DocumentCopy /></el-icon>
          </button>
        </CompactTooltip>
      </div>
      <div class="desc-frame" @mouseover="updateAddressRotationHover" @mouseleave="addressRotationHovered = false">
        <div class="desc-track" :class="{ 'is-ipv6': ipFamily === 'ipv6' }">
          <el-descriptions v-for="pane in networkInfoPanels" :key="pane.family"
                           :column="2" border size="small" class="desc"
                           :inert="pane.family !== ipFamily" :aria-hidden="pane.family !== ipFamily">
            <el-descriptions-item label="获取方式">
              <el-tag v-if="adapter?.dhcp_enabled" type="success" size="small">DHCP 自动获取</el-tag>
              <el-tag v-else type="warning" size="small">固定 IP</el-tag>
            </el-descriptions-item>
            <el-descriptions-item label="链路状态">
              <el-tag v-if="pane.connected" type="success" size="small">已连接</el-tag>
              <el-tag v-else type="danger" size="small">未连接</el-tag>
            </el-descriptions-item>
            <el-descriptions-item class-name="address-rotation-cell">
              <template #label>
                <CompactTooltip v-if="pane.multiple" :text="pane.family === ipFamily ? addressRotationLabel : undefined">
                  <button type="button" class="address-roll-toggle"
                          :aria-label="`${pane.label} 地址，${addressRotationLabel}`"
                          @click="toggleShownAddress"
                          @keydown.up.prevent="stepShownAddress(-1)" @keydown.down.prevent="stepShownAddress(1)">
                    {{ pane.label }} 地址
                    <span class="address-roll-mark" :class="{ 'is-paused': addressRotationPaused }" aria-hidden="true">
											<el-icon v-if="addressRotationReduced"><ArrowDown /></el-icon>
											<span v-else class="address-roll-glyph" />
										</span>
                  </button>
                </CompactTooltip>
                <span v-else>{{ pane.label }} 地址</span>
              </template>
              <AddressRollValue :value="pane.address?.ip" :index="pane.index" />
            </el-descriptions-item>
            <el-descriptions-item :label="pane.ipv6 ? '前缀长度' : '子网掩码'">
              <AddressRollValue :value="pane.address?.mask" :index="pane.index" />
            </el-descriptions-item>
            <el-descriptions-item label="默认网关" :span="pane.ipv6 ? 2 : 1">
              {{ pane.gateway || '-' }}
            </el-descriptions-item>
            <el-descriptions-item v-if="!pane.ipv6" label="接口跃点">{{ ipv4InterfaceMetric || '-' }}</el-descriptions-item>
            <el-descriptions-item label="首选 DNS">{{ pane.dns?.[0] || '-' }}</el-descriptions-item>
            <el-descriptions-item label="备用 DNS">{{ pane.dns?.[1] || '-' }}</el-descriptions-item>
            <el-descriptions-item label="链路速率">{{ adapter?.link_speed || '-' }}</el-descriptions-item>
            <el-descriptions-item label="MAC 地址">{{ adapter?.mac || '-' }}</el-descriptions-item>
          </el-descriptions>
        </div>
      </div>
    </div>

    <div class="target-grid">
      <div class="panel form-col">
        <div class="form-head">
          <div class="card-title">IP 配置</div>
          <el-button
              class="advanced-trigger"
              size="small"
              :icon="Operation"
              aria-haspopup="dialog"
              :disabled="!adapter"
              @click="openAdvanced">
            高级 IP 设置
          </el-button>
        </div>
        <div class="form-body" :class="{ 'is-address-list-expanded': mode === 'static' && addressListExpanded }">
          <el-radio-group v-model="mode" class="mode-radio">
            <el-radio value="dhcp">DHCP 自动获取</el-radio>
            <el-radio value="static">固定 IP</el-radio>
          </el-radio-group>

          <el-form
              v-if="mode === 'static'"
              label-position="top"
              class="target-form">
            <div class="form-grid">
              <div ref="addressList" class="static-address-grid" @focusout="onAddressFocusout">
                <el-form-item v-for="(label, field) in addressFieldLabels" :key="field" :label="label" class="ipv4-list-field"
                              :error="addressFieldError(staticAddresses, field, showStaticErrors, addressListExpanded ? undefined : formAddressIndex)">
                  <template #label>
										<span class="address-field-label">
											{{ label }}
											<span v-if="field === 'ip' && !addressListExpanded && formAddressRows.length > 1" class="address-position" aria-live="polite">
												{{ formAddressIndex + 1 }} / {{ formAddressRows.length }}
											</span>
										</span>
                  </template>
                  <div class="address-input-shell" :class="{
											'is-compact': !addressListExpanded,
											'has-stepper': !addressListExpanded && field === 'ip' && formAddressRows.length > 1,
										}">
                    <div v-if="!addressListExpanded && field === 'ip' && formAddressRows.length > 1" class="address-stepper" role="group" aria-label="切换 IP 和掩码">
                      <CompactTooltip text="上一组 IP 和掩码">
                        <button type="button" aria-label="上一组 IP 和掩码" @click="stepStaticAddress(-1)">
                          <el-icon><ArrowUp /></el-icon>
                        </button>
                      </CompactTooltip>
                      <CompactTooltip text="下一组 IP 和掩码">
                        <button type="button" aria-label="下一组 IP 和掩码" @click="stepStaticAddress(1)">
                          <el-icon><ArrowDown /></el-icon>
                        </button>
                      </CompactTooltip>
                    </div>
                    <el-input
                        :id="`${profileFieldsId}-static-${field}`" v-model="visibleAddressFields[field]"
                        type="textarea" :rows="addressListExpanded ? 3 : 1" resize="none" wrap="off" spellcheck="false"
                        :placeholder="`如 ${advExamples[field]}`"
                        :aria-describedby="addressListExpanded ? `${profileFieldsId}-static-hint` : undefined"
                        @focus="expandAddressList(field, $event)" />
                    <div v-if="outgoingAddress" class="address-outgoing-clip" aria-hidden="true">
                      <span :id="`${profileFieldsId}-outgoing-${field}`">{{ outgoingAddress[field] }}</span>
                    </div>
                  </div>
                </el-form-item>
                <p v-if="addressListExpanded" :id="`${profileFieldsId}-static-hint`" class="ipv4-list-hint">{{ ipv4ListHint }}</p>
              </div>
              <el-form-item label="默认网关（可选）">
                <el-input
                    v-model="form.gateway"
                    placeholder="如 192.168.1.1" />
              </el-form-item>
              <el-form-item label="首选 DNS（可选）">
                <el-input
                    v-model="form.dns1"
                    placeholder="如 223.5.5.5" />
              </el-form-item>
              <el-form-item label="备用 DNS（可选）">
                <el-input
                    v-model="form.dns2"
                    placeholder="如 119.29.29.29" />
              </el-form-item>
            </div>
          </el-form>

          <div class="dns-only">
            <div class="dns-section">
              <span class="dns-section-title">仅修改 DNS</span>
            </div>
            <div class="dns-row">
              <el-input
                  v-model="dnsOnly.dns1"
                  placeholder="首选 DNS"
                  class="dns-input" />
              <el-input
                  v-model="dnsOnly.dns2"
                  placeholder="备用 DNS（可选）"
                  class="dns-input" />
              <el-button @click="applyDnsOnly">应用 DNS</el-button>
            </div>
          </div>
        </div>

        <div class="actions">
          <el-button
              type="primary"
              :loading="applying"
              @click="handleApply">
            应用
          </el-button>
          <el-button :disabled="!adapter" :loading="savingProfile" @click="saveProfile">保存</el-button>
        </div>
      </div>

      <div class="panel profile-col">
        <div class="profile-header">
          <div class="card-title">配置库</div>
          <el-button size="small" type="primary" plain @click="openNewProfile">＋ 新增</el-button>
        </div>

        <div v-if="appConfig.profiles.length" ref="profileListRef" class="profile-list">
          <div
              ref="indicatorEl"
              class="profile-indicator"
              aria-hidden="true"
          ></div>
          <el-tooltip
              v-for="{ profile: p, label, count, addresses, addressError } in profileCards"
              :key="p.id"
              ref="profilePreviewTips"
              popper-class="adapter-tip profile-preview-tooltip" placement="left-start"
              :fallback-placements="['right-start', 'bottom-start', 'top-start']" :offset="8"
              :trigger="['hover', 'focus']" :trigger-keys="[]" :show-after="280" :hide-after="120" :persistent="false">
            <template #content>
              <div class="profile-preview">
                <div class="profile-preview-header">
                  <strong>{{ p.name }}</strong>
                  <span>{{ p.mode === 'dhcp' ? 'DHCP' : '固定 IP' }}</span>
                </div>
                <p v-if="p.mode === 'dhcp'" class="profile-preview-note">IP 地址、子网掩码、默认网关和 DNS 自动获取</p>
                <template v-else>
                  <p v-if="addressError" class="profile-preview-note">{{ addressError }}</p>
                  <table class="profile-preview-addresses">
                    <thead><tr><th scope="col">IPv4 地址</th><th scope="col">子网掩码</th></tr></thead>
                    <tbody>
                    <tr v-for="({ ip, mask }, index) in addresses" :key="index">
                      <td>{{ ip || '—' }}</td><td>{{ mask || '—' }}</td>
                    </tr>
                    </tbody>
                  </table>
                  <dl class="profile-preview-details">
                    <div>
                      <dt>默认网关</dt>
                      <dd>
                        <span v-if="p.gateway">{{ p.gateway }}</span>
                        <span v-for="(entry, index) in p.extra_gateways" :key="index">
													{{ entry.gateway }} <small>{{ entry.metric == null ? '自动跃点' : `跃点 ${entry.metric}` }}</small>
												</span>
                        <span v-if="!p.gateway && !p.extra_gateways?.length">未填写</span>
                      </dd>
                    </div>
                    <div><dt>首选 DNS</dt><dd>{{ p.dns1 || '未填写' }}</dd></div>
                    <div><dt>备用 DNS</dt><dd>{{ p.dns2 || '未填写' }}</dd></div>
                    <div v-if="p.auto_metric === true || (p.auto_metric === false && p.interface_metric != null)">
                      <dt>接口跃点</dt><dd>{{ p.auto_metric ? '自动' : `手动 ${p.interface_metric}` }}</dd>
                    </div>
                  </dl>
                </template>
              </div>
            </template>
            <div
                class="profile-item" :class="{ active: profileId === p.id }"
                tabindex="0" role="group" :aria-label="p.name"
                @click="selectProfile(p.id)" @keydown.enter.self.prevent="selectProfile(p.id)"
                @keydown.space.self.prevent="selectProfile(p.id)">
              <div class="profile-meta">
                <div class="profile-name">{{ p.name }}</div>
                <div v-if="p.mode === 'dhcp'" class="profile-sub muted">DHCP 自动获取</div>
                <template v-else>
                  <div class="profile-sub muted">{{ label }}</div>
                  <div v-if="p.gateway" class="profile-sub muted">网关 {{ p.gateway }}</div>
                  <div
                      v-if="count > 0 || (p.extra_gateways?.length ?? 0) > 0 || (p.auto_metric === false && p.interface_metric != null)"
                      class="profile-sub muted">
                    <span v-if="count > 0">+{{ count }} 附加 IP</span>
                    <span v-if="p.extra_gateways?.length"> +{{ p.extra_gateways.length }} 网关</span>
                    <span v-if="p.auto_metric === false && p.interface_metric != null"> 跃点 {{ p.interface_metric }}</span>
                  </div>
                </template>
              </div>
              <div class="profile-ops">
                <el-button link size="small" type="success" @click.stop="openEdit(p)">编辑</el-button>
                <el-button link size="small" type="primary" @click.stop="quickApply(p)">套用</el-button>
                <el-button link size="small" type="danger" @click.stop="removeProfile(p.id)">删除</el-button>
              </div>
            </div>
          </el-tooltip>
        </div>
        <div v-else class="profile-empty muted">
          暂无保存的配置，配置好参数后点击「保存当前」
        </div>
      </div>
    </div>

    <el-dialog
        v-model="editVisible"
        :title="creatingProfile ? '新增配置' : '编辑配置'"
        class="profile-dialog"
        width="560px"
        destroy-on-close>
      <el-form label-position="top" class="profile-dialog-form">
        <el-form-item label="配置名称">
          <el-input
              v-model="editForm.name"
              @input="nameTouched = true"
              placeholder="请输入配置名称" />
        </el-form-item>
        <el-form-item label="配置类型">
          <el-radio-group v-model="editForm.mode">
            <el-radio value="dhcp">DHCP 自动获取</el-radio>
            <el-radio value="static">固定 IP</el-radio>
          </el-radio-group>
        </el-form-item>
        <template v-if="editForm.mode === 'static'">
          <el-form-item label="IP 地址" class="ipv4-list-field"
                        :error="addressFieldError(profileAddresses, 'ip', showProfileErrors)">
            <el-input
                :id="`${profileFieldsId}-profile-ip`"
                v-model="editForm.ip"
                type="textarea" resize="none" :autosize="{ minRows: 1, maxRows: 3 }"
                :aria-describedby="`${profileFieldsId}-profile-hint`" spellcheck="false"
                placeholder="如 192.168.1.100" />
          </el-form-item>
          <el-form-item label="子网掩码" class="ipv4-list-field"
                        :error="addressFieldError(profileAddresses, 'mask', showProfileErrors)">
            <el-input
                :id="`${profileFieldsId}-profile-mask`"
                v-model="editForm.mask"
                type="textarea" resize="none" :autosize="{ minRows: 1, maxRows: 3 }"
                :aria-describedby="`${profileFieldsId}-profile-hint`" spellcheck="false"
                placeholder="如 255.255.255.0" />
          </el-form-item>
          <p :id="`${profileFieldsId}-profile-hint`" class="ipv4-list-hint">{{ ipv4ListHint }}</p>
          <el-form-item label="默认网关（可选）">
            <el-input
                v-model="editForm.gateway"
                placeholder="如 192.168.1.1" />
          </el-form-item>
        </template>
        <el-form-item label="首选 DNS（可选）">
          <el-input
              v-model="editForm.dns1"
              placeholder="如 223.5.5.5" />
        </el-form-item>
        <el-form-item label="备用 DNS（可选）">
          <el-input
              v-model="editForm.dns2"
              placeholder="如 119.29.29.29" />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button :disabled="savingProfile" @click="editVisible = false">取消</el-button>
        <el-button type="primary" :loading="savingProfile" @click="confirmEdit"
        >{{ creatingProfile ? '创建配置' : '保存修改' }}</el-button
        >
      </template>
    </el-dialog>

    <el-dialog
        v-model="advVisible"
        title="高级 IP 设置"
        class="advanced-dialog"
        width="520px"
        append-to-body
        align-center
        :close-on-click-modal="false"
        :close-on-press-escape="!advBusy"
        :show-close="!advBusy"
        destroy-on-close>
      <template #header="{ titleId }">
        <h2 :id="titleId" class="adv-title">高级 IP 设置</h2>
        <div v-if="adapter" class="adv-adapter">
          <AdapterKindIcon :adapter="adapter" />
          <p class="adv-adapter-meta">
            <strong class="adv-adapter-name">{{ adapter.name }}</strong>
            <span v-if="adapter.description && adapter.description !== adapter.name" class="adv-adapter-hardware">
							{{ adapter.description }}
						</span>
          </p>
        </div>
      </template>
      <section class="adv-section" :aria-labelledby="`${advFormId}-ipv4-title`">
        <div class="adv-section-head">
          <h3 :id="`${advFormId}-ipv4-title`" class="adv-section-title">IPv4 地址</h3>
          <el-button v-if="!advEditorOpen" :id="`${advFormId}-add`" class="adv-section-action"
                     size="small" :icon="Plus" :disabled="advBusy" @click="openAdvEditor('add')">添加地址</el-button>
        </div>
        <div class="adv-records" :class="{ 'is-editor-open': advEditorOpen }">
          <div class="adv-addresses">
            <table class="adv-table" aria-label="已配置的 IPv4 地址">
              <thead>
              <tr>
                <th scope="col">IPv4 地址</th>
                <th scope="col">子网掩码</th>
                <th scope="col" class="adv-action-column">操作</th>
              </tr>
              </thead>
              <tbody>
              <tr v-for="entry in advList" :key="entry.ip"
                  :class="{ 'is-editing': advEditorOpen && advEditing === entry.ip }"
                  @click="(!advEditorOpen || advEditing !== entry.ip) && openAdvEditor(entry)"
                  @keydown="advEditorOpen && advEditing === entry.ip && onAdvancedRowKeydown($event, saveAddress, cancelAdvEditor)">
                <td v-for="(label, field) in advFields" :key="field">
                  <div v-if="advEditorOpen && advEditing === entry.ip" class="adv-inline-field">
                    <el-input :id="advancedInputId(field, true)" v-model.trim="advForm[field]"
                              :aria-label="label" :disabled="advBusy" maxlength="15" autocomplete="off" spellcheck="false"
                              :class="{ 'is-invalid': advShowErrors && advErrors[field] }"
                              :aria-invalid="Boolean(advShowErrors && advErrors[field])"
                              :aria-describedby="advShowErrors && advErrors[field] ? `${advancedInputId(field, true)}-error` : undefined" />
                    <p v-if="advShowErrors && advErrors[field]" :id="`${advancedInputId(field, true)}-error`" class="adv-error">
                      {{ advErrors[field] }}
                    </p>
                  </div>
                  <template v-else>{{ entry[field] }}</template>
                </td>
                <td class="adv-row-actions">
                  <template v-if="advEditorOpen && advEditing === entry.ip">
                    <el-button type="primary" :disabled="advUnchanged" :loading="advBusy"
                               @click.stop="saveAddress">保存</el-button>
                    <el-button class="adv-cancel" :disabled="advBusy" @click.stop="cancelAdvEditor">取消</el-button>
                  </template>
                  <template v-else>
                    <el-button :id="`${advFormId}-edit-ip-${entry.ip}`" link class="adv-edit" :disabled="advBusy"
                               :aria-label="`编辑 ${entry.ip}`" @click.stop="openAdvEditor(entry)">编辑</el-button>
                    <el-button link class="adv-delete" :disabled="advBusy" :aria-label="`删除 ${entry.ip}`"
                               @click.stop="removeAddress(entry)">删除</el-button>
                  </template>
                </td>
              </tr>
              <tr v-if="!advList.length">
                <td colspan="3" class="adv-empty">暂无 IPv4 地址</td>
              </tr>
              </tbody>
            </table>
          </div>
          <Transition name="adv-reveal" @before-leave="deactivateAdvancedEditor" @after-enter="showFocusedAdvancedField">
            <div v-if="advAdding" class="adv-editor-reveal">
              <div class="adv-editor-clip">
                <form :id="`${advFormId}-ip-editor`" class="adv-editor adv-record-editor"
                      :aria-labelledby="`${advFormId}-ip-editor-title`" @submit.prevent="saveAddress">
                  <h4 :id="`${advFormId}-ip-editor-title`" class="adv-editor-title">添加 IPv4 地址</h4>
                  <div class="adv-form">
                    <div v-for="(label, field) in advFields" :key="field" class="adv-field">
                      <label :for="`${advFormId}-${field}`">{{ label }}</label>
                      <el-input :id="`${advFormId}-${field}`" v-model.trim="advForm[field]"
                                :placeholder="advExamples[field]"
                                :disabled="advBusy" maxlength="15" autocomplete="off" spellcheck="false"
                                :class="{ 'is-invalid': advShowErrors && advErrors[field] }"
                                :aria-invalid="Boolean(advShowErrors && advErrors[field])"
                                :aria-describedby="advShowErrors && advErrors[field] ? `${advFormId}-${field}-error` : undefined"
                                :aria-keyshortcuts="advForm[field] ? undefined : 'ArrowRight'"
                                @click="fillAdvExample(field)" @keydown.right="fillAdvExample(field)" />
                      <p v-if="advShowErrors && advErrors[field]" :id="`${advFormId}-${field}-error`" class="adv-error">
                        {{ advErrors[field] }}
                      </p>
                    </div>
                  </div>
                  <div class="adv-form-actions">
                    <el-button class="adv-cancel" :disabled="advBusy" @click="cancelAdvEditor">取消</el-button>
                    <el-button type="primary" native-type="submit" :loading="advBusy">添加地址</el-button>
                  </div>
                </form>
              </div>
            </div>
          </Transition>
        </div>
      </section>
      <section class="adv-section" :aria-labelledby="`${advFormId}-gw-title`">
        <div class="adv-section-head">
          <h3 :id="`${advFormId}-gw-title`" class="adv-section-title">
            默认网关<span class="adv-section-note">（跃点数越高，优先级越低）</span>
          </h3>
          <el-button v-if="!gwEditorOpen" :id="`${advFormId}-add-gw`" class="adv-section-action"
                     size="small" :icon="Plus" :disabled="advBusy" @click="openGwEditor('add')">添加网关</el-button>
        </div>
        <div class="adv-records" :class="{ 'is-editor-open': gwEditorOpen }">
          <div class="adv-addresses">
            <table class="adv-table" aria-label="已配置的默认网关">
              <thead>
              <tr>
                <th scope="col">网关地址</th>
                <th scope="col">跃点数</th>
                <th scope="col" class="adv-action-column">操作</th>
              </tr>
              </thead>
              <tbody>
              <tr v-for="entry in gwList" :key="entry.gateway"
                  :class="{ 'is-editing': gwEditorOpen && gwEditing?.gateway === entry.gateway }"
                  @keydown="gwEditorOpen && gwEditing?.gateway === entry.gateway && onAdvancedRowKeydown($event, saveGateway, cancelGwEditor)">
                <td>
                  <div v-if="gwEditorOpen && gwEditing?.gateway === entry.gateway" class="adv-inline-field">
                    <el-input :id="advancedInputId('gw', true)" v-model.trim="gwForm.gateway"
                              aria-label="网关地址" :disabled="advBusy" maxlength="15" autocomplete="off" spellcheck="false"
                              :class="{ 'is-invalid': gwShowErrors && gwErrors.gateway }"
                              :aria-invalid="Boolean(gwShowErrors && gwErrors.gateway)"
                              :aria-describedby="gwShowErrors && gwErrors.gateway ? `${advancedInputId('gw', true)}-error` : undefined" />
                    <p v-if="gwShowErrors && gwErrors.gateway" :id="`${advancedInputId('gw', true)}-error`" class="adv-error">
                      {{ gwErrors.gateway }}
                    </p>
                  </div>
                  <template v-else>{{ entry.gateway }}</template>
                </td>
                <td>
                  <div v-if="gwEditorOpen && gwEditing?.gateway === entry.gateway" class="adv-inline-field">
                    <div class="adv-inline-metric">
                      <label class="adv-gw-auto">
                        <input v-model="gwForm.autoMetric" type="checkbox" :disabled="advBusy" />
                        <span>自动跃点</span>
                      </label>
                      <el-input v-if="!gwForm.autoMetric" :id="advancedInputId('gw-metric', true)" v-model="gwForm.metric"
                                aria-label="跃点数" placeholder="1–9999" :disabled="advBusy" inputmode="numeric" maxlength="4"
                                autocomplete="off" spellcheck="false"
                                :class="{ 'is-invalid': gwShowErrors && gwErrors.metric }"
                                :aria-invalid="Boolean(gwShowErrors && gwErrors.metric)"
                                :aria-describedby="gwShowErrors && gwErrors.metric ? `${advancedInputId('gw-metric', true)}-error` : undefined" />
                    </div>
                    <p v-if="gwShowErrors && gwErrors.metric" :id="`${advancedInputId('gw-metric', true)}-error`" class="adv-error">
                      {{ gwErrors.metric }}
                    </p>
                  </div>
                  <template v-else>{{ entry.metric || '自动' }}</template>
                </td>
                <td class="adv-row-actions">
                  <template v-if="gwEditorOpen && gwEditing?.gateway === entry.gateway">
                    <el-button type="primary" :disabled="gwUnchanged" :loading="advBusy"
                               @click="saveGateway">保存</el-button>
                    <el-button class="adv-cancel" :disabled="advBusy" @click="cancelGwEditor">取消</el-button>
                  </template>
                  <template v-else>
                    <el-button :id="`${advFormId}-edit-gw-${entry.gateway}`" link class="adv-edit" :disabled="advBusy"
                               :aria-label="`编辑网关 ${entry.gateway}`" @click="openGwEditor(entry)">编辑</el-button>
                    <el-button link class="adv-delete" :disabled="advBusy" :aria-label="`删除 ${entry.gateway}`"
                               @click.stop="removeGateway(entry)">删除</el-button>
                  </template>
                </td>
              </tr>
              <tr v-if="!gwList.length">
                <td colspan="3" class="adv-empty">暂无默认网关</td>
              </tr>
              </tbody>
            </table>
          </div>
          <Transition name="adv-reveal" @before-leave="deactivateAdvancedEditor" @after-enter="showFocusedAdvancedField">
            <div v-if="gwAdding" class="adv-editor-reveal">
              <div class="adv-editor-clip">
                <form :id="`${advFormId}-gw-editor`" class="adv-editor adv-record-editor"
                      :aria-labelledby="`${advFormId}-gw-editor-title`" @submit.prevent="saveGateway">
                  <h4 :id="`${advFormId}-gw-editor-title`" class="adv-editor-title">添加默认网关</h4>
                  <div class="adv-form">
                    <div class="adv-field">
                      <label :for="`${advFormId}-gw`">网关地址</label>
                      <el-input :id="`${advFormId}-gw`" v-model.trim="gwForm.gateway"
                                placeholder="192.168.1.1" :disabled="advBusy" maxlength="15" autocomplete="off" spellcheck="false"
                                :class="{ 'is-invalid': gwShowErrors && gwErrors.gateway }"
                                :aria-invalid="Boolean(gwShowErrors && gwErrors.gateway)"
                                :aria-describedby="gwShowErrors && gwErrors.gateway ? `${advFormId}-gw-error` : undefined" />
                      <p v-if="gwShowErrors && gwErrors.gateway" :id="`${advFormId}-gw-error`" class="adv-error">{{ gwErrors.gateway }}</p>
                    </div>
                    <div class="adv-field">
                      <div class="adv-gw-metric-head">
                        <label :for="`${advFormId}-gw-metric`">跃点数</label>
                        <label class="adv-gw-auto">
                          <input v-model="gwForm.autoMetric" type="checkbox" :disabled="advBusy" :aria-controls="`${advFormId}-gw-metric`" />
                          <span>自动跃点</span>
                        </label>
                      </div>
                      <el-input :id="`${advFormId}-gw-metric`" :model-value="gwForm.autoMetric ? '' : gwForm.metric"
                                :placeholder="gwForm.autoMetric ? '随接口跃点' : '1 ~ 9999'" :disabled="advBusy || gwForm.autoMetric"
                                inputmode="numeric" maxlength="4" autocomplete="off" spellcheck="false"
                                :class="{ 'is-invalid': gwShowErrors && gwErrors.metric }"
                                :aria-invalid="Boolean(gwShowErrors && gwErrors.metric)"
                                :aria-describedby="gwShowErrors && gwErrors.metric ? `${advFormId}-gw-metric-error` : undefined"
                                @update:model-value="gwForm.metric = $event" />
                      <p v-if="gwShowErrors && gwErrors.metric" :id="`${advFormId}-gw-metric-error`" class="adv-error">{{ gwErrors.metric }}</p>
                    </div>
                  </div>
                  <div class="adv-form-actions">
                    <el-button class="adv-cancel" :disabled="advBusy" @click="cancelGwEditor">取消</el-button>
                    <el-button type="primary" native-type="submit" :loading="advBusy">添加网关</el-button>
                  </div>
                </form>
              </div>
            </div>
          </Transition>
        </div>
      </section>
      <section class="adv-section" :aria-labelledby="`${advFormId}-metric-title`">
        <div class="adv-section-head">
          <h3 :id="`${advFormId}-metric-title`" class="adv-section-title">接口跃点</h3>
          <label class="adv-metric-auto">
            <span>自动跃点</span>
            <el-switch v-model="metricAuto" aria-label="自动跃点" :disabled="advBusy" @change="onAutoMetricChange" />
          </label>
        </div>
        <form v-if="!metricAuto" class="adv-editor adv-metric-manual" @submit.prevent="saveInterfaceMetric">
          <label :for="`${advFormId}-metric`">接口跃点数</label>
          <el-input :id="`${advFormId}-metric`" v-model.trim="metricManual"
                    placeholder="1 ~ 9999" :disabled="advBusy" maxlength="4" autocomplete="off" spellcheck="false"
                    :class="{ 'is-invalid': metricShowErrors && metricManualNum == null }"
                    :aria-invalid="Boolean(metricShowErrors && metricManualNum == null)"
                    :aria-describedby="metricShowErrors && metricManualNum == null ? `${advFormId}-metric-error` : undefined" />
          <div class="adv-form-actions">
            <el-button type="primary" native-type="submit" :loading="advBusy">应用跃点</el-button>
          </div>
          <p v-if="metricShowErrors && metricManualNum == null" :id="`${advFormId}-metric-error`" class="adv-error">
            接口跃点数需在 1 ~ 9999 之间
          </p>
        </form>
      </section>
    </el-dialog>
  </div>
</template>

<style scoped>
.detail-wrap {
  display: flex;
  flex-direction: column;
  gap: 10px;
  height: 100%;
  min-height: 0;
  overflow: hidden;
}
.current-card,
.form-col,
.profile-col {
  padding: 10px;
}
.current-card {
  overflow: hidden;
  background: var(--panel-glass);
}
.desc-frame {
  border: 1px solid var(--description-border);
  border-radius: 9px;
  background: var(--panel-bg);
  overflow: clip;
}
.desc-track {
  display: flex;
  transform: translateX(0);
  transition: transform 300ms cubic-bezier(0.34, 0.8, 0.4, 1);
}
.desc-track.is-ipv6 {
  transform: translateX(-100%);
}
.desc {
  flex: 0 0 100%;
  min-width: 0;
}
.desc :deep(.el-descriptions__body) {
  height: 100%;
}
@media (prefers-reduced-motion: reduce) {
  .desc-track {
    transition: none;
  }
}
.card-title {
  font-size: 14px;
  font-weight: 600;
  margin-bottom: 6px;
  letter-spacing: 0.015em;
}
.current-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 8px;
}
.current-info {
  flex: 1;
  min-width: 0;
}
.current-title {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
  font-weight: 650;
}
.current-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.current-sub {
  flex: 0 1 auto;
  max-width: 62%;
  min-width: 0;
  font-size: 12px;
  font-weight: 400;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ip-family-switch {
  margin-left: 2px;
}
.copy-btn {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  padding: 0;
  border: 0;
  background: transparent;
  border-radius: 6px;
  color: var(--text-secondary);
  cursor: pointer;
  transition:
      color 0.15s,
      background 0.15s;
}
.copy-btn:hover:not(:disabled) {
  color: var(--accent);
}
.copy-btn:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}
.copy-btn:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}
.desc :deep(.el-descriptions__label) {
  width: 110px;
  background: var(--app-bg) !important;
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 500;
}
.desc :deep(.el-descriptions__table) {
  width: 100%;
  height: 100%;
  table-layout: fixed;
  border: 0;
  border-collapse: collapse;
}
.desc :deep(.el-descriptions__cell) {
  border-color: var(--description-border) !important;
  padding: 8px 12px;
  font-size: 12px;
}
.desc :deep(.el-descriptions__table tr:first-child > td) {
  border-top: 0 !important;
}
.desc :deep(.el-descriptions__table tr:last-child > td) {
  border-bottom: 0 !important;
}
.desc :deep(.el-descriptions__table tr > td:first-child) {
  border-left: 0 !important;
}
.desc :deep(.el-descriptions__table tr > td:last-child) {
  border-right: 0 !important;
}
.desc :deep(.el-descriptions__content) {
  background: var(--panel-bg) !important;
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
  overflow-wrap: anywhere;
}
.address-field-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  white-space: nowrap;
}
.address-roll-toggle {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 0;
  border: 0;
  border-radius: 3px;
  background: transparent;
  color: inherit;
  font: inherit;
  white-space: nowrap;
  cursor: pointer;
}
.address-roll-toggle:hover {
  color: var(--text-primary);
}
.address-roll-mark {
  display: inline-grid;
  place-items: center;
  width: 13px;
  height: 13px;
  color: var(--text-secondary);
}
.address-roll-toggle:hover .address-roll-mark,
.address-roll-mark.is-paused {
  color: var(--accent);
}
.address-roll-glyph {
  box-sizing: border-box;
  width: 6px;
  height: 8px;
  border-inline: 1.5px solid currentColor;
}
.address-roll-mark.is-paused .address-roll-glyph {
  width: 0;
  height: 0;
  border: 0;
  border-block: 4px solid transparent;
  border-inline-start: 6px solid currentColor;
}
.address-roll-toggle:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 3px;
}

.target-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 350px;
  grid-template-rows: minmax(0, 1fr);
  gap: 10px;
  align-items: stretch;
  flex: 1;
  min-height: 0;
}
.form-col {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}
.form-body {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  padding-block-end: 4px;
  overflow-y: auto;
  gap: 8px;
}
.form-body > * {
  flex-shrink: 0;
}
.form-body.is-address-list-expanded {
  scrollbar-width: none;
}
.form-body.is-address-list-expanded::-webkit-scrollbar {
  display: none;
}
.form-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding-bottom: 6px;
  border-bottom: 1px solid var(--panel-border);
}
.form-head .card-title {
  margin-bottom: 0;
}
.advanced-trigger.el-button {
  --advanced-trigger-accent: color-mix(in srgb, var(--accent) 74%, var(--text-primary));
  --el-button-text-color: var(--text-primary);
  --el-button-bg-color: color-mix(in srgb, var(--accent-soft) 45%, var(--panel-bg));
  --el-button-border-color: color-mix(in srgb, var(--accent) 24%, var(--panel-border));
  --el-button-hover-text-color: var(--advanced-trigger-accent);
  --el-button-hover-bg-color: var(--accent-soft);
  --el-button-hover-border-color: color-mix(in srgb, var(--accent) 48%, var(--panel-border));
  --el-button-active-text-color: var(--advanced-trigger-accent);
  --el-button-active-bg-color: color-mix(in srgb, var(--accent) 16%, var(--accent-soft));
  --el-button-active-border-color: var(--el-button-hover-border-color);
  --el-button-disabled-bg-color: var(--panel-bg);
  --el-button-disabled-border-color: var(--panel-border);
  --el-button-disabled-text-color: var(--text-secondary);
  flex: none;
  padding-inline: 9px;
  border-radius: var(--radius-sm);
  font-weight: 550;
}
.advanced-trigger:not(:disabled) :deep(.el-icon) {
  color: var(--advanced-trigger-accent);
}
.advanced-trigger:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}
.target-form {
  display: grid;
  flex: none;
}
.form-grid,
.static-address-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 2px 10px;
}
.form-grid {
  row-gap: 8px;
}
.is-address-list-expanded .form-grid {
  row-gap: 5px;
}
.static-address-grid {
  grid-column: 1 / -1;
}
.static-address-grid :deep(.el-form-item__label) {
  width: fit-content;
  max-width: 100%;
}
.address-position {
  color: var(--text-secondary);
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}
.address-input-shell {
  position: relative;
  width: 100%;
}
.address-input-shell.is-compact {
  overflow: hidden;
  border-radius: var(--el-input-border-radius, var(--el-border-radius-base));
  background: var(--input-bg);
  box-shadow: 0 0 0 1px var(--input-border) inset;
}
.address-input-shell.is-compact:hover {
  box-shadow: 0 0 0 1px var(--accent) inset;
}
.address-input-shell.is-compact :deep(.el-textarea__inner) {
  overflow: hidden;
  background: transparent;
  box-shadow: none;
}
.address-input-shell.has-stepper :deep(.el-textarea__inner) {
  padding-inline-end: 30px;
}
.address-outgoing-clip {
  position: absolute;
  inset: 1px 11px;
  display: grid;
  align-items: center;
  overflow: hidden;
  color: var(--input-text);
  font-size: var(--el-font-size-base);
  white-space: nowrap;
  pointer-events: none;
}
.has-stepper .address-outgoing-clip {
  inset-inline-end: 30px;
}
.address-stepper {
  position: absolute;
  z-index: 1;
  inset-block: 1px;
  inset-inline-end: 3px;
  display: grid;
  grid-template-rows: repeat(2, 1fr);
  width: 24px;
}
.address-stepper button {
  display: grid;
  place-items: center;
  padding: 0;
  border: 0;
  border-radius: 4px;
  font-size: 11px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}
.address-stepper button:hover {
  color: var(--accent);
}
.address-stepper button:active :deep(svg) {
  transform: scale(0.88);
}
.address-stepper button:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}
.ipv4-list-hint {
  grid-column: 1 / -1;
  margin: 2px 3px 5px;
  color: var(--text-secondary);
  font-size: 11px;
  line-height: 1.45;
}
.ipv4-list-field {
  min-width: 0;
}
.ipv4-list-field :deep(.el-textarea__inner) {
  padding: 6px 11px;
  background: var(--input-bg);
  color: var(--input-text);
  line-height: 20px;
  box-shadow: 0 0 0 1px var(--input-border) inset;
}
.ipv4-list-field :deep(.el-textarea__inner:focus) {
  box-shadow: 0 0 0 1px var(--input-focus-border) inset;
}
.ipv4-list-field :deep(.el-form-item__error) {
  position: static;
  width: 100%;
  line-height: 1.4;
}
.target-form :deep(.el-form-item) {
  margin-bottom: 0;
}
.target-form :deep(.el-form-item--label-top > .el-form-item__label) {
  display: block;
  margin-bottom: 3px !important;
  margin-left: 3px !important;
  font-size: 12px;
}
.target-form :deep(.el-input__wrapper),
.dns-input :deep(.el-input__wrapper) {
  background: var(--input-bg) !important;
  box-shadow: 0 0 0 1px var(--input-border) inset;
  transition: box-shadow 0.16s ease;
}
.target-form :deep(.el-input__wrapper:hover),
.dns-input :deep(.el-input__wrapper:hover) {
  box-shadow: 0 0 0 1px var(--accent) inset;
}
.target-form :deep(.el-input__wrapper.is-focus),
.dns-input :deep(.el-input__wrapper.is-focus) {
  box-shadow: 0 0 0 1px var(--accent) inset, 0 0 0 3px var(--accent-soft);
}
.target-form :deep(.el-input__inner),
.dns-input :deep(.el-input__inner) {
  color: var(--input-text);
}
.dns-section {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-bottom: 6px;
}
.dns-section-title {
  flex: none;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
}
.dns-section::after {
  content: '';
  flex: 1;
  height: 1px;
  background: var(--panel-border);
}
.dns-row {
  display: flex;
  gap: 8px;
  align-items: center;
}
.dns-input {
  flex: 1;
}
.dns-input :deep(.el-input__wrapper) {
  min-height: 32px;
}
.actions {
  display: flex;
  flex: none;
  align-items: center;
  gap: 8px;
  margin-bottom: 8px;
  padding-top: 18px;
  border-top: 1px solid var(--panel-border);
}
/* 次按钮去掉浅色实底，保持透明（主按钮保留实色） */
.dns-row :deep(.el-button),
.actions :deep(.el-button:not(.el-button--primary)) {
  background: transparent;
}

.profile-col {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}
.profile-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 8px;
  padding-bottom: 6px;
  border-bottom: 1px solid var(--panel-border);
}
.profile-header .card-title {
  margin-bottom: 0;
}
.profile-list {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 8px;
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
}
.profile-indicator {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  z-index: 0;
  height: 0;
  opacity: 0;
  border: 1px solid var(--accent);
  border-radius: var(--radius-sm);
  background: var(--accent-soft);
  box-shadow: 0 2px 10px color-mix(in srgb, var(--accent) 14%, transparent);
  transform-origin: center center;
  will-change: transform, height, opacity;
  pointer-events: none;
}
.profile-item {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  min-width: 0;
  border: 1px solid var(--panel-border);
  border-radius: var(--radius-sm);
  padding: 8px;
  background: transparent;
  cursor: pointer;
  transition: border-color 0.15s;
}
.profile-item:hover {
  border-color: var(--accent);
}
/* 选中项边框由跟随指示器承担，自身边框透明，避免圆角处内外双线 */
.profile-item.active,
.profile-item.active:hover {
  border-color: transparent;
}
.profile-item:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}
:global(.adapter-tip.profile-preview-tooltip.el-popper) {
  padding: 0 !important;
}
.profile-preview {
  box-sizing: border-box;
  width: min(262px, calc(100vw - 36px));
  max-block-size: min(60vh, 360px);
  overflow-y: auto;
  padding: 10px 12px;
  font-size: 12px;
  line-height: 1.45;
  font-variant-numeric: tabular-nums;
  overflow-wrap: anywhere;
}
.profile-preview-header {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  padding-block-end: 8px;
  border-bottom: 1px solid var(--panel-border);
}
.profile-preview-header strong {
  font-size: 13px;
  font-weight: 650;
}
.profile-preview-header span {
  flex: none;
  color: var(--text-secondary);
}
.profile-preview-note {
  margin: 8px 0 0;
  color: var(--text-secondary);
}
.profile-preview-addresses {
  width: 100%;
  margin-block: 6px 0;
  border-collapse: collapse;
  table-layout: fixed;
}
.profile-preview-addresses th,
.profile-preview-addresses td {
  padding: 2px 8px 2px 0;
  text-align: start;
}
.profile-preview-addresses th,
.profile-preview-details dt,
.profile-preview-details small {
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 500;
}
.profile-preview-details {
  display: grid;
  gap: 4px;
  margin: 7px 0 0;
  padding-block-start: 7px;
  border-top: 1px solid var(--panel-border);
}
.profile-preview-details > div {
  display: grid;
  grid-template-columns: 62px minmax(0, 1fr);
  align-items: baseline;
  gap: 8px;
}
.profile-preview-details dd {
  margin: 0;
}
.profile-preview-details dd > span {
  display: block;
}
.profile-meta {
  position: relative;
  z-index: 1;
  flex: 1;
  min-width: 0;
}
.profile-name {
  font-weight: 600;
  font-size: 13px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.profile-sub {
  font-size: 12px;
  margin-top: 2px;
  line-height: 1.35;
  overflow: hidden;
  word-break: break-all;
}
.profile-ops {
  position: relative;
  z-index: 1;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 0;
}
.profile-ops :deep(.el-button) {
  padding: 3px 3px;
  font-size: 12px;
  margin-left: 0;
}
.profile-ops :deep(.el-button--success) {
  color: var(--success);
}
.profile-ops :deep(.el-button--success:hover) {
  color: var(--success);
  opacity: 0.8;
}
.profile-empty {
  font-size: 12px;
  padding: 16px 8px;
  text-align: center;
}

/* 方案编辑/创建弹窗：字段成组排列，缩短滚动距离 */
:global(.profile-dialog.el-dialog) {
  max-width: calc(100vw - 40px);
  border: 1px solid var(--panel-border-glass);
  border-radius: 16px;
  background: var(--panel-bg);
  box-shadow: 0 24px 72px rgba(0, 0, 0, 0.42);
}
:global(.profile-dialog .el-dialog__header) {
  margin: 0;
  padding: 20px 22px 14px;
  border-bottom: 1px solid var(--panel-border);
}
:global(.profile-dialog .el-dialog__title) {
  font-size: 17px;
  font-weight: 650;
  letter-spacing: 0.01em;
}
:global(.profile-dialog .el-dialog__body) {
  max-height: min(68vh, 620px);
  overflow-y: auto;
  padding: 18px 22px 8px;
}
:global(.profile-dialog .el-dialog__footer) {
  padding: 12px 22px 18px;
  border-top: 1px solid var(--panel-border);
}
.profile-dialog-form {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  column-gap: 14px;
}
.profile-dialog-form .ipv4-list-field {
  margin-bottom: 3px;
}
.profile-dialog-form .ipv4-list-hint {
  margin-bottom: 12px;
}
.profile-dialog-form :deep(.ipv4-list-field .el-textarea__inner) {
  padding-block: 9px;
  border-radius: 8px;
}
.profile-dialog-form :deep(.el-form-item) {
  min-width: 0;
  margin-bottom: 13px;
}
.profile-dialog-form :deep(.el-form-item:nth-child(-n + 2)) {
  grid-column: 1 / -1;
}
.profile-dialog-form :deep(.el-form-item__label) {
  padding-bottom: 5px;
  color: var(--text-secondary);
  font-size: 11px;
  line-height: 1.4;
}
.profile-dialog-form :deep(.el-input__wrapper) {
  min-height: 38px;
  border-radius: 8px;
  background: var(--input-bg) !important;
  box-shadow: 0 0 0 1px var(--input-border) inset;
  transition: box-shadow 0.16s ease;
}
.profile-dialog-form :deep(.el-input__wrapper:hover) {
  box-shadow: 0 0 0 1px var(--accent) inset;
}
.profile-dialog-form :deep(.el-input__wrapper.is-focus) {
  box-shadow: 0 0 0 1px var(--accent) inset, 0 0 0 3px var(--accent-soft);
}
.profile-dialog-form :deep(.el-radio-group) {
  display: flex;
  gap: 8px;
}
.profile-dialog-form :deep(.el-radio) {
  margin: 0;
  padding: 7px 10px;
  border: 1px solid var(--panel-border);
  border-radius: 8px;
  background: var(--app-bg);
}
.profile-dialog-form :deep(.el-radio.is-checked) {
  border-color: color-mix(in srgb, var(--accent) 55%, transparent);
  background: var(--accent-soft);
}
.profile-dialog-form :deep(.el-radio__label) {
  font-size: 11px;
}
:global(.profile-dialog .el-dialog__footer .el-button) {
  min-width: 88px;
  height: 34px;
  border-radius: 8px;
  font-size: 11px;
  font-weight: 550;
}

@media (max-width: 620px) {
  .profile-dialog-form {
    grid-template-columns: 1fr;
  }
  .profile-dialog-form :deep(.el-form-item) {
    grid-column: 1 / -1;
  }
}

@media (max-width: 1000px) {
  .detail-wrap {
    overflow-y: auto;
  }
  .current-card {
    flex: none;
  }
  .target-grid {
    grid-template-columns: 1fr;
    grid-template-rows: auto auto;
    flex: none;
  }
  .form-body, .profile-list {
    flex: none;
  }
}

@media (min-width: 1001px) {
  .form-body {
    container-type: size;
  }
  .form-grid {
    row-gap: clamp(5px, calc((100cqh - 260px) / 2), 16px);
  }
}

/* 高级 IP 设置弹窗 */
:global(.advanced-dialog.el-dialog) {
  --adv-inset: 16px;
  --adv-control-height: 30px;
  --adv-button-height: 28px;
  --adv-table-head-height: 28px;
  --adv-accent-text: light-dark(#36506e, #b2c8e3);
  --adv-focus-ring: light-dark(#536f90, #91afd2);
  --adv-danger-text: light-dark(#863440, #eaa0a6);
  --adv-muted-text: color-mix(in srgb, var(--text-secondary) 82%, var(--text-primary));
  --adv-row-hover: color-mix(in srgb, var(--panel-border) 34%, var(--panel-bg));
  --adv-selected-surface: color-mix(in srgb, var(--panel-border) 66%, var(--panel-bg));
  --adv-editor-line: color-mix(in srgb, var(--text-secondary) 16%, var(--panel-border));
  --adv-primary-bg: light-dark(#385373, #405d7f);
  --adv-primary-hover: light-dark(#2f4968, #4b698c);
  --adv-primary-pressed: light-dark(#283f5a, #527093);
  --input-hover-border: var(--adv-focus-ring);
  --input-focus-border: var(--adv-focus-ring);
  display: flex;
  flex-direction: column;
  max-width: calc(100vw - 24px);
  max-height: calc(100dvh - 16px);
  padding: 0;
  overflow: hidden;
  border: 1px solid var(--panel-border);
  border-radius: var(--radius);
  background-color: var(--panel-bg) !important;
  color: var(--text-primary);
  box-shadow: 0 20px 56px rgb(0 0 0 / 24%);
}
:global(.advanced-dialog .el-dialog__header) {
  flex: none;
  margin: 0;
  padding: 11px var(--adv-inset) 9px;
  border-bottom: 1px solid var(--panel-border);
}
:global(.advanced-dialog .el-dialog__body) {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  align-content: start;
  gap: 8px;
  min-height: 0;
  padding: 10px var(--adv-inset);
  overflow-y: auto;
  color: inherit;
  font-size: 13px;
}
.adv-title {
  margin: 0;
  padding-inline-end: 34px;
  font-size: 16px;
  font-weight: 650;
  line-height: 1.4;
}
.adv-adapter {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 6px;
  padding: 4px 8px;
  border-radius: var(--radius-sm);
  background: var(--app-bg);
}
.adv-adapter-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  min-width: 0;
  gap: 2px 10px;
  margin: 0;
  line-height: 1.4;
  overflow-wrap: anywhere;
}
.adv-adapter-name {
  color: var(--text-primary);
  font-size: 13px;
  font-weight: 600;
}
.adv-adapter-hardware {
  color: var(--adv-muted-text);
  font-size: 12px;
}
.adv-section {
  display: grid;
  gap: 6px;
  min-width: 0;
}
.adv-section + .adv-section {
  padding-top: 8px;
  border-top: 1px solid var(--panel-border);
}
.adv-section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-height: 26px;
}
.adv-section-title {
  margin: 0;
  font-size: 14px;
  font-weight: 650;
  color: var(--text-primary);
}
.adv-section-note {
  color: var(--adv-muted-text);
  font-size: 12px;
  font-weight: 400;
}
.adv-section-action.el-button,
.adv-form-actions .el-button:not(.el-button--primary) {
  --el-button-text-color: var(--adv-action-text, var(--adv-muted-text));
  --el-button-bg-color: var(--panel-bg);
  --el-button-border-color: var(--adv-editor-line);
  --el-button-hover-text-color: var(--el-button-text-color);
  --el-button-hover-bg-color: color-mix(in srgb, var(--el-button-text-color) 12%, var(--panel-bg));
  --el-button-hover-border-color: color-mix(in srgb, var(--el-button-text-color) 32%, var(--panel-border));
  --el-button-active-text-color: var(--el-button-text-color);
  --el-button-active-bg-color: color-mix(in srgb, var(--el-button-text-color) 21%, var(--panel-bg));
  --el-button-active-border-color: var(--el-button-hover-border-color);
}
.adv-section-action.el-button {
  --adv-action-text: var(--adv-accent-text);
  flex: none;
  height: 26px;
  padding-inline: 8px;
  border-radius: var(--radius-sm);
}
.adv-metric-auto {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  color: var(--adv-muted-text);
  cursor: pointer;
}
.adv-metric-auto .el-switch {
  --el-switch-on-color: var(--adv-primary-bg);
}
.adv-gw-metric-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 4px 8px;
}
.adv-gw-auto {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  cursor: pointer;
}
.adv-gw-auto input {
  margin: 0;
  accent-color: var(--adv-primary-bg);
}
.adv-gw-auto input:focus-visible {
  outline: 2px solid var(--adv-focus-ring);
  outline-offset: 2px;
}
.adv-metric-manual {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 4px 10px;
}
.adv-metric-manual > :is(label, .adv-error) {
  grid-column: 1 / -1;
}
.adv-records {
  min-width: 0;
  overflow: hidden;
  border: 1px solid var(--panel-border);
  border-radius: var(--radius-sm);
  background: var(--panel-bg);
  transition: border-color 160ms ease-out;
}
.adv-records.is-editor-open {
  border-color: var(--adv-editor-line);
}
.adv-addresses {
  max-height: min(232px, 38vh);
  overflow: auto;
  scroll-padding-block-start: var(--adv-table-head-height);
}
.adv-table {
  width: 100%;
  min-width: 308px;
  table-layout: fixed;
  border-spacing: 0;
  text-align: left;
  font-variant-numeric: tabular-nums;
}
.adv-table :is(th, td) {
  padding: 0 12px;
  white-space: nowrap;
}
.adv-table th {
  position: sticky;
  top: 0;
  z-index: 1;
  height: var(--adv-table-head-height);
  border-bottom: 1px solid var(--panel-border);
  background: var(--app-bg);
  color: var(--adv-muted-text);
  font-weight: 500;
}
.adv-table th:first-child {
  width: 40%;
}
.adv-table td {
  height: 34px;
  transition: background-color 160ms ease-out;
}
.adv-table tbody tr + tr td {
  border-top: 1px solid var(--panel-border);
}
.adv-table tbody tr:not(.is-editing, :has(.adv-empty)):hover > td {
  background-color: var(--adv-row-hover);
}
.adv-table tbody tr.is-editing > td {
  padding-block: 3px;
  vertical-align: top;
  background-color: var(--adv-selected-surface);
}
.adv-inline-field {
  --adv-inline-input-inset: 6px;
  display: grid;
  align-content: center;
  gap: 3px;
  min-height: var(--adv-button-height);
}
.adv-inline-field .el-input {
  --el-input-height: var(--adv-button-height);
  font-size: inherit;
}
.adv-inline-field :deep(.el-input__wrapper) {
  padding-inline: var(--adv-inline-input-inset);
}
.adv-inline-field > .el-input {
  margin-inline-start: calc(-1 * var(--adv-inline-input-inset));
  inline-size: calc(100% + var(--adv-inline-input-inset));
}
.adv-inline-field .adv-error {
  white-space: normal;
}
.adv-inline-metric {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px 12px;
}
.adv-inline-metric .adv-gw-auto {
  flex: none;
  color: var(--adv-muted-text);
  font-size: 12px;
}
.adv-inline-metric .el-input {
  flex: 0 1 60px;
  max-inline-size: 60px;
}
.adv-table .adv-empty {
  color: var(--text-secondary);
  text-align: center;
}
.adv-action-column {
  width: 104px;
}
.adv-action-column,
.adv-row-actions {
  text-align: right;
}
.adv-row-actions .el-button {
  min-height: 26px;
  margin: 0;
  padding-inline: 5px;
  border-radius: var(--el-border-radius-base);
  font-size: inherit;
}
.adv-row-actions .el-button + .el-button {
  margin-inline-start: 4px;
}
.adv-row-actions .el-button.is-link {
  --el-button-text-color: var(--adv-action-text, var(--text-primary));
  --el-button-hover-link-text-color: var(--el-button-text-color);
  --el-button-active-color: var(--el-button-text-color);
  --el-button-disabled-text-color: var(--text-secondary);
}
.adv-edit {
  --adv-action-text: var(--success);
}
.adv-delete {
  --adv-action-text: var(--danger);
}
.adv-row-actions .el-button.is-link:enabled:hover {
  background-color: color-mix(in srgb, var(--el-button-text-color) 16%, var(--panel-bg));
}
.adv-row-actions .el-button.is-link:enabled:active {
  background-color: color-mix(in srgb, var(--el-button-text-color) 24%, var(--panel-bg));
}
.adv-table tr.is-editing .adv-row-actions .el-button {
  height: 26px;
}
.adv-row-actions .el-button--primary.is-loading > span {
  font-size: 0;
}
.adv-row-actions .el-button--primary.is-loading > .el-icon {
  margin-inline-end: 0;
}
.adv-editor {
  padding: 7px 10px;
  border: 1px solid var(--panel-border);
  border-radius: var(--radius-sm);
  background: var(--app-bg);
}
.adv-record-editor {
  border: 0;
  border-top: 1px solid var(--adv-editor-line);
  border-radius: 0;
  padding-inline: 12px;
}
.adv-editor-reveal {
  display: grid;
  grid-template-rows: 1fr;
}
.adv-editor-clip {
  min-block-size: 0;
  overflow: clip;
}
.adv-reveal-enter-active,
.adv-reveal-leave-active {
  transition: grid-template-rows 220ms cubic-bezier(0.22, 0.72, 0.32, 1);
}
.adv-reveal-enter-active .adv-editor-clip {
  transition: opacity 175ms ease-out;
}
.adv-reveal-leave-active .adv-editor-clip {
  transition: opacity 145ms ease-in;
}
.adv-reveal-enter-from,
.adv-reveal-leave-to {
  grid-template-rows: 0fr;
}
.adv-reveal-enter-from .adv-editor-clip,
.adv-reveal-leave-to .adv-editor-clip {
  opacity: 0;
}
.adv-editor-title {
  margin: 0 0 5px;
  color: var(--text-primary);
  font-size: inherit;
  font-weight: 600;
}
.adv-form {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.adv-field {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 3px;
}
.adv-editor label {
  color: var(--adv-muted-text);
}
.adv-editor .el-input {
  --el-input-height: var(--adv-control-height);
  font-size: inherit;
}
:is(.adv-editor, .adv-inline-field) .is-invalid :deep(.el-input__wrapper) {
  box-shadow: 0 0 0 1px var(--adv-danger-text) inset;
}
:is(.adv-editor, .adv-inline-field) .is-invalid :deep(.el-input__wrapper.is-focus) {
  outline: 2px solid var(--adv-danger-text);
  outline-offset: -2px;
}
.adv-error {
  margin: 0;
  color: var(--adv-danger-text);
}
.adv-form-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
.adv-form + .adv-form-actions {
  margin-top: 5px;
  padding-top: 3px;
  border-top: 1px solid var(--panel-border);
}
.adv-form-actions .el-button {
  height: var(--adv-button-height);
  margin: 0;
  padding: 0 10px;
  font-size: 12px;
}
:is(.adv-form-actions, .adv-row-actions) .el-button--primary {
  --el-button-bg-color: var(--adv-primary-bg);
  --el-button-border-color: var(--adv-primary-bg);
  --el-button-hover-bg-color: var(--adv-primary-hover);
  --el-button-hover-border-color: var(--adv-primary-hover);
  --el-button-active-bg-color: var(--adv-primary-pressed);
  --el-button-active-border-color: var(--adv-primary-pressed);
  --el-button-disabled-bg-color: var(--panel-border);
  --el-button-disabled-border-color: var(--panel-border);
  --el-button-disabled-text-color: var(--adv-muted-text);
}
.adv-row-actions .el-button--primary {
  min-inline-size: 38px;
}
:is(.adv-row-actions, .adv-form-actions) .el-button.adv-cancel {
  --el-button-text-color: var(--accent);
  --el-button-bg-color: var(--panel-bg);
  --el-button-border-color: color-mix(in srgb, var(--accent) 38%, var(--panel-border));
  --el-button-hover-text-color: var(--accent);
  --el-button-hover-bg-color: color-mix(in srgb, var(--accent) 12%, var(--panel-bg));
  --el-button-hover-border-color: color-mix(in srgb, var(--accent) 50%, var(--panel-border));
  --el-button-active-text-color: var(--accent);
  --el-button-active-bg-color: color-mix(in srgb, var(--accent) 20%, var(--panel-bg));
  --el-button-active-border-color: color-mix(in srgb, var(--accent) 62%, var(--panel-border));
  --el-button-disabled-text-color: var(--adv-muted-text);
  --el-button-disabled-bg-color: var(--panel-bg);
  --el-button-disabled-border-color: var(--adv-editor-line);
}
:is(.adv-section-action.el-button, .adv-row-actions .el-button, .adv-form-actions .el-button) {
  transition: background-color 140ms ease-out, border-color 140ms ease-out, color 140ms ease-out;
}
:is(.adv-section-action.el-button, .adv-row-actions .el-button, .adv-form-actions .el-button):focus-visible {
  outline: 2px solid var(--adv-focus-ring);
  outline-offset: 1px;
}

@media (prefers-reduced-motion: reduce) {
  .adv-records,
  .adv-table td,
  .adv-section-action.el-button,
  .adv-row-actions .el-button,
  .adv-form-actions .el-button,
  .adv-reveal-enter-active,
  .adv-reveal-leave-active,
  .adv-reveal-enter-active .adv-editor-clip,
  .adv-reveal-leave-active .adv-editor-clip,
  .profile-indicator {
    transition: none;
  }
}

@media (max-width: 430px) {
  :global(.advanced-dialog.el-dialog) {
    --adv-inset: 12px;
  }
  .adv-table :is(th, td) {
    padding-inline: 8px;
  }
  .adv-form {
    grid-template-columns: 1fr;
  }
  .adv-action-column {
    width: 88px;
  }
}
</style>