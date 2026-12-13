import { ChakraProvider } from '@chakra-ui/react';
import { afterEach, describe, expect, rs, test } from '@rstest/core';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from '@testing-library/react';
import {
  computeTrayCounts,
  computeTrayStatus,
  type TrayMenuAction,
  type TrayMenuState,
} from '../src/app/tray';
import type { InstanceSummary } from '../src/app/types';
import { TrayMenuPanel } from '../src/features/tray/TrayMenuPanel';
import { TrayMenuWindow } from '../src/features/tray/TrayMenuWindow';
import { system } from '../src/theme/theme';

type InvokeCall = { command: string; args?: Record<string, unknown> };
type EventHandler = (event: { payload: TrayMenuState }) => void;

rs.mock('@tauri-apps/api/core', () => {
  const calls: InvokeCall[] = [];
  (globalThis as { __trayInvokes?: InvokeCall[] }).__trayInvokes = calls;
  const state: TrayMenuState = {
    activated: true,
    status: '运行中',
    version: '1.4.0',
    running: 3,
    waiting: 1,
    error: 1,
  };
  return {
    invoke: async (command: string, args?: Record<string, unknown>) => {
      calls.push({ command, args });
      if (command === 'tray_menu_state') return state;
      return undefined;
    },
  };
});

rs.mock('@tauri-apps/api/event', () => {
  const handlers = new Map<string, EventHandler>();
  (
    globalThis as { __trayHandlers?: Map<string, EventHandler> }
  ).__trayHandlers = handlers;
  return {
    listen: async (event: string, handler: EventHandler) => {
      handlers.set(event, handler);
      return () => handlers.delete(event);
    },
  };
});

rs.mock('@tauri-apps/api/window', () => {
  const calls: string[] = [];
  (globalThis as { __trayWindowCalls?: string[] }).__trayWindowCalls = calls;
  return {
    getCurrentWindow: () => ({
      async hide() {
        calls.push('hide');
      },
    }),
  };
});

function invokes() {
  return (globalThis as { __trayInvokes?: InvokeCall[] }).__trayInvokes ?? [];
}

function windowCalls() {
  return (
    (globalThis as { __trayWindowCalls?: string[] }).__trayWindowCalls ?? []
  );
}

function handlers() {
  return (globalThis as { __trayHandlers?: Map<string, EventHandler> })
    .__trayHandlers;
}

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

afterEach(() => {
  cleanup();
  invokes().length = 0;
  windowCalls().length = 0;
  handlers()?.clear();
});

const instances: InstanceSummary[] = [
  { status: 'running' },
  { status: 'running' },
  { status: 'waiting' },
  { status: 'abnormal' },
] as InstanceSummary[];

const activatedState: TrayMenuState = {
  activated: true,
  status: '运行中',
  version: '1.4.0',
  running: 3,
  waiting: 1,
  error: 1,
};

const lockedState: TrayMenuState = {
  activated: false,
  status: '未激活',
  version: '1.4.0',
  running: 0,
  waiting: 0,
  error: 0,
};

function renderPanel(
  state: TrayMenuState,
  onAction: (action: TrayMenuAction) => void,
) {
  return render(
    <ChakraProvider value={system}>
      <TrayMenuPanel state={state} onAction={onAction} />
    </ChakraProvider>,
  );
}

describe('tray status', () => {
  test('counts instance states', () => {
    expect(computeTrayCounts(instances)).toEqual({
      running: 2,
      waiting: 1,
      error: 1,
    });
  });

  test('follows the design status priority', () => {
    const counts = { running: 2, waiting: 1, error: 0 };
    expect(computeTrayStatus(false, true, counts)).toBe('unlicensed');
    expect(computeTrayStatus(true, true, { ...counts, error: 1 })).toBe(
      'error',
    );
    expect(computeTrayStatus(true, true, counts)).toBe('queued');
    expect(computeTrayStatus(true, true, { ...counts, waiting: 0 })).toBe(
      'running',
    );
    expect(computeTrayStatus(true, false, counts)).toBe('paused');
    expect(
      computeTrayStatus(true, true, { running: 0, waiting: 0, error: 0 }),
    ).toBe('idle');
  });
});

describe('tray menu panel', () => {
  test('disables workbench and service entries while unlicensed', () => {
    const actions: TrayMenuAction[] = [];
    renderPanel(lockedState, (action) => actions.push(action));

    expect(screen.getByRole('menuitem', { name: '打开工作台' })).toBeDisabled();
    expect(screen.getByRole('menuitem', { name: '全部开始' })).toBeDisabled();
    expect(
      screen.getByRole('menuitem', { name: '授权管理' }),
    ).not.toBeDisabled();
    expect(screen.getByRole('menuitem', { name: '关于' })).not.toBeDisabled();
    expect(
      screen.getByRole('menuitem', { name: '退出传奇助手' }),
    ).not.toBeDisabled();

    fireEvent.click(screen.getByRole('menuitem', { name: '打开工作台' }));
    expect(actions).toEqual([]);
    fireEvent.click(screen.getByRole('menuitem', { name: '授权管理' }));
    expect(actions).toEqual(['license']);
  });

  test('enables every entry when activated and reports actions', () => {
    const actions: TrayMenuAction[] = [];
    renderPanel(activatedState, (action) => actions.push(action));

    const menu = screen.getByRole('menu', { name: '系统托盘菜单' });
    expect(
      within(menu).getByText('v1.4.0 · 3 运行 · 1 待运行 · 1 异常'),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('menuitem', { name: '打开工作台' }));
    fireEvent.click(screen.getByRole('menuitem', { name: '停止全部' }));
    expect(actions).toEqual(['open', 'stop']);
  });
});

describe('tray menu window', () => {
  test('loads host state and dispatches the chosen action', async () => {
    render(
      <ChakraProvider value={system}>
        <TrayMenuWindow />
      </ChakraProvider>,
    );
    await settle();

    expect(invokes()[0]).toEqual({
      command: 'tray_menu_state',
      args: undefined,
    });
    expect(
      screen.getByRole('menuitem', { name: '打开工作台' }),
    ).not.toBeDisabled();

    fireEvent.click(screen.getByRole('menuitem', { name: '打开工作台' }));
    await settle();

    expect(invokes()).toContainEqual({
      command: 'tray_menu_action',
      args: { action: 'open' },
    });
    expect(windowCalls()).toContain('hide');
  });

  test('updates when the host pushes a new state', async () => {
    render(
      <ChakraProvider value={system}>
        <TrayMenuWindow />
      </ChakraProvider>,
    );
    await settle();

    await act(async () => {
      handlers()?.get('tray-menu-state')?.({
        payload: lockedState,
      });
    });

    expect(screen.getByRole('menuitem', { name: '打开工作台' })).toBeDisabled();
  });
});
