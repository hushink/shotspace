import { describe, expect, rs, test } from '@rstest/core';

type Call = { kind: string; options?: Record<string, unknown> };

const calls: Call[] = [];
let emitError = true;

rs.mock('@tauri-apps/api/webviewWindow', () => {
  class FakeWebviewWindow {
    private listeners: Record<string, Array<(event: unknown) => void>> = {};
    static async getByLabel() {
      return null;
    }
    constructor(_label: string, options: Record<string, unknown>) {
      calls.push({ kind: 'create', options });
      setTimeout(() => {
        void this.emit(
          emitError ? 'tauri://error' : 'tauri://created',
          emitError ? '窗口创建被拒绝' : null,
        );
      }, 0);
    }
    async emit(event: string, payload: unknown) {
      for (const handler of this.listeners[event] ?? []) {
        handler({ event, payload });
      }
    }
    async once(event: string, handler: (event: unknown) => void) {
      const group = this.listeners[event] ?? [];
      group.push(handler);
      this.listeners[event] = group;
      return () => undefined;
    }
    async setIgnoreCursorEvents() {}
    async setFocusable() {}
    async setPosition() {}
    async setSize() {}
    async show() {}
    async setFocus() {}
    async close() {}
    async destroy() {
      calls.push({ kind: 'destroy' });
    }
  }
  return { WebviewWindow: FakeWebviewWindow };
});

rs.mock('@tauri-apps/api/window', () => {
  class PhysicalPosition {
    constructor(
      public x: number,
      public y: number,
    ) {}
  }
  class PhysicalSize {
    constructor(
      public width: number,
      public height: number,
    ) {}
  }
  return {
    PhysicalPosition,
    PhysicalSize,
    currentMonitor: async () => null,
    primaryMonitor: async () => null,
  };
});

import { openCoordinateOverlayWithResult } from '../src/app/roiOverlay';

describe('coordinate overlay detailed result', () => {
  test('reports overlay creation failures instead of swallowing them', async () => {
    emitError = true;
    calls.length = 0;
    const result = await openCoordinateOverlayWithResult(
      { label: '测试', template: '默认模板' },
      { x: 10, y: 20, width: 300, height: 200 },
    );
    expect(result).toEqual({ ok: false, error: '窗口创建被拒绝' });
    expect(calls.map((call) => call.kind)).toEqual(['create', 'destroy']);
  });
});
