<script setup lang="ts">
defineProps<{ value?: string; index: number }>();
</script>

<template>
	<span class="address-roll">
		<Transition name="address-roll">
			<span :key="index" class="address-roll-text">{{ value || '-' }}</span>
		</Transition>
	</span>
</template>

<style scoped>
.address-roll {
	display: inline-grid;
	max-inline-size: 100%;
	min-inline-size: 0;
	overflow: hidden;
	vertical-align: bottom;
	font-variant-numeric: tabular-nums;
}
.address-roll-text {
	grid-area: 1 / 1;
	min-inline-size: 0;
	overflow: hidden;
	text-overflow: ellipsis;
	white-space: nowrap;
}
.address-roll-enter-active,
.address-roll-leave-active {
	transition: transform 240ms cubic-bezier(0.22, 0.72, 0.32, 1), opacity 180ms ease-out;
}
.address-roll-enter-from {
	transform: translateY(100%);
	opacity: 0;
}
.address-roll-leave-to {
	transform: translateY(-100%);
	opacity: 0;
}
@media (prefers-reduced-motion: reduce) {
	.address-roll-enter-active,
	.address-roll-leave-active {
		transition: none;
	}
}
</style>
