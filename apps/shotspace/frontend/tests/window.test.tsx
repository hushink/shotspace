import { ChakraProvider } from '@chakra-ui/react';
import { afterEach, describe, expect, rs, test } from '@rstest/core';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from '@testing-library/react';
import { runWindowAction } from '../src/app/windowControls';
import { TopBar } from '../src/components/layout/TopBar';
import { WindowControls } from '../src/components/layout/WindowControls';
import { system } from '../src/theme/theme';

rs.mock('@tauri-apps/api/window', () => {
  const calls: string[] = [];
  const state = { maximized: false };
  (globalThis as { __windowCalls?: string[] }).__windowCalls = calls;
  (globalThis as { __windowState?: typeof state }).__windowState = state;
  return {
    getCurrentWindow: () => ({
      minimize: async () => {
        calls.push('minimize');
      },
      toggleMaximize: async () => {
        calls.push('toggle-maximize');
        state.maximized = !state.maximized;
      },
      close: async () => {
        calls.push('close');
      },
      startDragging: async () => {
        calls.push('drag');
      },
      isMaximized: async () => state.maximized,
      onResized: async () => () => {},
    }),
  };
});

function calls() {
  return (globalThis as { __windowCalls?: string[] }).__windowCalls ?? [];
}

function state() {
  return (globalThis as { __windowState?: { maximized: boolean } })
    .__windowState;
}

function setMaximized(value: boolean) {
  const current = state();
  if (current) current.maximized = value;
}

function markTauri() {
  Object.defineProperty(window, '__TAURI_INTERNALS__', {
    value: {},
    configurable: true,
  });
}

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

afterEach(() => {
  cleanup();
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  calls().length = 0;
  setMaximized(false);
});

describe('window chrome', () => {
  test('dispatches minimize, maximize, close and drag to the native window', async () => {
    markTauri();

    await runWindowAction('minimize');
    await runWindowAction('toggle-maximize');
    await runWindowAction('close');
    await runWindowAction('drag');

    expect(calls()).toEqual(['minimize', 'toggle-maximize', 'close', 'drag']);
  });

  test('dragging the top bar starts a native window drag', async () => {
    markTauri();
    render(
      <ChakraProvider value={system}>
        <TopBar
          activeView="workbench"
          onNavigate={() => {}}
          serviceRunning
          onToggleService={() => {}}
          onScenarioChange={() => {}}
        />
      </ChakraProvider>,
    );
    await settle();

    fireEvent.pointerDown(screen.getByRole('banner'));
    await settle();

    expect(calls()).toContain('drag');
  });

  test('shows the restore control while the window is maximized', async () => {
    markTauri();
    setMaximized(true);
    render(
      <ChakraProvider value={system}>
        <WindowControls />
      </ChakraProvider>,
    );
    await settle();

    expect(screen.getByRole('button', { name: '还原' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '最大化' })).toBeNull();
  });
});
