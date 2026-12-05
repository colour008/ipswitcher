import { computed, onMounted, onUnmounted, ref, watch, watchEffect, type Ref } from 'vue';
import type { Ipv4Entry } from '@/types';

export function useAddressRotation(rows: Readonly<Ref<Ipv4Entry[]>>, sourceKey: () => string) {
	const index = ref(0);
	const paused = ref(false);
	const hovering = ref(false);
	const resumeWhileHovered = ref(false);
	const reducedMotion = ref(false);
	const visible = ref(true);
	const multiple = computed(() => rows.value.length > 1);
	const current = computed(() => rows.value[index.value] ?? rows.value[0]);
	const motion = window.matchMedia('(prefers-reduced-motion: reduce)');

	function syncPreferences() {
		reducedMotion.value = motion.matches;
		visible.value = !document.hidden;
	}

	function step(direction: number) {
		if (!multiple.value) return;
		const count = rows.value.length;
		index.value = (index.value + direction + count) % count;
	}

	function toggle() {
		if (reducedMotion.value) {
			step(1);
			return;
		}
		paused.value = !paused.value;
		resumeWhileHovered.value = !paused.value && hovering.value;
	}

	watch(() => JSON.stringify([sourceKey(), rows.value]), () => {
		index.value = 0;
	});
	watch(hovering, (active) => {
		if (!active) resumeWhileHovered.value = false;
	}, { flush: 'sync' });
	watchEffect((onCleanup) => {
		if (!multiple.value || paused.value || (hovering.value && !resumeWhileHovered.value)
			|| reducedMotion.value || !visible.value) return;
		const timer = window.setInterval(() => step(1), 3500);
		onCleanup(() => window.clearInterval(timer));
	});

	syncPreferences();
	onMounted(() => {
		motion.addEventListener('change', syncPreferences);
		document.addEventListener('visibilitychange', syncPreferences);
	});
	onUnmounted(() => {
		motion.removeEventListener('change', syncPreferences);
		document.removeEventListener('visibilitychange', syncPreferences);
	});

	return { index, current, multiple, paused, hovering, reducedMotion, step, toggle };
}
