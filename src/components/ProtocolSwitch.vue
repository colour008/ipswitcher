<script setup lang="ts" generic="T extends string">
import { useId } from 'vue';

type Option = { value: T; label: string };

defineProps<{
	options: readonly [Option, Option];
	label: string;
	disabled?: boolean;
}>();

const model = defineModel<T>({ required: true });
const name = useId();
</script>

<template>
	<div class="protocol-switch" :class="{ 'is-disabled': disabled }" role="radiogroup" :aria-label="label">
		<span class="protocol-thumb" :class="{ 'is-right': model === options[1].value }" aria-hidden="true"></span>
		<label v-for="option in options" :key="option.value" class="protocol-option"
			:class="{ 'is-on': model === option.value }">
			<input v-model="model" type="radio" :name="name" :value="option.value" :disabled="disabled" />
			{{ option.label }}
		</label>
	</div>
</template>

<style scoped>
.protocol-switch {
	flex: none;
	position: relative;
	display: grid;
	grid-template-columns: 1fr 1fr;
	align-items: center;
	gap: 2px;
	padding: 2px;
	background: var(--app-bg);
	border: 1px solid var(--panel-border);
	border-radius: 999px;
}
.protocol-thumb {
	position: absolute;
	top: 2px;
	bottom: 2px;
	left: 2px;
	width: calc((100% - 6px) / 2);
	border-radius: 999px;
	background: var(--accent);
	box-shadow: 0 2px 8px color-mix(in srgb, var(--accent) 38%, transparent);
	transition: transform 0.3s cubic-bezier(0.34, 0.8, 0.4, 1);
}
.protocol-thumb.is-right {
	transform: translateX(calc(100% + 2px));
}
.protocol-option {
	position: relative;
	z-index: 1;
	display: inline-flex;
	align-items: center;
	justify-content: center;
	height: 24px;
	padding: 0 12px;
	border: 0;
	border-radius: 999px;
	background: transparent;
	color: var(--text-secondary);
	font-size: 11px;
	font-weight: 550;
	line-height: 1;
	cursor: pointer;
	transition: color 0.28s ease;
}
.protocol-option input {
	position: absolute;
	width: 1px;
	height: 1px;
	margin: 0;
	opacity: 0;
}
.protocol-switch:not(.is-disabled) .protocol-option:hover:not(.is-on) {
	color: var(--text-primary);
}
.protocol-option.is-on {
	color: #fff;
}
.protocol-option:has(input:focus-visible) {
	outline: 2px solid var(--accent);
	outline-offset: 1px;
}
.protocol-switch.is-disabled {
	opacity: 0.6;
}
.protocol-switch.is-disabled .protocol-option {
	cursor: not-allowed;
}
@media (prefers-reduced-motion: reduce) {
	.protocol-thumb,
	.protocol-option {
		transition: none;
	}
}
</style>
