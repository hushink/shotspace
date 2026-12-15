import { ChakraProvider } from '@chakra-ui/react';
import { afterEach, describe, expect, rs, test } from '@rstest/core';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import type { RecognitionConfig, Step } from '../src/app/planTypes';
import {
  buildCoordinateOverlayUrl,
  buildRoiOverlayUrl,
  COLOR_PICK_RESULT_EVENT,
  COORDINATE_RESULT_EVENT,
  type CoordinateOverlayRequest,
  mapPointFromRatio,
  normalizeRect,
  openCoordinateOverlay,
  openRoiOverlay,
  ROI_RESULT_EVENT,
  type RoiOverlayRequest,
  toBaseRoi,
} from '../src/app/roiOverlay';
import { templateWithConfig } from '../src/app/templateDraft';
import { ToastProvider } from '../src/components/ui/Toast';
import { StageDialog } from '../src/features/plans/PlanDialogs';
import { ColorPickWindow } from '../src/features/templates/ColorPickWindow';
import { CoordinateRecordingWindow } from '../src/features/templates/CoordinateRecordingWindow';
import { RoiSelectionWindow } from '../src/features/templates/RoiSelectionWindow';
import { system } from '../src/theme/theme';
import {
  createMockInvoke,
  installMockInvoke,
  makePlanFixture,
  PRIMARY_PLAN_ID,
} from './fixtures/plans';

type Call = Record<string, unknown> & { kind: string };

rs.mock('@tauri-apps/api/webviewWindow', () => {
  const globals = globalThis as { __roiOverlayCalls?: Call[] };
  if (!globals.__roiOverlayCalls) globals.__roiOverlayCalls = [];
  const calls = globals.__roiOverlayCalls;
  class FakeWebviewWindow {
    static async getByLabel() {
      return null;
    }
    constructor(label: string, options: Record<string, unknown>) {
      calls.push({ kind: 'create', label, options });
    }
    async once(event: string, handler: () => void) {
      if (event === 'tauri://created') setTimeout(handler, 0);
      return () => undefined;
    }
    async setIgnoreCursorEvents(ignore: boolean) {
      calls.push({ kind: 'ignore-cursor', ignore });
    }
    async setFocusable(focusable: boolean) {
      calls.push({ kind: 'focusable', focusable });
    }
    async setPosition(position: { x: number; y: number }) {
      calls.push({ kind: 'position', x: position.x, y: position.y });
    }
    async setSize(size: { width: number; height: number }) {
      calls.push({ kind: 'size', width: size.width, height: size.height });
    }
    async show() {
      calls.push({ kind: 'show' });
    }
    async setFocus() {
      calls.push({ kind: 'focus' });
    }
    async close() {
      calls.push({ kind: 'close' });
    }
    async destroy() {
      calls.push({ kind: 'destroy' });
    }
  }
  return { WebviewWindow: FakeWebviewWindow };
});

rs.mock('@tauri-apps/api/window', () => {
  const globals = globalThis as { __roiOverlayCalls?: Call[] };
  if (!globals.__roiOverlayCalls) globals.__roiOverlayCalls = [];
  const calls = globals.__roiOverlayCalls;
  class PhysicalPosition {
    x: number;
    y: number;
    constructor(x: number, y: number) {
      this.x = x;
      this.y = y;
    }
  }
  class PhysicalSize {
    width: number;
    height: number;
    constructor(width: number, height: number) {
      this.width = width;
      this.height = height;
    }
  }
  const current = {
    async hide() {
      calls?.push({ kind: 'hide-main' });
    },
    async show() {
      calls?.push({ kind: 'show-main' });
    },
    async setFocus() {
      calls?.push({ kind: 'focus-main' });
    },
    async destroy() {
      calls?.push({ kind: 'destroy' });
    },
    async onCloseRequested() {
      return () => undefined;
    },
  };
  return {
    WebviewWindow: undefined,
    getCurrentWindow: () => current,
    currentMonitor: async () => ({
      position: { x: 0, y: 0 },
      size: { width: 1920, height: 1080 },
    }),
    primaryMonitor: async () => null,
    PhysicalPosition,
    PhysicalSize,
  };
});

type EventListener = (event: { payload: unknown }) => void;

rs.mock('@tauri-apps/api/event', () => {
  const emits: { target: string; event: string; payload: unknown }[] = [];
  const listeners = new Map<string, Set<EventListener>>();
  (globalThis as { __roiEmits?: typeof emits }).__roiEmits = emits;
  (globalThis as { __roiListeners?: typeof listeners }).__roiListeners =
    listeners;
  return {
    emitTo: async (target: string, event: string, payload: unknown) => {
      emits.push({ target, event, payload });
    },
    listen: async (event: string, listener: EventListener) => {
      const group = listeners.get(event) ?? new Set<EventListener>();
      group.add(listener);
      listeners.set(event, group);
      return () => group.delete(listener);
    },
  };
});

