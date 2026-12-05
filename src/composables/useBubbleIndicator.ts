import { nextTick, onMounted, onScopeDispose, ref, watch, type Ref } from 'vue';

export interface BubbleIndicatorConfig {
  /** 刚度：越大响应越快、越干脆 */
  stiffness: number;
  /** 主方向阻尼：越小回弹越多、越 Q 弹 */
  damping: number;
  /** 另一轴（高度 / 宽度）阻尼：比主方向更稳，减少跨尺寸跳跃时的晃动 */
  crossDamping: number;
  /** 速度拉伸系数：控制滑动过程中的拉长幅度 */
  stretchFactor: number;
  /** 最大拉伸上限（0.18 = 最多拉长 18%） */
  maxStretch: number;
  /** 横向收腰比例：拉长时同步收窄，保持体积感 */
  squeezeRatio: number;
  /** 首次出现渐显时长（ms） */
  fadeDuration: number;
}

export const DEFAULT_BUBBLE_CONFIG: BubbleIndicatorConfig = {
  stiffness: 260,
  damping: 22,
  crossDamping: 34,
  stretchFactor: 0.00042,
  maxStretch: 0.18,
  squeezeRatio: 0.45,
  fadeDuration: 150,
};

export interface BubbleIndicatorOptions {
  /** 滑动方向：vertical 纵向跟随，horizontal 横向跟随 */
  direction?: 'vertical' | 'horizontal';
  /** 在容器内定位当前选中项的选择器 */
  activeSelector: string;
  /** 覆盖默认弹簧参数 */
  config?: Partial<BubbleIndicatorConfig>;
  /** 需要重新测量位置的响应式依赖（返回值参与 deep watch） */
  watchSources?: () => unknown;
}

export interface BubbleIndicator {
  containerRef: Ref<HTMLElement | null>;
  indicatorRef: Ref<HTMLElement | null>;
  syncIndicator: () => void;
  refresh: () => Promise<void>;
}

/**
 * 气泡粘滞（果冻拉伸）跟随指示器：
 * rAF 欠阻尼弹簧驱动位置与尺寸，速度驱动纵向/横向拉丝与另一轴收腰；
 * 目标切换不重置当前速度，支持连续打断；首次聚焦直接就位后仅淡入；
 * 尊重 prefers-reduced-motion。
 */
