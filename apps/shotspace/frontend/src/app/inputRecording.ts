import type { InputEvent, MouseButton } from './planTypes';

/** 低于该间隔视为连续操作，不生成延迟事件。 */
export const MIN_RECORDED_DELAY_MS = 50;

const mouseButtonLabels: Record<MouseButton, string> = {
  left: '左键',
  middle: '中键',
  right: '右键',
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

/** 延迟的紧凑显示：毫秒或一位小数的秒。 */
export function formatDelay(milliseconds: number): string {
  if (milliseconds >= 1000) {
    const seconds = milliseconds / 1000;
    return `${Number.isInteger(seconds) ? seconds : seconds.toFixed(1)}s`;
  }
  return `${milliseconds}ms`;
}

/** 鼠标按钮的中文名。 */
export function mouseButtonLabel(button: MouseButton): string {
  return mouseButtonLabels[button];
}

/** 序列中第一个按下的鼠标按钮。 */
export function firstMouseButton(
  input?: readonly InputEvent[] | null,
): MouseButton | null {
  const event = input?.find(
    (item): item is Extract<InputEvent, { kind: 'mouseButton' }> =>
      item.kind === 'mouseButton' && item.pressed,
  );
  return event?.button ?? null;
}

/** 自动生成步骤名：优先使用第一个按下的键，其次鼠标。 */
export function summarizeInput(input: readonly InputEvent[]): string {
  const key = input.find(
    (event): event is Extract<InputEvent, { kind: 'key' }> =>
      event.kind === 'key' && event.pressed,
  );
  if (key) return `按键 ${key.key}`;
  const mouse = input.find(
    (event): event is Extract<InputEvent, { kind: 'mouseButton' }> =>
      event.kind === 'mouseButton' && event.pressed,
  );
  if (mouse) return `鼠标${mouseButtonLabel(mouse.button)}点击`;
  return '键鼠录制';
}