function calls() {
  return (globalThis as { __roiOverlayCalls?: Call[] }).__roiOverlayCalls ?? [];
}

function emits() {
  return (
    (
      globalThis as {
        __roiEmits?: { target: string; event: string; payload: unknown }[];
      }
    ).__roiEmits ?? []
  );
}

function listeners() {
  return (
    (
      globalThis as {
        __roiListeners?: Map<string, Set<EventListener>>;
      }
    ).__roiListeners ?? new Map<string, Set<EventListener>>()
  );
}

function dispatch(event: string, payload: unknown) {
  for (const listener of listeners().get(event) ?? []) {
    listener({ payload });
  }
}

const request: RoiOverlayRequest = {
  itemId: 'maxHp',
  label: '总HP',
  template: '比奇省 · GOM',
  method: 'OCR',
  roi: 'X 18 · Y 812 · W 100 · H 28',
};

const coordinateRecognition: RecognitionConfig = {
  dataType: 'text',
  roi: { x: 700, y: 8, width: 120, height: 24 },
  parse: {
    method: 'regex',
    pattern: '(\\d+:\\d+)',
    captureGroup: 1,
    trim: true,
  },
};

function templatesWithCoordinates() {
  return makePlanFixture().mapTemplates.map((template) =>
    template.isDefault
      ? templateWithConfig(template, 'characterPosition', coordinateRecognition)
      : template,
  );
}

const coordinateRequest: CoordinateOverlayRequest = {
  label: '传送员',
  template: '复古通用',
  instanceInfo: '实例 · 传奇 · 1280 × 960 · 窗口坐标 (0,0) = 左上角',
  anchor: { x: 333, y: 333 },
  clientWidth: 1280,
  clientHeight: 720,
};

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

afterEach(() => {
  cleanup();
  calls().length = 0;
  emits().length = 0;
  listeners().clear();
  Object.defineProperty(window, 'innerWidth', {
    value: 1024,
    configurable: true,
  });
  Object.defineProperty(window, 'innerHeight', {
    value: 768,
    configurable: true,
  });
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
});

describe('roi overlay helpers', () => {
  test('normalizes any drag direction to a top-left based rectangle', () => {
    expect(normalizeRect({ x: 120, y: 180 }, { x: 20, y: 30 })).toEqual({
      x: 20,
      y: 30,
      width: 100,
      height: 150,
    });
  });

  test('converts the overlay selection to 1024x768 base coordinates', () => {
    expect(
      toBaseRoi({ x: 200, y: 100, width: 120, height: 80 }, 1280, 720),
    ).toEqual({ x: 160, y: 107, width: 96, height: 85 });
  });

  test('builds an overlay url carrying the selected item', () => {
    const url = new URL(buildRoiOverlayUrl(request), 'http://localhost');
    expect(url.pathname).toBe('/index.html');
    expect(url.searchParams.get('roi')).toBe('1');
    expect(url.searchParams.get('itemId')).toBe('maxHp');
    expect(url.searchParams.get('label')).toBe('总HP');
    expect(url.searchParams.get('template')).toBe('比奇省 · GOM');
    expect(url.searchParams.get('currentRoi')).toBe(
      'X 18 · Y 812 · W 100 · H 28',
    );
  });

  test('opens a transparent always-on-top overlay over the monitor', async () => {
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: {},
      configurable: true,
    });

    expect(await openRoiOverlay(request)).toBe(true);

    const created = calls().find((call) => call.kind === 'create') as
      | { options: Record<string, unknown> }
      | undefined;
    expect(created?.options.transparent).toBe(true);
    expect(created?.options.alwaysOnTop).toBe(true);
    expect(created?.options.decorations).toBe(false);
    expect(String(created?.options.url)).toContain('roi=1');
    expect(calls().map((call) => call.kind)).toEqual([
      'create',
      'ignore-cursor',
      'focusable',
      'position',
      'size',
      'show',
      'focus',
    ]);
    expect(calls().find((call) => call.kind === 'size')).toMatchObject({
      width: 1920,
      height: 1080,
    });
  });

  test('positions the overlay over the matched game window', async () => {
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: {},
      configurable: true,
    });
    const bounds = { x: 120, y: 80, width: 1280, height: 720 };

    expect(await openRoiOverlay(request, bounds)).toBe(true);

    expect(calls().find((call) => call.kind === 'position')).toMatchObject({
      x: 120,
      y: 80,
    });
    expect(calls().find((call) => call.kind === 'size')).toMatchObject({
      width: 1280,
      height: 720,
    });
    expect(calls().map((call) => call.kind)).not.toContain('hide-main');
  });

  test('builds a coordinate overlay url', () => {
    const url = new URL(
      buildCoordinateOverlayUrl(coordinateRequest),
      'http://localhost',
    );
    expect(url.pathname).toBe('/index.html');
    expect(url.searchParams.get('coordinate')).toBe('1');
    expect(url.searchParams.get('label')).toBe('传送员');
    expect(url.searchParams.get('template')).toBe('复古通用');
    expect(url.searchParams.get('instanceInfo')).toBe(
      '实例 · 传奇 · 1280 × 960 · 窗口坐标 (0,0) = 左上角',
    );
    expect(url.searchParams.get('anchorX')).toBe('333');
    expect(url.searchParams.get('anchorY')).toBe('333');
    expect(url.searchParams.get('clientWidth')).toBe('1280');
    expect(url.searchParams.get('clientHeight')).toBe('720');
  });

  test('maps a client ratio to the same map tile as the backend', () => {
    expect(mapPointFromRatio({ x: 333, y: 333 }, 0.5, 0.5)).toEqual({
      x: 333,
      y: 336,
    });
  });

  test('opens a coordinate overlay on the game monitor', async () => {
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: {},
      configurable: true,
    });

    expect(await openCoordinateOverlay(coordinateRequest)).toBe(true);

    const created = calls().find((call) => call.kind === 'create') as
      | { label: string; options: Record<string, unknown> }
      | undefined;
    expect(created?.label).toBe('coordinate-overlay');
    expect(String(created?.options.url)).toContain('coordinate=1');
    expect(calls().map((call) => call.kind)).not.toContain('hide-main');
  });
});

