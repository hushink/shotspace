import { afterEach, describe, expect, rs, test } from '@rstest/core';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/react';
import App from '../src/App';
import type { RuntimeEvent, RuntimeStatus } from '../src/app/runtimeApi';
import {
  createMockInvoke,
  installMockInvoke,
  makePlanFixture,
} from './fixtures/plans';

type EventListener = (event: { payload: unknown }) => void;

rs.mock('@tauri-apps/api/event', () => {
  const listeners = new Map<string, Set<EventListener>>();
  (
    globalThis as { __workbenchListeners?: typeof listeners }
  ).__workbenchListeners = listeners;
  return {
    listen: async (event: string, listener: EventListener) => {
      const group = listeners.get(event) ?? new Set<EventListener>();
      group.add(listener);
      listeners.set(event, group);
      return () => group.delete(listener);
    },
    emitTo: async () => undefined,
  };
});

function listeners() {
  return (
    globalThis as {
      __workbenchListeners?: Map<string, Set<EventListener>>;
    }
  ).__workbenchListeners;
}

function dispatchRuntimeStatus(status: RuntimeStatus) {
  for (const listener of listeners()?.get('runtime-status') ?? []) {
    listener({ payload: status });
  }
}

afterEach(() => {
  cleanup();
  listeners()?.clear();
});

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

const plan = makePlanFixture('p1', '主号日常');

function initialStatus(): RuntimeStatus {
  return {
    masterSwitch: true,
    state: 'running',
    instances: [
      {
        id: 'i-1',
        fingerprint: '8C4A2F71AABBCCDD',
        planId: 'p1',
        windowTitle: '地狱杀神 · 0729-0730区',
        frozen: false,
        state: 'running',
        progress: {
          planId: 'p1',
          routeId: 'route-1',
          stageId: 'stage-2',
          stepIndex: 1,
          round: 3,
          savedAt: 1_000,
        },
      },
    ],
  };
}

const events: RuntimeEvent[] = [
  {
    atMs: Date.parse('2026-12-14T12:00:00'),
    kind: {
      type: 'notification',
      level: 'warn',
      message: '运行时已启动 · 急停 Ctrl+Alt+F12',
    },
  },
];

function setupRuntimeMock(initial: RuntimeStatus = initialStatus()) {
  const base = createMockInvoke([plan]);
  let status = initial;
  const calls: { command: string; args?: Record<string, unknown> }[] = [];
  const uninstall = installMockInvoke(async (command, args = {}) => {
    calls.push({ command, args });
    switch (command) {
      case 'runtime_status':
        return status;
      case 'runtime_events':
        return events;
      case 'runtime_snapshot':
        return {
          windowFingerprint: '8C4A2F71',
          capturedAtMs: 1_000,
          values: {
            hp: { kind: 'number', value: 500 },
            maxHp: { kind: 'number', value: 1000 },
            mp: { kind: 'number', value: 30 },
            maxMp: { kind: 'number', value: 60 },
            level: { kind: 'number', value: 128 },
            reviveAvailable: { kind: 'boolean', value: 'true' },
            autoGrind: { kind: 'boolean', value: 'true' },
            autoLoot: { kind: 'boolean', value: 'false' },
            isDead: { kind: 'boolean', value: 'false' },
            currentMap: { kind: 'text', value: '元素王座' },
            characterPosition: { kind: 'text', value: '136:166' },
          },
        };
      case 'runtime_freeze_instance':
        status = {
          ...status,
          instances: status.instances.map((instance) =>
            instance.id === args.id
              ? { ...instance, frozen: true, state: 'frozen' }
              : instance,
          ),
        };
        return status;
      case 'runtime_set_master_switch': {
        const on = Boolean(args.on);
        status = {
          ...status,
          masterSwitch: on,
          state: on ? 'running' : 'paused',
        };
        return status;
      }
      case 'runtime_rescan':
        return status;
      case 'load_plan_library':
        return { plans: [plan] };
      default:
        return base(command, args);
    }
  });
  return {
    calls,
    uninstall,
    setStatus: (next: RuntimeStatus) => {
      status = next;
    },
  };
}

async function renderWorkbench() {
  render(<App />);
  await settle();
  fireEvent.change(screen.getByLabelText('序列号'), {
    target: { value: 'LA4F-9C2E-71BD-30A6' },
  });
  fireEvent.click(screen.getByRole('button', { name: '激活并进入工作台' }));
  await settle();
}

