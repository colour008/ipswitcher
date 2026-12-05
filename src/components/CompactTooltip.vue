<script setup lang="ts">
import type { ElTooltipProps } from 'element-plus';

withDefaults(defineProps<{
	text?: string;
	placement?: ElTooltipProps['placement'];
	showAfter?: number;
}>(), { placement: 'top', showAfter: 350 });
</script>

<template>
	<el-tooltip :content="text" :disabled="!text && !$slots.content" effect="light" :placement="placement"
		popper-class="compact-tooltip" :trigger="['hover', 'focus']" :trigger-keys="[]"
		:show-arrow="false" :offset="6" :show-after="showAfter" :hide-after="120">
		<template v-if="$slots.content" #content><slot name="content" /></template>
		<slot />
	</el-tooltip>
</template>

<style scoped>
:global(.compact-tooltip.el-popper.is-light) {
	min-height: 0;
	max-width: min(248px, calc(100vw - 24px));
	padding: 4px 8px;
	border: 1px solid var(--description-border);
	border-radius: 6px;
	background: color-mix(in srgb, var(--panel-bg) 97%, var(--text-primary));
	color: var(--text-primary);
	box-shadow: 0 4px 14px rgb(0 0 0 / 16%);
	font-size: 11px;
	line-height: 1.4;
	overflow-wrap: anywhere;
}
@media (prefers-reduced-motion: reduce) {
	:global(.compact-tooltip.el-popper) { transition: none; }
}
</style>