describe('roi selection window', () => {
  test('finishes as soon as the pointer is released', async () => {
    Object.defineProperty(window, 'innerWidth', {
      value: 1280,
      configurable: true,
    });
    Object.defineProperty(window, 'innerHeight', {
      value: 720,
      configurable: true,
    });
    render(
      <ChakraProvider value={system}>
        <RoiSelectionWindow request={request} />
      </ChakraProvider>,
    );

    expect(screen.queryByRole('button', { name: '完成' })).toBeNull();
    expect(screen.queryByText(/F2 完成/)).toBeNull();

    const overlay = screen.getByTestId('roi-overlay');
    fireEvent.pointerDown(overlay, {
      clientX: 200,
      clientY: 100,
      button: 0,
      pointerId: 1,
    });
    fireEvent.pointerMove(overlay, {
      clientX: 320,
      clientY: 180,
      pointerId: 1,
    });

    expect(screen.getByText('96 × 85')).toBeInTheDocument();

    fireEvent.pointerUp(overlay, {
      clientX: 320,
      clientY: 180,
      pointerId: 1,
    });
    await settle();

    expect(emits()).toContainEqual({
      target: 'main',
      event: ROI_RESULT_EVENT,
      payload: {
        itemId: 'maxHp',
        rect: { x: 160, y: 107, width: 96, height: 85 },
      },
    });
  });

  test('shows the designed recording status without blocking selection', () => {
    render(
      <ChakraProvider value={system}>
        <RoiSelectionWindow request={request} />
      </ChakraProvider>,
    );

    const title = screen.getByText('录制中 · 总HP');
    const status = screen.getByTestId('roi-status');
    expect(status).toContainElement(title);
    expect(screen.getByText('比奇省 · GOM · OCR')).toBeInTheDocument();
    expect(screen.getByText('按住左键拖动 · 松开即完成')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '完成' })).toBeNull();
    expect(status).toHaveStyle({ pointerEvents: 'none' });
  });

  test('draws the designed thick dashed selection box', () => {
    render(
      <ChakraProvider value={system}>
        <RoiSelectionWindow request={request} />
      </ChakraProvider>,
    );

    const overlay = screen.getByTestId('roi-overlay');
    fireEvent.pointerDown(overlay, {
      clientX: 200,
      clientY: 100,
      button: 0,
      pointerId: 1,
    });
    fireEvent.pointerMove(overlay, {
      clientX: 320,
      clientY: 180,
      pointerId: 1,
    });

    const selection = screen.getByTestId('roi-selection');
    const border = selection.querySelector('[data-role="border"]');
    expect(border).toHaveAttribute('stroke-width', '4');
    expect(border).toHaveAttribute('stroke-dasharray', '8 5');
    const handles = selection.querySelectorAll('[data-role="handle"]');
    expect(handles).toHaveLength(4);
    expect(handles[0]).toHaveAttribute('width', '9');
  });

  test('ignores a click that does not select an area', async () => {
    render(
      <ChakraProvider value={system}>
        <RoiSelectionWindow request={request} />
      </ChakraProvider>,
    );

    const overlay = screen.getByTestId('roi-overlay');
    fireEvent.pointerDown(overlay, {
      clientX: 200,
      clientY: 100,
      button: 0,
      pointerId: 1,
    });
    fireEvent.pointerUp(overlay, {
      clientX: 200,
      clientY: 100,
      pointerId: 1,
    });
    await settle();

    expect(emits()).toHaveLength(0);
  });

  test('cancels with Escape and reports no rectangle', async () => {
    render(
      <ChakraProvider value={system}>
        <RoiSelectionWindow request={request} />
      </ChakraProvider>,
    );

    fireEvent.keyDown(window, { key: 'Escape' });
    await settle();

    expect(emits()).toContainEqual({
      target: 'main',
      event: ROI_RESULT_EVENT,
      payload: { itemId: 'maxHp', rect: null },
    });
  });
});