export function useBubbleIndicator(options: BubbleIndicatorOptions): BubbleIndicator {
  const direction = options.direction ?? 'vertical';
  const horizontal = direction === 'horizontal';
  const cfg = { ...DEFAULT_BUBBLE_CONFIG, ...options.config };

  const containerRef = ref<HTMLElement | null>(null);
  const indicatorRef = ref<HTMLElement | null>(null);

  // 弹簧物理量（普通变量，避免每帧触发响应式重渲染）
  let pos = 0;      // 纵向 top / 横向 left，px
  let size = 0;     // 纵向 height / 横向 width，px
  let vPos = 0;     // 主方向速度 px/s
  let vSize = 0;    // 另一轴速度 px/s
  let targetPos = 0;
  let targetSize = 0;
  let visible = false;
  let opacity = 0;
  let targetOpacity = 0;
  let rafId = 0;
  let lastTick = 0;
  let reduceMotion = false;
  let motionQuery: MediaQueryList | null = null;

  const EPS = 0.5;

  /// 模板 ref 绑到单根组件时可能拿到组件代理，统一回退到根 DOM 元素
  function resolveEl(value: unknown): HTMLElement | null {
    if (!value) return null;
    const el = (value as { $el?: HTMLElement }).$el ?? value;
    return el as HTMLElement;
  }

  function writeFrame() {
    const el = resolveEl(indicatorRef.value);
    if (!el) return;
    const stretch = reduceMotion
      ? 0
      : Math.max(-cfg.maxStretch, Math.min(cfg.maxStretch, vPos * cfg.stretchFactor));
    if (horizontal) {
      const sx = 1 + stretch;
      const sy = 1 - stretch * cfg.squeezeRatio;
      el.style.transform = `translate3d(${pos}px, 0, 0) scale(${sx.toFixed(4)}, ${sy.toFixed(4)})`;
      el.style.width = `${size}px`;
    } else {
      const sy = 1 + stretch;
      const sx = 1 - stretch * cfg.squeezeRatio;
      el.style.transform = `translate3d(0, ${pos}px, 0) scale(${sx.toFixed(4)}, ${sy.toFixed(4)})`;
      el.style.height = `${size}px`;
    }
    el.style.opacity = opacity.toFixed(3);
  }

  function stopLoop() {
    if (rafId) cancelAnimationFrame(rafId);
    rafId = 0;
  }

  function tick(now: number) {
    rafId = 0;
    const dt = Math.min((now - lastTick) / 1000, 0.032);
    lastTick = now;

    // 主方向弹簧
    const ay = -cfg.stiffness * (pos - targetPos) - cfg.damping * vPos;
    vPos += ay * dt;
    pos += vPos * dt;
    // 另一轴弹簧（更高阻尼，紧贴目标尺寸）
    const ah = -cfg.stiffness * (size - targetSize) - cfg.crossDamping * vSize;
    vSize += ah * dt;
    size += vSize * dt;
    // 透明度向目标趋近
    opacity += (targetOpacity - opacity) * Math.min(1, (dt * 1000) / cfg.fadeDuration);

    writeFrame();

    const settled =
      Math.abs(pos - targetPos) < EPS && Math.abs(vPos) < 2 &&
      Math.abs(size - targetSize) < EPS && Math.abs(vSize) < 2 &&
      Math.abs(opacity - targetOpacity) < 0.01;

    if (settled) {
      pos = targetPos;
      size = targetSize;
      vPos = 0;
      vSize = 0;
      opacity = targetOpacity;
      writeFrame();
      return;
    }
    rafId = requestAnimationFrame(tick);
  }

  function startLoop() {
    if (rafId) return;
    lastTick = performance.now();
    rafId = requestAnimationFrame(tick);
  }

  /// 测量当前选中项并把目标交给弹簧；首次聚焦直接就位后淡入，不从列表边缘飞入
  function syncIndicator() {
    const list = resolveEl(containerRef.value);
    if (!list) return;
    const active = list.querySelector(options.activeSelector) as HTMLElement | null;

    if (!active) {
      visible = false;
      targetOpacity = 0;
      if (reduceMotion) {
        opacity = 0;
        writeFrame();
      } else {
        startLoop();
      }
      return;
    }

    // 优先对齐可见按钮内框（EP radio-button 的 inner），回退到根元素；
    // 用 getBoundingClientRect 实测渲染外框，避免 offsetWidth/offsetParent 偏差导致边框被相邻项遮挡
    const box =
      (active.querySelector('.el-radio-button__inner') as HTMLElement | null) ?? active;
    const listRect = list.getBoundingClientRect();
    const boxRect = box.getBoundingClientRect();
    const nextPos = horizontal
      ? boxRect.left - listRect.left
      : boxRect.top - listRect.top;
    const nextSize = horizontal ? boxRect.width : boxRect.height;
    const firstEnter = !visible;
    visible = true;
    targetPos = nextPos;
    targetSize = nextSize;
    targetOpacity = 1;

    if (reduceMotion || firstEnter) {
      // 首次入场 / 减弱动效：直接对齐目标，不携带旧位置飞入
      pos = targetPos;
      size = targetSize;
      vPos = 0;
      vSize = 0;
      if (reduceMotion) {
        opacity = 1;
        writeFrame();
        return;
      }
      if (firstEnter) opacity = 0;
    }
    startLoop();
  }

  async function refresh() {
    await nextTick();
    syncIndicator();
  }

  function onMotionChange() {
    reduceMotion = motionQuery?.matches ?? false;
    syncIndicator();
  }

  function onResize() {
    syncIndicator();
  }

  onMounted(() => {
    motionQuery = window.matchMedia('(prefers-reduced-motion: reduce)');
    reduceMotion = motionQuery.matches;
    motionQuery.addEventListener('change', onMotionChange);
    window.addEventListener('resize', onResize);
    void refresh();
  });

  onScopeDispose(() => {
    motionQuery?.removeEventListener('change', onMotionChange);
    window.removeEventListener('resize', onResize);
    stopLoop();
  });

  if (options.watchSources) {
    watch(options.watchSources, () => { void refresh(); }, { deep: true });
  }

  return { containerRef, indicatorRef, syncIndicator, refresh };
}
