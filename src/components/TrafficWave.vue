
<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue';

const props = defineProps<{
	plot: { upload: string; download: string };
	visibleSamples: number;
	sampleMs: number;
	epoch: number;
	animate?: boolean;
}>();
const wave = ref<HTMLElement | null>(null);
const canvas = ref<HTMLCanvasElement | null>(null);
const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');

// 右侧多画一个采样间距，让新点从裁切区域外滑入。
const slide = computed(() => '-' + (100 / props.visibleSamples) + '%');
const plotWidth = computed(() => 120 * props.visibleSamples / (props.visibleSamples - 1));
const canvasStyle = computed(() => ({
	width: (100 * props.visibleSamples / (props.visibleSamples - 1)) + '%',
	transform: 'translateX(' + slide.value + ')',
}));
let context: CanvasRenderingContext2D | null = null;
let sliding: Animation | undefined;
let resizeObserver: ResizeObserver | undefined;
let themeObserver: MutationObserver | undefined;
let uploadColor = '';
let downloadColor = '';

function paint() {
	if (!context) return;
	const { width, height } = context.canvas;
	context.setTransform(width / plotWidth.value, 0, 0, height / 30, 0, 0);
	context.clearRect(0, 0, plotWidth.value, 30);
	context.lineWidth = 0.43;
	context.lineCap = 'round';
	context.lineJoin = 'round';

	const series = [
		{ path: props.plot.upload, color: uploadColor },
		{ path: props.plot.download, color: downloadColor },
	];
	context.globalAlpha = 0.16;
	for (const { path, color } of series) {
		context.fillStyle = color;
		context.fill(new Path2D(path + ' L' + plotWidth.value + ' 29.75 L0 29.75 Z'));
	}
	context.globalAlpha = 1;
	for (const { path, color } of series) {
		context.strokeStyle = color;
		context.stroke(new Path2D(path));
	}
}

function syncSurface() {
	const element = wave.value;
	if (!context || !element) return;
	const bounds = element.getBoundingClientRect();
	const nextWidth = Math.round(bounds.width * props.visibleSamples / (props.visibleSamples - 1) * window.devicePixelRatio);
	const nextHeight = Math.round(bounds.height * window.devicePixelRatio);
	if (!nextWidth || !nextHeight) return;

	const style = getComputedStyle(element);
	const nextUploadColor = style.getPropertyValue('--accent').trim();
	const nextDownloadColor = style.getPropertyValue('--success').trim();
	const target = context.canvas;
	if (nextWidth === target.width && nextHeight === target.height && nextUploadColor === uploadColor && nextDownloadColor === downloadColor) return;

	if (target.width !== nextWidth) target.width = nextWidth;
	if (target.height !== nextHeight) target.height = nextHeight;
	uploadColor = nextUploadColor;
	downloadColor = nextDownloadColor;
	paint();
}

function stopSlide() {
	sliding?.cancel();
	sliding = undefined;
}

function onMotionPreferenceChange() {
	if (reducedMotion.matches) stopSlide();
}

watch([() => props.plot, () => props.epoch, () => props.animate], ([plot, epoch, animate], [previous, previousEpoch, wasAnimated]) => {
	if (!animate || epoch !== previousEpoch) stopSlide();
	if (plot.upload === previous.upload && plot.download === previous.download) return;

	stopSlide();
	paint();
	if (!canvas.value || !animate || !wasAnimated || epoch !== previousEpoch || reducedMotion.matches) return;

	// 滑动覆盖整个采样间隔，期间只平移已绘制的画布。
	sliding = canvas.value.animate([
		{ transform: 'translateX(0)' },
		{ transform: 'translateX(' + slide.value + ')' },
	], { duration: props.sampleMs, easing: 'linear' });
});

onMounted(() => {
	context = canvas.value?.getContext('2d') ?? null;
	syncSurface();

	if (wave.value) {
		resizeObserver = new ResizeObserver(syncSurface);
		resizeObserver.observe(wave.value);
	}
	themeObserver = new MutationObserver(syncSurface);
	themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ['class'] });
	window.addEventListener('resize', syncSurface);
	reducedMotion.addEventListener('change', onMotionPreferenceChange);
});

onUnmounted(() => {
	stopSlide();
	resizeObserver?.disconnect();
	themeObserver?.disconnect();
	window.removeEventListener('resize', syncSurface);
	reducedMotion.removeEventListener('change', onMotionPreferenceChange);
});
</script>

<template>
	<div ref="wave" class="metric-wave" aria-hidden="true">
		<svg viewBox="0 0 120 30" preserveAspectRatio="none">
			<path class="grid-line" d="M0 .5 H120 M0 7.5 H120 M0 15 H120 M0 22.5 H120 M0 29.75 H120" />
		</svg>
		<canvas ref="canvas" :style="canvasStyle" />
	</div>
</template>

<style scoped>
.metric-wave {
	position: relative;
	overflow: hidden;
	height: 54px;
	pointer-events: none;
}
.metric-wave svg,
.metric-wave canvas {
	display: block;
	height: 100%;
}
.metric-wave svg {
	width: 100%;
}
.metric-wave canvas {
	position: absolute;
	top: 0;
	left: 0;
}
.grid-line {
	fill: none;
	stroke: color-mix(in srgb, var(--panel-border), var(--text-secondary) 28%);
	stroke-width: 1;
	stroke-dasharray: 4 3;
	vector-effect: non-scaling-stroke;
}
</style>