describe('coordinate recording window', () => {
  test('records the clicked live game coordinate', async () => {
    render(
      <ChakraProvider value={system}>
        <CoordinateRecordingWindow request={coordinateRequest} />
      </ChakraProvider>,
    );

    const overlay = screen.getByTestId('coordinate-overlay');
    fireEvent.pointerMove(overlay, {
      clientX: 137,
      clientY: 462,
      pointerId: 1,
    });

    expect(screen.getByTestId('coordinate-crosshair-ring')).toBeInTheDocument();
    expect(screen.getByTestId('coordinate-magnifier')).toBeInTheDocument();
    expect(screen.getByText('8× 像素放大 · 对齐格子边缘')).toBeInTheDocument();
    expect(screen.getByText('地图 X 325 · Y 338')).toBeInTheDocument();
    expect(screen.getByText('客户 X 171 · Y 433')).toBeInTheDocument();
    expect(
      screen.getByText('实例 · 传奇 · 1280 × 960 · 窗口坐标 (0,0) = 左上角'),
    ).toBeInTheDocument();

    fireEvent.pointerDown(overlay, {
      clientX: 137,
      clientY: 462,
      button: 0,
      pointerId: 1,
    });
    await settle();

    expect(emits()).toContainEqual({
      target: 'main',
      event: COORDINATE_RESULT_EVENT,
      payload: {
        point: { x: 137, y: 462 },
        ratio: { x: 137 / 1024, y: 462 / 768 },
      },
    });
  });

  test('cancels with the right mouse button', async () => {
    render(
      <ChakraProvider value={system}>
        <CoordinateRecordingWindow request={coordinateRequest} />
      </ChakraProvider>,
    );

    fireEvent.contextMenu(screen.getByTestId('coordinate-overlay'), {
      clientX: 10,
      clientY: 20,
    });
    await settle();

    expect(emits()).toContainEqual({
      target: 'main',
      event: COORDINATE_RESULT_EVENT,
      payload: { point: null, ratio: null },
    });
  });

  test('picks a screen color and emits it to the main window', async () => {
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: {},
      configurable: true,
    });
    const restore = installMockInvoke(async (command) => {
      if (command === 'pick_screen_color') return '#112233';
      return null;
    });
    try {
      render(
        <ChakraProvider value={system}>
          <ColorPickWindow />
        </ChakraProvider>,
      );

      fireEvent.pointerUp(screen.getByTestId('color-pick-overlay'));
      await waitFor(() =>
        expect(emits()).toContainEqual({
          target: 'main',
          event: COLOR_PICK_RESULT_EVENT,
          payload: { color: '#112233' },
        }),
      );
      expect(calls()).toContainEqual({ kind: 'hide-main' });
      expect(calls()).toContainEqual({ kind: 'destroy' });
    } finally {
      restore();
    }
  });

  test('cancels screen color picking from the overlay', async () => {
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: {},
      configurable: true,
    });
    render(
      <ChakraProvider value={system}>
        <ColorPickWindow />
      </ChakraProvider>,
    );

    fireEvent.click(screen.getByRole('button', { name: '取消取色' }));
    await waitFor(() =>
      expect(emits()).toContainEqual({
        target: 'main',
        event: COLOR_PICK_RESULT_EVENT,
        payload: { color: null },
      }),
    );
    expect(calls()).toContainEqual({ kind: 'destroy' });
  });
});

