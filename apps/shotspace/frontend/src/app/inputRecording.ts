import type { InputEvent, MouseButton } from './planTypes';

/** 低于该间隔视为连续操作，不生成延迟事件。 */
export const MIN_RECORDED_DELAY_MS = 50;

const mouseButtonLabels: Record<MouseButton, string> = {
  left: '左键',
  middle: '中键',
  right: '右键',
};

const keyLabels: Record<string, string> = {
  Control: 'Ctrl',
  Meta: 'Win',
  AltGraph: 'AltGr',
};

/** 带时间戳的录制事件；时间戳用于还原操作间隔。 */
export interface TimedInputEvent {
  at: number;
  event: InputEvent;
}

/** 比较前后两次按住键集合，得到新按下与松开的键。 */
export function diffHeldKeys(
  previous: readonly string[],
  next: readonly string[],
): { pressed: string[]; released: string[] } {
  const before = new Set(previous);
  const after = new Set(next);
  return {
    pressed: next.filter((key) => !before.has(key)),
    released: previous.filter((key) => !after.has(key)),
  };
}

/** 把按住键变化展开成按下 / 抬起事件。 */
export function keyEventsAt(
  previous: readonly string[],
  next: readonly string[],
  at: number,
): TimedInputEvent[] {
  const { pressed, released } = diffHeldKeys(previous, next);
  return [
    ...released.map((key) => ({
      at,
      event: { kind: 'key' as const, key, pressed: false },
    })),
    ...pressed.map((key) => ({
      at,
      event: { kind: 'key' as const, key, pressed: true },
    })),
  ];
}

/** 按录制时间插入延迟事件；过短的间隔不记录。 */
export function withDelays(
  events: readonly TimedInputEvent[],
  minDelayMs = MIN_RECORDED_DELAY_MS,
): InputEvent[] {
  const result: InputEvent[] = [];
  let previousAt: number | null = null;
  for (const item of events) {
    if (previousAt !== null) {
      const delay = Math.round(item.at - previousAt);
      if (delay >= minDelayMs) {
        result.push({ kind: 'delay', milliseconds: delay });
      }
    }
    result.push(item.event);
    previousAt = item.at;
  }
  return result;
}

/** 浏览器 MouseEvent.button 映射到方案模型。 */
export function mouseButtonFromEvent(button: number): MouseButton | null {
  if (button === 0) return 'left';
  if (button === 1) return 'middle';
  if (button === 2) return 'right';
  return null;
}

/** 键鼠序列中的延迟总时长。 */
export function totalDelay(input?: readonly InputEvent[] | null): number {
  return (input ?? []).reduce(
    (total, event) =>
      event.kind === 'delay' ? total + event.milliseconds : total,
    0,
  );
}

/** 延迟的紧凑显示，与设计图一致始终使用毫秒。 */
export function formatDelay(milliseconds: number): string {
  return `${milliseconds} ms`;
}

/** 是否包含键盘或鼠标动作（纯延迟步骤不算）。 */
export function hasKeyMouseInput(
  input?: readonly InputEvent[] | null,
): boolean {
  return Boolean(
    input?.some(
      (event) => event.kind === 'key' || event.kind === 'mouseButton',
    ),
  );
}

/** 按按下顺序汇总全部键鼠动作，用于步骤标签与自动命名。 */
export function summarizeInputActions(
  input?: readonly InputEvent[] | null,
): { label: '键' | '鼠标' | '键鼠'; value: string } | null {
  const actions: string[] = [];
  let hasKey = false;
  let hasMouse = false;
  for (const event of input ?? []) {
    if (event.kind === 'key' && event.pressed) {
      hasKey = true;
      const label = displayKeyName(event.key);
      if (!actions.includes(label)) actions.push(label);
    } else if (event.kind === 'mouseButton' && event.pressed) {
      hasMouse = true;
      const label = mouseButtonLabel(event.button);
      if (!actions.includes(label)) actions.push(label);
    }
  }
  if (actions.length === 0) return null;
  return {
    label: hasKey && hasMouse ? '键鼠' : hasMouse ? '鼠标' : '键',
    value: actions.join(' + '),
  };
}

/** 鼠标按钮的中文名。 */
export function mouseButtonLabel(button: MouseButton): string {
  return mouseButtonLabels[button];
}

/** 标签上的键名显示，保留写入方案的原始键名。 */
export function displayKeyName(key: string): string {
  return keyLabels[key] ?? key;
}

/** 自动生成步骤名：按顺序列出全部键鼠动作。 */
export function summarizeInput(input: readonly InputEvent[]): string {
  const summary = summarizeInputActions(input);
  if (!summary) return '键鼠录制';
  const prefix =
    summary.label === '键'
      ? '按键'
      : summary.label === '鼠标'
        ? '鼠标'
        : '键鼠';
  return `${prefix} ${summary.value}`;
}