describe('runtime workbench integration', () => {
  test('renders host runtime data and sends real control commands', async () => {
    const mock = setupRuntimeMock();
    try {
      await renderWorkbench();

      await waitFor(() =>
        expect(
          screen.getByText('地狱杀神 · 0729-0730区 · 主号日常'),
        ).toBeInTheDocument(),
      );
      expect(screen.getByLabelText('当前路线：白天刷图')).toBeInTheDocument();
      expect(screen.getAllByText(/Ctrl\+Alt\+F12/).length).toBeGreaterThan(0);
      expect(screen.getByText('500 / 1000')).toBeInTheDocument();
      expect(screen.getByText('元素王座 · 136:166')).toBeInTheDocument();
      expect(
        screen.getByText('运行时已启动 · 急停 Ctrl+Alt+F12'),
      ).toBeInTheDocument();
      expect(screen.getAllByText('地图循环打怪').length).toBeGreaterThan(0);

      fireEvent.click(screen.getByRole('button', { name: '暂停本轮' }));
      await settle();
      await waitFor(() =>
        expect(screen.getByText('已暂停实例 i-1 本轮执行')).toBeInTheDocument(),
      );
      expect(
        mock.calls.some(
          (call) =>
            call.command === 'runtime_freeze_instance' &&
            call.args?.id === 'i-1',
        ),
      ).toBe(true);
      await waitFor(() =>
        expect(
          screen.getByRole('button', { name: '继续运行' }),
        ).toBeInTheDocument(),
      );

      fireEvent.click(screen.getByRole('button', { name: '暂停全部' }));
      await settle();
      await waitFor(() =>
        expect(screen.getByText('已暂停全部自动化')).toBeInTheDocument(),
      );
      expect(
        mock.calls.some(
          (call) =>
            call.command === 'runtime_set_master_switch' &&
            call.args?.on === false,
        ),
      ).toBe(true);
      expect(screen.getByLabelText('当前路线：白天刷图')).toBeInTheDocument();
      expect(
        screen.getByRole('button', { name: '继续全部' }),
      ).toBeInTheDocument();
    } finally {
      mock.uninstall();
    }
  });

  test('does not poll events or plan library while service is off', async () => {
    const stopped: RuntimeStatus = {
      masterSwitch: false,
      state: 'stopped',
      instances: [],
    };
    const mock = setupRuntimeMock(stopped);
    try {
      await renderWorkbench();
      await waitFor(() =>
        expect(screen.getByText(/1 个方案已加载/)).toBeInTheDocument(),
      );
      const eventCalls = () =>
        mock.calls.filter((call) => call.command === 'runtime_events').length;
      const libraryCalls = () =>
        mock.calls.filter((call) => call.command === 'load_plan_library')
          .length;
      const beforeEvents = eventCalls();
      const beforeLibrary = libraryCalls();
      expect(beforeLibrary).toBe(1);

      await act(async () => {
        dispatchRuntimeStatus(stopped);
        dispatchRuntimeStatus({ ...stopped });
        await new Promise((resolve) => setTimeout(resolve, 300));
      });

      expect(eventCalls()).toBe(beforeEvents);
      expect(libraryCalls()).toBe(beforeLibrary);
    } finally {
      mock.uninstall();
    }
  });

  test('shows an emergency pause toast when host runtime transitions to paused', async () => {
    const mock = setupRuntimeMock();
    try {
      await renderWorkbench();
      await waitFor(() =>
        expect(screen.getByLabelText('当前路线：白天刷图')).toBeInTheDocument(),
      );

      const paused = {
        ...initialStatus(),
        masterSwitch: false,
        state: 'paused' as const,
      };
      mock.setStatus(paused);
      await act(async () => {
        dispatchRuntimeStatus(paused);
      });
      await waitFor(() =>
        expect(
          screen.getByText(/已暂停全部自动化 · 急停 Ctrl\+Alt\+F12/),
        ).toBeInTheDocument(),
      );
      expect(
        screen.getByText(/按下 Ctrl\+Alt\+F12 或检测到真实键鼠操作时自动暂停/),
      ).toBeInTheDocument();
      expect(screen.getByLabelText('当前路线：白天刷图')).toBeInTheDocument();
    } finally {
      mock.uninstall();
    }
  });
});