describe('stage recording', () => {
  test('renders step rows with coordinate and key indicators', async () => {
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="edit"
            templates={makePlanFixture().mapTemplates}
            stage={{
              id: 'stage-1',
              name: '测试环节',
              kind: 'grind',
              mapName: '比奇省',
              templateId: null,
              steps: [
                {
                  id: 'step-1',
                  name: '点击「传送员」',
                  coordinate: { x: 311, y: 340 },
                  input: null,
                },
                {
                  id: 'step-2',
                  name: '按 F2 打开背包',
                  coordinate: null,
                  input: [{ kind: 'key', key: 'F2', pressed: true }],
                },
              ],
            }}
            onClose={() => undefined}
            onConfirm={() => undefined}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    expect(screen.getByText('点击「传送员」')).toBeInTheDocument();
    expect(screen.getByText('311')).toBeInTheDocument();
    expect(screen.getByText('340')).toBeInTheDocument();
    expect(screen.getByText('F2')).toBeInTheDocument();
    expect(screen.getAllByText('重录坐标').length).toBeGreaterThan(0);
    expect(screen.getAllByText('录制键鼠').length).toBeGreaterThan(0);
    expect(screen.getAllByText('重录键鼠').length).toBeGreaterThan(0);
    expect(screen.getAllByText('录制坐标').length).toBeGreaterThan(0);
    expect(screen.getAllByText('设置延迟').length).toBeGreaterThan(0);
    expect(screen.getByTestId('stage-step-summary')).toHaveTextContent(
      '2 步 · 坐标 1 · 键鼠 1 · 延迟 0',
    );
    expect(screen.getByRole('button', { name: '添加步骤' })).toHaveStyle({
      borderStyle: 'dashed',
    });
    expect(screen.getByText('自动生成 · 可改')).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '选择地图模板' }),
    ).toHaveTextContent('模板 · 默认模板');
    expect(
      screen.getByText('每条至少含坐标 / 键鼠 / 延迟之一 · 已满足（2）'),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByText('点击「传送员」'));
    expect(await screen.findByLabelText('步骤 1 动作')).toHaveValue(
      '点击「传送员」',
    );
  });

  test('shows per-step UI operation toggles with coordinate requirement', async () => {
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="edit"
            templates={makePlanFixture().mapTemplates}
            stage={{
              id: 'stage-1',
              name: '测试环节',
              kind: 'transfer',
              mapName: '比奇省',
              templateId: null,
              steps: [
                {
                  id: 'step-1',
                  name: '点击「传送员」',
                  isUiOperation: true,
                  coordinate: { x: 311, y: 340 },
                  input: null,
                },
                {
                  id: 'step-2',
                  name: '移动到目标',
                  isUiOperation: false,
                  coordinate: { x: 128, y: 96 },
                  input: null,
                },
                {
                  id: 'step-3',
                  name: '按 F2 打开背包',
                  coordinate: null,
                  input: [{ kind: 'key', key: 'F2', pressed: true }],
                },
              ],
            }}
            onClose={() => undefined}
            onConfirm={() => undefined}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    expect(screen.getByTestId('stage-step-summary')).toHaveTextContent(
      '3 步 · 坐标 2 · 键鼠 1 · 延迟 0 · UI 操作 1',
    );
    const first = screen.getByTestId('stage-step-1');
    const second = screen.getByTestId('stage-step-2');
    const third = screen.getByTestId('stage-step-3');
    expect(within(first).getByRole('checkbox')).toHaveAttribute(
      'aria-checked',
      'true',
    );
    expect(within(second).getByRole('checkbox')).toHaveAttribute(
      'aria-checked',
      'false',
    );
    const unavailable = within(third).getByRole('checkbox');
    expect(unavailable).toBeDisabled();
    expect(unavailable).toHaveAttribute('aria-checked', 'false');
    expect(within(third).getByText('UI 操作 · 需坐标')).toBeInTheDocument();
  });

  test('toggles UI operation and submits the flag with the step', async () => {
    let confirmed: { steps: Step[] } | null = null;
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="edit"
            templates={makePlanFixture().mapTemplates}
            stage={{
              id: 'stage-1',
              name: '测试环节',
              kind: 'transfer',
              mapName: '比奇省',
              templateId: null,
              steps: [
                {
                  id: 'step-1',
                  name: '点击「传送员」',
                  isUiOperation: false,
                  coordinate: { x: 311, y: 340 },
                  input: null,
                },
              ],
            }}
            onClose={() => undefined}
            onConfirm={(value) => {
              confirmed = value;
            }}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    const toggle = within(screen.getByTestId('stage-step-1')).getByRole(
      'checkbox',
    );
    expect(toggle).toHaveAttribute('aria-checked', 'false');

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByTestId('stage-step-summary')).toHaveTextContent(
      'UI 操作 1',
    );

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByTestId('stage-step-summary')).toHaveTextContent(
      'UI 操作 0',
    );

    fireEvent.click(toggle);
    fireEvent.click(screen.getByRole('button', { name: '保存' }));
    expect(confirmed?.steps[0].isUiOperation).toBe(true);
  });

  test('removing coordinate clears and disables UI operation', async () => {
    let confirmed: { steps: Step[] } | null = null;
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="edit"
            templates={makePlanFixture().mapTemplates}
            stage={{
              id: 'stage-1',
              name: '测试环节',
              kind: 'transfer',
              mapName: '比奇省',
              templateId: null,
              steps: [
                {
                  id: 'step-1',
                  name: '组合步骤',
                  isUiOperation: true,
                  coordinate: { x: 311, y: 340 },
                  input: [
                    { kind: 'key', key: 'F2', pressed: true },
                    { kind: 'key', key: 'F2', pressed: false },
                  ],
                },
              ],
            }}
            onClose={() => undefined}
            onConfirm={(value) => {
              confirmed = value;
            }}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    fireEvent.doubleClick(screen.getByText('311'));
    const toggle = within(screen.getByTestId('stage-step-1')).getByRole(
      'checkbox',
    );
    expect(toggle).toBeDisabled();
    expect(toggle).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByText('UI 操作 · 需坐标')).toBeInTheDocument();
    expect(screen.getByTestId('stage-step-summary')).toHaveTextContent(
      'UI 操作 0',
    );

    fireEvent.click(screen.getByRole('button', { name: '保存' }));
    expect(confirmed?.steps[0].coordinate ?? null).toBeNull();
    expect(confirmed?.steps[0].isUiOperation).toBe(false);
  });

  test('opens a styled template menu and applies the selection', async () => {
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="new"
            templates={makePlanFixture().mapTemplates}
            onClose={() => undefined}
            onConfirm={() => undefined}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    fireEvent.click(screen.getByRole('button', { name: '选择地图模板' }));
    await settle();
    const menu = screen.getByRole('listbox', { name: '地图模板' });
    expect(
      within(menu).getByRole('option', { name: /默认模板/ }),
    ).toHaveAttribute('aria-selected', 'true');

    fireEvent.click(within(menu).getByRole('option', { name: /复古通用/ }));
    await settle();

    expect(screen.queryByRole('listbox', { name: '地图模板' })).toBeNull();
    expect(
      screen.getByRole('button', { name: '选择地图模板' }),
    ).toHaveTextContent('模板 · 复古通用');
    expect(
      screen.getByText('使用模板「复古通用」· 可改绑'),
    ).toBeInTheDocument();
  });

  test('converts a clicked ratio into a map coordinate step', async () => {
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: {},
      configurable: true,
    });
    const calls: { command: string; args?: Record<string, unknown> }[] = [];
    const backend = createMockInvoke();
    const restore = installMockInvoke(async (command, args) => {
      calls.push({ command, args });
      return backend(command, args);
    });
    try {
      render(
        <ChakraProvider value={system}>
          <ToastProvider>
            <StageDialog
              mode="new"
              planId={PRIMARY_PLAN_ID}
              templates={makePlanFixture().mapTemplates}
              onClose={() => undefined}
              onConfirm={() => undefined}
            />
          </ToastProvider>
        </ChakraProvider>,
      );
      await settle();

      dispatch(COORDINATE_RESULT_EVENT, {
        point: { x: 512, y: 384 },
        ratio: { x: 0.5, y: 0.5 },
      });

      expect(await screen.findByLabelText('步骤 1 动作')).toHaveValue(
        '点击地图坐标',
      );
      expect(screen.getByText('334')).toBeInTheDocument();
      expect(screen.getByText('337')).toBeInTheDocument();
      expect(calls).toContainEqual({
        command: 'resolve_step_coordinate',
        args: {
          id: PRIMARY_PLAN_ID,
          templateId: 'tpl-default',
          xRatio: 0.5,
          yRatio: 0.5,
        },
      });
    } finally {
      restore();
    }
  });

  test('records the fixed screen point with a coordinate step', async () => {
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: {},
      configurable: true,
    });
    const restore = installMockInvoke(createMockInvoke());
    let confirmed: { steps: Step[] } | null = null;
    try {
      render(
        <ChakraProvider value={system}>
          <ToastProvider>
            <StageDialog
              mode="new"
              planId={PRIMARY_PLAN_ID}
              templates={makePlanFixture().mapTemplates}
              onClose={() => undefined}
              onConfirm={(value) => {
                confirmed = value;
              }}
            />
          </ToastProvider>
        </ChakraProvider>,
      );
      await settle();

      dispatch(COORDINATE_RESULT_EVENT, {
        point: { x: 512, y: 384 },
        ratio: { x: 0.5, y: 0.5 },
      });
      await screen.findByLabelText('步骤 1 动作');
      fireEvent.click(screen.getByRole('button', { name: '创建环节' }));
      expect(confirmed?.steps[0].screenPoint).toEqual({ x: 512, y: 384 });
    } finally {
      restore();
    }
  });

  test('reads the current map through the selected template', async () => {
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: {},
      configurable: true,
    });
    const restore = installMockInvoke(createMockInvoke());
    try {
      render(
        <ChakraProvider value={system}>
          <ToastProvider>
            <StageDialog
              mode="new"
              planId={PRIMARY_PLAN_ID}
              templates={makePlanFixture().mapTemplates}
              onClose={() => undefined}
              onConfirm={() => undefined}
            />
          </ToastProvider>
        </ChakraProvider>,
      );

      fireEvent.click(screen.getByRole('button', { name: '读取当前' }));

      await waitFor(() =>
        expect(screen.getByLabelText('当前地图')).toHaveValue(
          '21139406/21139406',
        ),
      );
    } finally {
      restore();
    }
  });

  test('requests coordinate recording on the game window', async () => {
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="new"
            templates={templatesWithCoordinates()}
            onClose={() => undefined}
            onConfirm={() => undefined}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    fireEvent.click(screen.getByRole('button', { name: '录制坐标' }));
    await settle();

    expect(screen.queryByRole('dialog', { name: '录制坐标' })).toBeNull();
    expect(
      screen.getByText('请在游戏实例窗口中移动鼠标并左键取坐标（Esc 取消）'),
    ).toBeInTheDocument();
  });

  test('records keyboard, mouse and delay into a new step', async () => {
    let confirmed: { steps: Step[] } | null = null;
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="new"
            templates={makePlanFixture().mapTemplates}
            onClose={() => undefined}
            onConfirm={(value) => {
              confirmed = value;
            }}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    fireEvent.click(screen.getAllByRole('button', { name: '录制键鼠' })[0]);
    expect(screen.getByText('正在录制键鼠')).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Control', code: 'ControlLeft' });
    fireEvent.keyDown(window, { key: 'F2', code: 'F2' });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 80));
    });
    fireEvent.keyUp(window, { key: 'F2', code: 'F2' });
    fireEvent.keyUp(window, { key: 'Control', code: 'ControlLeft' });
    fireEvent.mouseDown(window, { button: 0 });
    fireEvent.mouseUp(window, { button: 0 });

    fireEvent.click(screen.getByRole('button', { name: '结束录制' }));
    expect(screen.getByText(/^\d+ ms$/)).toBeInTheDocument();
    expect(screen.getByText('Ctrl + F2 + 左键')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '创建环节' }));
    expect(confirmed).not.toBeNull();
    const input = confirmed?.steps[0].input ?? [];
    expect(confirmed?.steps[0].name).toBe('键鼠 Ctrl + F2 + 左键');
    expect(input).toEqual(
      expect.arrayContaining([
        { kind: 'key', key: 'Control', pressed: true },
        { kind: 'key', key: 'F2', pressed: true },
        { kind: 'key', key: 'F2', pressed: false },
        { kind: 'key', key: 'Control', pressed: false },
        { kind: 'mouseButton', button: 'left', pressed: true },
        { kind: 'mouseButton', button: 'left', pressed: false },
      ]),
    );
    expect(confirmed?.steps[0].delayMs).toBeGreaterThanOrEqual(50);
  });

  test('sets and overwrites a step delay from the design controls', async () => {
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="new"
            templates={makePlanFixture().mapTemplates}
            onClose={() => undefined}
            onConfirm={() => undefined}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    fireEvent.click(screen.getByRole('button', { name: '设置延迟' }));
    let dialog = screen.getByRole('dialog', { name: '设置延迟' });
    fireEvent.change(within(dialog).getByLabelText('延迟时间（毫秒）'), {
      target: { value: '500' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存延迟' }));

    expect(screen.getByLabelText('步骤 1 动作')).toHaveValue(
      '等待 500 ms 后继续',
    );
    const row = screen.getByTestId('stage-step-1');
    expect(within(row).getByText('500 ms')).toBeInTheDocument();
    expect(screen.getByTestId('stage-step-summary')).toHaveTextContent(
      '1 步 · 坐标 0 · 键鼠 0 · 延迟 1',
    );

    fireEvent.click(screen.getByRole('button', { name: '改延迟' }));
    dialog = screen.getByRole('dialog', { name: '设置延迟' });
    fireEvent.change(within(dialog).getByLabelText('延迟时间（毫秒）'), {
      target: { value: '800' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存延迟' }));

    expect(screen.getByLabelText('步骤 1 动作')).toHaveValue(
      '等待 800 ms 后继续',
    );
    expect(within(row).getByText('800 ms')).toBeInTheDocument();
    expect(within(row).queryByText('500 ms')).toBeNull();
  });

  test('escape closes only the delay editor when it is open', async () => {
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="new"
            templates={makePlanFixture().mapTemplates}
            onClose={() => undefined}
            onConfirm={() => undefined}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    fireEvent.click(screen.getByRole('button', { name: '设置延迟' }));
    expect(
      screen.getByRole('dialog', { name: '设置延迟' }),
    ).toBeInTheDocument();
    fireEvent.keyDown(document, { key: 'Escape' });
    await settle();

    expect(screen.queryByRole('dialog', { name: '设置延迟' })).toBeNull();
    expect(
      screen.getByRole('dialog', { name: '新建环节' }),
    ).toBeInTheDocument();
    fireEvent.keyUp(document, { key: 'Escape' });
  });

  test('double-clicking a step tag removes only that recording', async () => {
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="edit"
            templates={makePlanFixture().mapTemplates}
            stage={{
              id: 'stage-1',
              name: '测试环节',
              kind: 'grind',
              mapName: '比奇省',
              templateId: null,
              steps: [
                {
                  id: 'step-1',
                  name: '组合步骤',
                  coordinate: { x: 128, y: 96 },
                  delayMs: 500,
                  input: [
                    { kind: 'key', key: 'Control', pressed: true },
                    { kind: 'key', key: 'F2', pressed: true },
                    { kind: 'key', key: 'F2', pressed: false },
                    { kind: 'key', key: 'Control', pressed: false },
                  ],
                },
              ],
            }}
            onClose={() => undefined}
            onConfirm={() => undefined}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    expect(screen.getByText('Ctrl + F2')).toBeInTheDocument();
    fireEvent.doubleClick(screen.getByText('Ctrl + F2'));
    expect(screen.queryByText('Ctrl + F2')).toBeNull();
    expect(screen.getByText('500 ms')).toBeInTheDocument();

    fireEvent.doubleClick(screen.getByText('500 ms'));
    expect(screen.queryByText('500 ms')).toBeNull();
    expect(screen.getByText('128')).toBeInTheDocument();

    fireEvent.doubleClick(screen.getByText('128'));
    expect(screen.queryByText('128')).toBeNull();
    expect(screen.getByTestId('stage-step-summary')).toHaveTextContent('0 步');
  });

  test('records ESC and right mouse while keeping the dialog open', async () => {
    let confirmed: { steps: Step[] } | null = null;
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="new"
            templates={makePlanFixture().mapTemplates}
            onClose={() => undefined}
            onConfirm={(value) => {
              confirmed = value;
            }}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    fireEvent.click(screen.getAllByRole('button', { name: '录制键鼠' })[0]);
    fireEvent.keyDown(document.body, { key: 'Escape', code: 'Escape' });
    fireEvent.keyUp(document.body, { key: 'Escape', code: 'Escape' });
    fireEvent.mouseDown(window, { button: 2 });
    fireEvent.mouseUp(window, { button: 2 });
    await settle();

    expect(screen.getByText('正在录制键鼠')).toBeInTheDocument();
    expect(
      screen.getByRole('dialog', { name: '新建环节' }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '结束录制' }));
    expect(screen.getByText('Escape + 右键')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '创建环节' }));

    expect(confirmed?.steps[0].input).toEqual(
      expect.arrayContaining([
        { kind: 'key', key: 'Escape', pressed: true },
        { kind: 'key', key: 'Escape', pressed: false },
        { kind: 'mouseButton', button: 'right', pressed: true },
        { kind: 'mouseButton', button: 'right', pressed: false },
      ]),
    );
  });

  test('cancels input recording from the cancel button', async () => {
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="new"
            templates={makePlanFixture().mapTemplates}
            onClose={() => undefined}
            onConfirm={() => undefined}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    fireEvent.click(screen.getAllByRole('button', { name: '录制键鼠' })[0]);
    fireEvent.keyDown(window, { key: 'F2', code: 'F2' });
    fireEvent.keyUp(window, { key: 'F2', code: 'F2' });
    fireEvent.click(screen.getByRole('button', { name: '取消录制' }));
    await settle();

    expect(screen.queryByText('正在录制键鼠')).toBeNull();
    expect(screen.getByText('已取消键鼠录制')).toBeInTheDocument();
    expect(screen.getByTestId('stage-step-summary')).toHaveTextContent('0 步');
  });

  test('re-records an existing step and keeps its coordinate', async () => {
    let confirmed: { steps: Step[] } | null = null;
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <StageDialog
            mode="edit"
            templates={makePlanFixture().mapTemplates}
            stage={{
              id: 'stage-1',
              name: '测试环节',
              kind: 'grind',
              mapName: '比奇省',
              templateId: null,
              steps: [
                {
                  id: 'step-1',
                  name: '点击「传送员」',
                  coordinate: { x: 311, y: 340 },
                  input: null,
                },
              ],
            }}
            onClose={() => undefined}
            onConfirm={(value) => {
              confirmed = value;
            }}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    const recordButtons = screen.getAllByRole('button', { name: '录制键鼠' });
    fireEvent.click(recordButtons[recordButtons.length - 1]);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 250));
    });
    fireEvent.keyDown(window, { key: 'G', code: 'KeyG' });
    fireEvent.keyUp(window, { key: 'G', code: 'KeyG' });
    fireEvent.click(screen.getByRole('button', { name: '结束录制' }));
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    expect(confirmed?.steps[0].coordinate).toEqual({ x: 311, y: 340 });
    expect(confirmed?.steps[0].input).toEqual(
      expect.arrayContaining([
        { kind: 'key', key: 'G', pressed: true },
        { kind: 'key', key: 'G', pressed: false },
      ]),
    );
  });

  test('reads the player anchor through the selected template before recording', async () => {
    // 只有显式配置了「人物坐标」识别项的模板才能录制。
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      value: {},
      configurable: true,
    });
    const calls: { command: string; args?: Record<string, unknown> }[] = [];
    const backend = createMockInvoke();
    const restore = installMockInvoke(async (command, args) => {
      calls.push({ command, args });
      return backend(command, args);
    });
    try {
      render(
        <ChakraProvider value={system}>
          <ToastProvider>
            <StageDialog
              mode="new"
              planId={PRIMARY_PLAN_ID}
              templates={templatesWithCoordinates()}
              onClose={() => undefined}
              onConfirm={() => undefined}
            />
          </ToastProvider>
        </ChakraProvider>,
      );

      fireEvent.click(screen.getByRole('button', { name: '录制坐标' }));

      await waitFor(() =>
        expect(calls).toContainEqual({
          command: 'read_player_anchor',
          args: { id: PRIMARY_PLAN_ID, templateId: 'tpl-default' },
        }),
      );
    } finally {
      restore();
    }
  });
});
