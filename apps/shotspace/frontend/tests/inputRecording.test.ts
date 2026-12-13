import { describe, expect, test } from '@rstest/core';
import {
  diffHeldKeys,
  formatDelay,
  keyEventsAt,
  mouseButtonFromEvent,
  summarizeInput,
  totalDelay,
  withDelays,
} from '../src/app/inputRecording';
import type { InputEvent } from '../src/app/planTypes';

describe('input recording', () => {
  test('diffs held keys into presses and releases', () => {
    expect(diffHeldKeys(['Control'], ['Control', 'F2'])).toEqual({
      pressed: ['F2'],
      released: [],
    });
    expect(diffHeldKeys(['Control', 'F2'], ['Control'])).toEqual({
      pressed: [],
      released: ['F2'],
    });
  });

  test('creates timed key events for both directions', () => {
    expect(keyEventsAt(['A'], ['B'], 120)).toEqual([
      { at: 120, event: { kind: 'key', key: 'A', pressed: false } },
      { at: 120, event: { kind: 'key', key: 'B', pressed: true } },
    ]);
  });

  test('inserts delays between recordings above the threshold', () => {
    const events = withDelays(
      [
        {
          at: 60,
          event: { kind: 'key', key: 'F2', pressed: true },
        },
        {
          at: 120,
          event: { kind: 'key', key: 'F2', pressed: false },
        },
        {
          at: 180,
          event: { kind: 'mouseButton', button: 'left', pressed: true },
        },
      ],
      40,
    );

    expect(events).toEqual([
      { kind: 'key', key: 'F2', pressed: true },
      { kind: 'delay', milliseconds: 60 },
      { kind: 'key', key: 'F2', pressed: false },
      { kind: 'delay', milliseconds: 60 },
      { kind: 'mouseButton', button: 'left', pressed: true },
    ]);
  });

  test('maps browser mouse buttons and ignores the rest', () => {
    expect(mouseButtonFromEvent(0)).toBe('left');
    expect(mouseButtonFromEvent(1)).toBe('middle');
    expect(mouseButtonFromEvent(2)).toBe('right');
    expect(mouseButtonFromEvent(4)).toBeNull();
  });

  test('summarizes total delays and the first action', () => {
    const input: InputEvent[] = [
      { kind: 'key', key: 'F2', pressed: true },
      { kind: 'delay', milliseconds: 320 },
      { kind: 'key', key: 'F2', pressed: false },
      { kind: 'delay', milliseconds: 80 },
      { kind: 'mouseButton', button: 'left', pressed: true },
    ];

    expect(totalDelay(input)).toBe(400);
    expect(formatDelay(400)).toBe('400ms');
    expect(formatDelay(1200)).toBe('1.2s');
    expect(formatDelay(2000)).toBe('2s');
    expect(summarizeInput(input)).toBe('按键 F2');
  });
});
