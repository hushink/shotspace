import { describe, expect, test } from '@rstest/core';
import {
  EMERGENCY_HOTKEY_LABEL,
  isRuntimeRunning,
  type RuntimeStatus,
  runtimeStatus,
  runtimeTrayCounts,
} from '../src/app/runtimeApi';

const status: RuntimeStatus = {
  masterSwitch: true,
  state: 'running',
  instances: [
    {
      id: 'i-1',
      fingerprint: 'A',
      planId: 'p1',
      frozen: false,
      state: 'running',
      progress: null,
    },
    {
      id: 'i-2',
      fingerprint: 'B',
      planId: 'p1',
      frozen: true,
      state: 'running',
      progress: null,
    },
    {
      id: 'i-3',
      fingerprint: 'C',
      planId: 'p1',
      frozen: false,
      state: 'idle',
      progress: null,
    },
    {
      id: 'i-4',
      fingerprint: 'D',
      planId: 'p1',
      frozen: false,
      state: 'abnormal',
      progress: null,
    },
  ],
};

describe('runtimeApi', () => {
  test('folds runtime instance states into tray counts', () => {
    expect(runtimeTrayCounts(status)).toEqual({
      running: 1,
      waiting: 2,
      error: 1,
    });
    expect(runtimeTrayCounts(null)).toBeNull();
  });

  test('derives service running state with a null fallback', () => {
    expect(isRuntimeRunning(status)).toBe(true);
    expect(isRuntimeRunning({ ...status, state: 'starting' })).toBe(true);
    expect(isRuntimeRunning({ ...status, state: 'paused' })).toBe(false);
    expect(isRuntimeRunning({ ...status, state: 'stopped' })).toBe(false);
    expect(isRuntimeRunning(null)).toBeNull();
  });

  test('exposes the emergency hotkey label', () => {
    expect(EMERGENCY_HOTKEY_LABEL).toBe('Ctrl+Alt+F12');
  });

  test('returns null when the host runtime command is unavailable', async () => {
    await expect(runtimeStatus()).resolves.toBeNull();
  });
});
