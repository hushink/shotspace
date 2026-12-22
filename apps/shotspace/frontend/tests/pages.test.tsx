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
import App from '../src/App';
import type { MapTemplate, WindowBinding } from '../src/app/planTypes';
import {
  COLOR_PICK_RESULT_EVENT,
  ROI_RESULT_EVENT,
} from '../src/app/roiOverlay';
import {
  createMockInvoke,
  defaultPlans,
  installMockInvoke,
  PRIMARY_PLAN_ID,
  SECONDARY_PLAN_ID,
} from './fixtures/plans';

type PageEventListener = (event: { payload: unknown }) => void;

rs.mock('@tauri-apps/api/event', () => {
  const listeners = new Map<string, Set<PageEventListener>>();
  (globalThis as { __pageListeners?: typeof listeners }).__pageListeners =
    listeners;
  return {
    listen: async (event: string, listener: PageEventListener) => {
      const group = listeners.get(event) ?? new Set<PageEventListener>();
      group.add(listener);
      listeners.set(event, group);
      return () => group.delete(listener);
    },
    emitTo: async () => undefined,
  };
});

function pageListeners() {
  return (
    globalThis as { __pageListeners?: Map<string, Set<PageEventListener>> }
  ).__pageListeners;
}

function dispatchPageEvent(event: string, payload: unknown) {
  for (const listener of pageListeners()?.get(event) ?? []) {
    listener({ payload });
  }
}

afterEach(() => {
  cleanup();
  pageListeners()?.clear();
});

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

async function renderApp() {
  render(<App />);
  await settle();
}

async function activate() {
  const input = screen.queryByLabelText('授权码');
  if (!input) return;
  fireEvent.change(input, {
    target: { value: 'LA4F-9C2E-71BD-30A6' },
  });
  fireEvent.click(screen.getByRole('button', { name: '激活并进入工作台' }));
  await settle();
}

async function selectScenario(
  value: string,
  options: { selectTemplateContext?: boolean } = {},
) {
  fireEvent.change(screen.getByLabelText('场景预览'), {
    target: { value },
  });
  await settle();
  if (value === 'planTemplates' && options.selectTemplateContext !== false) {
    fireEvent.change(screen.getByLabelText('测试窗口来源方案'), {
      target: { value: PRIMARY_PLAN_ID },
    });
    await settle();
  }
}

describe('plan pages', () => {
  test('renders every plan section', async () => {
    await renderApp();
    await activate();

    await selectScenario('planBinding');
    expect(
      screen.getByRole('heading', { name: '窗口绑定' }),
    ).toBeInTheDocument();
    expect(screen.getByText('已识别的候选窗口')).toBeInTheDocument();
    expect(screen.getByText('主号日常')).toBeInTheDocument();

    await selectScenario('planRules');
    expect(
      screen.getByRole('heading', { name: '匹配规则' }),
    ).toBeInTheDocument();
    expect(screen.getByText('表达式预览')).toBeInTheDocument();
    expect(screen.getByText('主窗口')).toBeInTheDocument();

    await selectScenario('planRoutes');
    expect(
      screen.getByRole('heading', { name: '进图方案' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '地图模板' }),
    ).toBeInTheDocument();
    expect(screen.getByText('白天刷图')).toBeInTheDocument();
    expect(screen.getAllByText('回城补给').length).toBeGreaterThan(0);

    await selectScenario('planTemplates');
    expect(
      screen.getByRole('heading', { name: '地图模板' }),
    ).toBeInTheDocument();
    expect(screen.getByText('识别项')).toBeInTheDocument();
    expect(screen.getByText('复古通用')).toBeInTheDocument();
  }, 15000);

  test('shows the plan order index instead of the raw plan id', async () => {
    await renderApp();
    await activate();
    await selectScenario('planBinding');

    const card = screen.getByText('主号日常').closest('button');
    expect(card).not.toBeNull();
    expect(within(card as HTMLElement).getByText('01')).toBeInTheDocument();
    expect(within(card as HTMLElement).queryByText(PRIMARY_PLAN_ID)).toBeNull();
  });

  test('renders the designed empty library state', async () => {
    const restore = installMockInvoke(createMockInvoke([]));
    try {
      await renderApp();
      await activate();
      await selectScenario('planBinding');

      expect(
        screen.getByRole('heading', { name: '方案库' }),
      ).toBeInTheDocument();
      expect(screen.getByTestId('plan-library-empty')).toHaveStyle({
        flexDirection: 'column',
      });
      expect(screen.getByText('0 个方案')).toBeInTheDocument();
      expect(screen.getByText('还没有方案')).toBeInTheDocument();
      expect(screen.getByText(/方案是助手的基本单位/)).toBeInTheDocument();
      expect(screen.getByText('1 个游戏窗口 · 自动接管')).toBeInTheDocument();
      expect(screen.getByText('路线按顺序轮转 · 线内固定')).toBeInTheDocument();
      const buttons = screen.getAllByRole('button', { name: '新建方案' });
      expect(buttons).toHaveLength(2);
      fireEvent.click(buttons[1]);
      expect(
        screen.getByRole('dialog', { name: '新建方案' }),
      ).toBeInTheDocument();
    } finally {
      restore();
    }
  });

  test('keeps the new-plan dialog limited to name and guidance', async () => {
    await renderApp();
    await activate();
    await selectScenario('planBinding');

    fireEvent.click(screen.getByRole('button', { name: '新建方案' }));
    const dialog = screen.getByRole('dialog', { name: '新建方案' });

    expect(within(dialog).getByLabelText('方案名称')).toBeInTheDocument();
    expect(within(dialog).queryByText('起点')).toBeNull();
    expect(within(dialog).queryByLabelText('分配窗口')).toBeNull();
    expect(within(dialog).getByText('选择地图模板')).toBeInTheDocument();
    expect(
      within(dialog).getByRole('button', { name: '创建方案' }),
    ).toBeInTheDocument();
  });

  test('opens window binding first after creating a plan', async () => {
    const restore = installMockInvoke(createMockInvoke());
    try {
      await renderApp();
      await activate();
      await selectScenario('planRoutes');
      fireEvent.click(screen.getByRole('button', { name: '新建方案' }));
      const dialog = screen.getByRole('dialog', { name: '新建方案' });
      fireEvent.change(within(dialog).getByLabelText('方案名称'), {
        target: { value: '先绑定窗口方案' },
      });
      fireEvent.click(within(dialog).getByRole('button', { name: '创建方案' }));
      await waitFor(() =>
        expect(
          screen.getByRole('heading', { name: '窗口绑定' }),
        ).toBeInTheDocument(),
      );
      expect(screen.getByText('先绑定窗口方案')).toBeInTheDocument();
    } finally {
      restore();
    }
  });

  test('opens the copy-plan dialog with copy content controls', async () => {
    await renderApp();
    await activate();
    await selectScenario('planBinding');

    fireEvent.contextMenu(screen.getByText('主号日常'));
    fireEvent.click(
      within(screen.getByRole('menu', { name: '主号日常' })).getByRole(
        'menuitem',
        { name: '复制方案' },
      ),
    );
    await settle();

    const dialog = screen.getByRole('dialog', { name: '复制方案' });
    expect(within(dialog).getByLabelText('方案名称')).toHaveValue(
      '主号日常 · 副本',
    );
    expect(within(dialog).getByText('复制内容')).toBeInTheDocument();
    for (const name of ['进图方案', '匹配规则']) {
      expect(within(dialog).getByRole('checkbox', { name })).toBeChecked();
    }
    expect(
      within(dialog).getByRole('button', { name: '复制方案' }),
    ).toBeInTheDocument();
    expect(within(dialog).queryByText('起点')).toBeNull();
    expect(within(dialog).queryByLabelText('分配窗口')).toBeNull();
  });

  test('navigates to routes from the binding tab', async () => {
    await renderApp();
    await activate();
    await selectScenario('planBinding');

    fireEvent.click(screen.getByText('主号日常'));
    await settle();
    fireEvent.click(
      screen.getAllByRole('button', { name: '进图方案' }).at(-1) as HTMLElement,
    );
    await settle();

    expect(
      screen.getByRole('heading', { name: '进图方案' }),
    ).toBeInTheDocument();
    expect(screen.getByText('白天刷图')).toBeInTheDocument();
  });

  test('requires a plan window before opening routes', async () => {
    const plans = defaultPlans();
    plans[0].windowBinding.matchRules.groups = [];
    const restore = installMockInvoke(createMockInvoke(plans));
    try {
      await renderApp();
      await activate();
      await selectScenario('planBinding');
      fireEvent.click(
        screen
          .getAllByRole('button', { name: '进图方案' })
          .at(-1) as HTMLElement,
      );
      expect(
        screen.getByText('请先绑定方案窗口，再配置进图路线'),
      ).toBeInTheDocument();
      expect(
        screen.getByRole('heading', { name: '窗口绑定' }),
      ).toBeInTheDocument();
    } finally {
      restore();
    }
  });

  test('handles templates without disabledItems when switching tabs', async () => {
    const plans = defaultPlans();
    for (const template of plans[0].mapTemplates) {
      delete (template as { disabledItems?: string[] }).disabledItems;
    }
    const restore = installMockInvoke(createMockInvoke(plans));
    try {
      await renderApp();
      await activate();
      await selectScenario('planTemplates');

      expect(
        screen.getByRole('heading', { name: '地图模板' }),
      ).toBeInTheDocument();
      fireEvent.click(
        within(screen.getByRole('navigation', { name: '主导航' })).getByRole(
          'button',
          { name: '进图方案' },
        ),
      );
      await settle();
      fireEvent.click(
        screen
          .getAllByRole('button', { name: '进图方案' })
          .at(-1) as HTMLElement,
      );
      await settle();
      expect(
        screen.getByRole('heading', { name: '进图方案' }),
      ).toBeInTheDocument();
    } finally {
      restore();
    }
  });

  test('opens an empty routes tab without crashing', async () => {
    const plans = defaultPlans();
    plans[0].routePlan.routes = [];
    const restore = installMockInvoke(createMockInvoke(plans));
    try {
      await renderApp();
      await activate();
      await selectScenario('planBinding');

      fireEvent.click(
        screen
          .getAllByRole('button', { name: '进图方案' })
          .at(-1) as HTMLElement,
      );
      await settle();

      expect(
        screen.getByRole('heading', { name: '进图方案' }),
      ).toBeInTheDocument();
      expect(screen.getByText('还没有创建路线')).toBeInTheDocument();
    } finally {
      restore();
    }
  });

  test('selects and auto-saves the game directory', async () => {
    await renderApp();
    await activate();
    await selectScenario('planBinding');

    fireEvent.click(screen.getByText('选择目录'));
    await settle();

    expect(screen.getByText('游戏目录已保存')).toBeInTheDocument();
    expect(await screen.findByText('D:/Games/Mir2')).toBeInTheDocument();
  });

  test('renders live-scanned candidates in the binding table', async () => {
    await renderApp();
    await activate();
    await selectScenario('planBinding');

    expect(await screen.findByText('game.exe · A2F7')).toBeInTheDocument();
    expect(screen.getByText('进程 / 句柄')).toBeInTheDocument();
    expect(screen.getByText('窗口标题')).toBeInTheDocument();
    expect(
      screen.getAllByText('地狱杀神 · 0729-0730区').length,
    ).toBeGreaterThan(0);
    expect(screen.getByText('1280 × 720')).toBeInTheDocument();
    expect(screen.getByText('0729-0730')).toBeInTheDocument();
    expect(screen.getByText('8C4A2F71')).toBeInTheDocument();
    expect(screen.getAllByText('命中「主窗口」')).toHaveLength(2);

    fireEvent.click(screen.getAllByText('排除')[0]);
    await settle();
    expect(screen.getByText('已加入排除名单')).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.getAllByTestId('window-candidate-row')).toHaveLength(1),
    );
  });

  test('returns to window binding after saving match rules', async () => {
    await renderApp();
    await activate();
    await selectScenario('planRules');

    fireEvent.click(screen.getByRole('button', { name: '保存并应用' }));
    await settle();

    await waitFor(() =>
      expect(
        screen.getByRole('heading', { name: '窗口绑定' }),
      ).toBeInTheDocument(),
    );
    expect(screen.getByText('已识别的候选窗口')).toBeInTheDocument();
  });

  test('opens the route dialog from the routes page', async () => {
    await renderApp();
    await activate();
    await selectScenario('planRoutes');

    fireEvent.click(screen.getByRole('button', { name: '新建路线' }));
    const dialog = screen.getByRole('dialog', { name: '新建路线' });
    fireEvent.change(within(dialog).getByLabelText('路线名称'), {
      target: { value: '测试路线' },
    });
    fireEvent.change(within(dialog).getByLabelText('路线地图模板'), {
      target: { value: 'tpl-default' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: '创建路线' }));
    expect(await screen.findByText('路线已创建')).toBeInTheDocument();
  });

  test('collapses and expands route stages by clicking the route row', async () => {
    await renderApp();
    await activate();
    await selectScenario('planRoutes');

    expect(screen.getByText('传送至中转地图')).toBeInTheDocument();

    fireEvent.click(screen.getByText('路线 01'));
    expect(screen.queryByText('传送至中转地图')).toBeNull();

    fireEvent.click(screen.getByText('路线 01'));
    expect(screen.getByText('传送至中转地图')).toBeInTheDocument();
  });

  test('selects AND or OR without flipping to the opposite value', async () => {
    await renderApp();
    await activate();
    await selectScenario('planRules');

    const trigger = screen.getByRole('button', { name: '主窗口逻辑：AND' });
    fireEvent.click(trigger);
    await settle();
    const menu = screen.getByRole('listbox', { name: '逻辑关系' });
    expect(within(menu).getByRole('option', { name: /AND/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    fireEvent.click(within(menu).getByRole('option', { name: /AND/ }));
    expect(
      screen.getByRole('button', { name: '主窗口逻辑：AND' }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '主窗口逻辑：AND' }));
    await settle();
    fireEvent.click(
      within(screen.getByRole('listbox', { name: '逻辑关系' })).getByRole(
        'option',
        { name: /OR/ },
      ),
    );
    expect(
      screen.getByRole('button', { name: '主窗口逻辑：OR' }),
    ).toBeInTheDocument();
  });

  test('selects a condition field, operator and value', async () => {
    await renderApp();
    await activate();
    await selectScenario('planRules');

    fireEvent.click(
      screen.getByRole('button', { name: '主窗口条件 1 字段：进程名' }),
    );
    await settle();
    const fieldMenu = screen.getByRole('listbox', { name: '匹配字段' });
    for (const label of [
      '进程名',
      '窗口标题',
      '进程路径',
      '应用名',
      '窗口类名',
      '窗口句柄',
      '窗口尺寸',
    ]) {
      expect(
        within(fieldMenu).getByRole('option', { name: label }),
      ).toBeInTheDocument();
    }
    fireEvent.click(
      within(fieldMenu).getByRole('option', { name: '窗口标题' }),
    );

    fireEvent.click(
      screen.getByRole('button', { name: '主窗口条件 1 操作符：前缀' }),
    );
    await settle();
    const operatorMenu = screen.getByRole('listbox', {
      name: '匹配操作符',
    });
    for (const label of ['前缀', '包含', '正则']) {
      expect(
        within(operatorMenu).getByRole('option', { name: label }),
      ).toBeInTheDocument();
    }
    fireEvent.click(within(operatorMenu).getByRole('option', { name: '包含' }));

    fireEvent.change(screen.getByLabelText('主窗口条件 1 匹配值'), {
      target: { value: '传奇' },
    });

    expect(
      screen.getByRole('button', { name: '主窗口条件 1 字段：窗口标题' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '主窗口条件 1 操作符：包含' }),
    ).toBeInTheDocument();
    expect(screen.getByLabelText('主窗口条件 1 匹配值')).toHaveValue('传奇');
    expect(screen.getByText(/窗口标题 包含 "传奇"/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '保存并应用' }));
    expect(screen.getByText('匹配规则已保存')).toBeInTheDocument();
  });

  test('limits the add-condition click target to its label', async () => {
    await renderApp();
    await activate();
    await selectScenario('planRules');

    const conditionRows = () =>
      screen.getAllByRole('button', { name: /条件 \d+ 字段：/ });
    expect(conditionRows()).toHaveLength(1);

    fireEvent.click(screen.getByTestId('add-condition-row'));
    expect(conditionRows()).toHaveLength(1);

    fireEvent.click(screen.getByRole('button', { name: '添加条件' }));
    expect(conditionRows()).toHaveLength(2);
  });
});

describe('map templates', () => {
  test('creates a blank template or copies recognition rules from an existing template', async () => {
    const calls: MapTemplate[] = [];
    const backend = createMockInvoke();
    const restore = installMockInvoke(async (command, args) => {
      if (command === 'save_global_template')
        calls.push(args?.template as MapTemplate);
      return backend(command, args);
    });
    try {
      await renderApp();
      await activate();
      await selectScenario('planTemplates');

      fireEvent.click(screen.getByRole('button', { name: '新建地图模板' }));
      let dialog = screen.getByRole('dialog', { name: '新建模板' });
      fireEvent.change(within(dialog).getByLabelText('模板名称'), {
        target: { value: '空白地图' },
      });
      fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));
      await waitFor(() => expect(calls).toHaveLength(1));
      expect(calls[0]).toMatchObject({
        name: '空白地图',
        inheritDefault: false,
        recognitionItems: [],
      });

      fireEvent.click(screen.getByRole('button', { name: '新建地图模板' }));
      dialog = screen.getByRole('dialog', { name: '新建模板' });
      fireEvent.change(within(dialog).getByLabelText('基于地图模板'), {
        target: { value: defaultPlans()[0].mapTemplates[0].id },
      });
      fireEvent.change(within(dialog).getByLabelText('模板名称'), {
        target: { value: '复制地图' },
      });
      fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));
      await waitFor(() => expect(calls).toHaveLength(2));
      expect(calls[1].inheritDefault).toBe(false);
      expect(calls[1].recognitionItems.length).toBeGreaterThan(0);
    } finally {
      restore();
    }
  });

  test('keeps a newly created template visible and selected after choosing a test window source', async () => {
    const plans = defaultPlans();
    for (let index = 0; index < 4; index += 1) {
      plans[0].mapTemplates.push({
        ...plans[0].mapTemplates[0],
        id: `tpl-extra-${index}`,
        name: `额外模板 ${index}`,
      });
    }
    const restore = installMockInvoke(createMockInvoke(plans));
    try {
      await renderApp();
      await activate();
      await selectScenario('planTemplates', { selectTemplateContext: false });
      expect(screen.getByText('额外模板 3')).toBeInTheDocument();

      const sourcePlan = screen.getByLabelText('测试窗口来源方案');
      expect(sourcePlan).toHaveValue('');
      fireEvent.change(sourcePlan, { target: { value: PRIMARY_PLAN_ID } });

      fireEvent.click(screen.getByRole('button', { name: '新建地图模板' }));
      const dialog = screen.getByRole('dialog', { name: '新建模板' });
      fireEvent.change(within(dialog).getByLabelText('模板名称'), {
        target: { value: '新建的地图' },
      });
      fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));

      await waitFor(() =>
        expect(
          screen.getByRole('button', { name: /新建的地图/ }),
        ).toHaveAttribute('aria-pressed', 'true'),
      );
      expect(screen.getByText('当前地图模板：新建的地图')).toBeInTheDocument();
      expect(screen.getByLabelText('测试窗口来源方案')).toHaveValue('');

      fireEvent.change(screen.getByLabelText('测试窗口来源方案'), {
        target: { value: SECONDARY_PLAN_ID },
      });
      expect(screen.getByText('当前地图模板：新建的地图')).toBeInTheDocument();
    } finally {
      restore();
    }
  });

  test('shows window binding beside recognition items and keeps plan binding', async () => {
    const restore = installMockInvoke(createMockInvoke());
    try {
      await renderApp();
      await activate();
      await selectScenario('planTemplates', { selectTemplateContext: false });

      expect(
        screen.getByRole('button', { name: '临时窗口绑定' }),
      ).toBeInTheDocument();
      expect(
        screen.getByText('临时用于地图模板圈选与识别测试'),
      ).toBeInTheDocument();
      expect(screen.getByLabelText('测试窗口来源方案')).toHaveValue('');
      fireEvent.change(screen.getByLabelText('测试窗口来源方案'), {
        target: { value: PRIMARY_PLAN_ID },
      });
      expect(screen.getByLabelText('测试窗口来源方案')).toHaveValue(PRIMARY_PLAN_ID);
      fireEvent.click(screen.getByRole('button', { name: '继续配置识别项 →' }));
      expect(
        screen.getByRole('heading', { name: '当前地图' }),
      ).toBeInTheDocument();

      await selectScenario('planBinding');
      expect(
        screen.getByRole('heading', { name: '窗口绑定' }),
      ).toBeInTheDocument();
      expect(screen.getByText('已识别的候选窗口')).toBeInTheDocument();
      await waitFor(() =>
        expect(screen.getByText(/运行目标：地狱杀神/)).toBeInTheDocument(),
      );
    } finally {
      restore();
    }
  });

  test('requires a binding rule before configuring a template', async () => {
    const plans = defaultPlans();
    plans[0].windowBinding.matchRules.groups = [];
    const calls: { command: string; args?: Record<string, unknown> }[] = [];
    const backend = createMockInvoke(plans);
    const restore = installMockInvoke(async (command, args) => {
      calls.push({ command, args });
      return backend(command, args);
    });
    try {
      await renderApp();
      await activate();
      await selectScenario('planTemplates');

      fireEvent.click(screen.getByRole('button', { name: /当前地图/ }));
      expect(
        screen.getByText('请先绑定窗口，再配置识别项'),
      ).toBeInTheDocument();
      fireEvent.change(screen.getByLabelText('游戏窗口标题'), {
        target: { value: '地狱杀神' },
      });
      fireEvent.click(screen.getByRole('button', { name: '添加临时窗口' }));
      fireEvent.change(screen.getByLabelText('游戏窗口标题'), {
        target: { value: '第二个游戏窗口' },
      });
      fireEvent.click(screen.getByRole('button', { name: '添加临时窗口' }));
      await waitFor(() =>
        expect(
          screen.getByRole('button', { name: '继续配置识别项 →' }),
        ).toBeInTheDocument(),
      );
      expect(calls.some((call) => call.command === 'save_window_binding')).toBe(
        false,
      );
      await waitFor(() =>
        expect(
          calls.some(
            (call) =>
              call.command === 'scan_plan_windows' &&
              (
                call.args?.windowBinding as {
                  matchRules: { groups: { name: string }[] };
                }
              )?.matchRules.groups
                .map((group) => group.name)
                .join(',') === '地狱杀神,第二个游戏窗口',
          ),
        ).toBe(true),
      );
      fireEvent.click(screen.getByRole('button', { name: '继续配置识别项 →' }));
      expect(
        screen.getByRole('heading', { name: '当前地图' }),
      ).toBeInTheDocument();
    } finally {
      restore();
    }
  });

  test('uses the selected temporary window for template ROI', async () => {
    const calls: { command: string; args?: Record<string, unknown> }[] = [];
    const backend = createMockInvoke();
    const restore = installMockInvoke(async (command, args) => {
      calls.push({ command, args });
      return backend(command, args);
    });
    try {
      await renderApp();
      await activate();
      await selectScenario('planTemplates');
      await waitFor(() =>
        expect(
          screen.getAllByRole('button', { name: '用于圈选/测试' }),
        ).toHaveLength(2),
      );
      fireEvent.click(
        screen.getAllByRole('button', { name: '用于圈选/测试' })[1],
      );
      fireEvent.click(screen.getByRole('button', { name: /当前地图/ }));
      fireEvent.click(screen.getByRole('button', { name: '在实例窗口圈选' }));
      await waitFor(() =>
        expect(
          calls.some(
            (call) =>
              call.command === 'focus_matched_window' &&
              (call.args?.windowBinding as WindowBinding | undefined)
                ?.matchRules.groups[0]?.conditions[0]?.value === '^0xB013$',
          ),
        ).toBe(true),
      );
    } finally {
      restore();
    }
  });

  test('lists only the remaining recognition items', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');

    expect(screen.getByText('11 项')).toBeInTheDocument();
    for (const label of [
      '人物吸血',
      '怪物伤害',
      '人物爆率',
      '精神倍力',
      '当前网速',
    ]) {
      expect(screen.queryByText(label)).toBeNull();
    }
  });

  test('requests ROI selection on the game window without an in-app overlay', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');

    fireEvent.click(screen.getByRole('button', { name: /总HP/ }));
    expect(screen.getByRole('heading', { name: '总HP' })).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '在实例窗口圈选' }));
    await settle();

    expect(screen.queryByRole('dialog', { name: '录制识别区域' })).toBeNull();
    expect(
      screen.getByText('请在游戏实例窗口中拖动圈选（松开鼠标完成 · Esc 取消）'),
    ).toBeInTheDocument();
  });

  test('prompts when no window matches the rules before roi selection', async () => {
    const backend = createMockInvoke();
    const restore = installMockInvoke((command, args) =>
      command === 'focus_matched_window'
        ? Promise.resolve(null)
        : backend(command, args),
    );
    try {
      await renderApp();
      await activate();
      await selectScenario('planTemplates');

      fireEvent.click(screen.getByRole('button', { name: /当前地图/ }));
      fireEvent.click(screen.getByRole('button', { name: '在实例窗口圈选' }));
      await settle();

      expect(
        screen.getByRole('dialog', { name: '没有匹配的窗口' }),
      ).toBeInTheDocument();
      expect(screen.getByText(/请先启动游戏客户端/)).toBeInTheDocument();
    } finally {
      restore();
    }
  });

  test('renames a template from the context menu', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');

    fireEvent.contextMenu(screen.getByText('比奇省 · GOM'));
    const menu = screen.getByRole('menu', { name: '比奇省 · GOM' });
    fireEvent.click(within(menu).getByRole('menuitem', { name: '重命名' }));

    const dialog = screen.getByRole('dialog', { name: '重命名模板' });
    fireEvent.change(within(dialog).getByLabelText('模板名称'), {
      target: { value: '比奇省 · 新客户端' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));

    await waitFor(() =>
      expect(
        screen.getByText('已重命名为「比奇省 · 新客户端」'),
      ).toBeInTheDocument(),
    );
  });

  test('shows methods and parse choices according to the data type', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');

    fireEvent.click(screen.getByRole('button', { name: /复活可用状态/ }));
    expect(screen.getByText(/请先选择识别方式/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '条件：非空' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: '识别方式：OCR' }));
    expect(
      screen.getByRole('button', { name: '条件：非空' }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /人物坐标/ }));
    expect(
      screen.getByRole('button', { name: '解析方式：未选择' }),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText('正则')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: '解析方式：未选择' }));
    await settle();
    fireEvent.click(
      within(screen.getByRole('listbox', { name: '解析方式' })).getByRole(
        'option',
        { name: /正则提取/ },
      ),
    );
    expect(screen.getByLabelText('正则')).toBeInTheDocument();
  });

  test('uploads a template image for template matching', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');

    fireEvent.click(screen.getByRole('button', { name: /自动挂机/ }));
    fireEvent.click(screen.getByRole('button', { name: '替换模板' }));

    await waitFor(() =>
      expect(screen.getByText('uploaded-template.png')).toBeInTheDocument(),
    );
    expect(
      screen.getByText('已上传模板图：uploaded-template.png'),
    ).toBeInTheDocument();
  });

  test('applies the screen-pick overlay result and saves it', async () => {
    const calls: { command: string; args?: Record<string, unknown> }[] = [];
    const backend = createMockInvoke();
    const restore = installMockInvoke(async (command, args) => {
      calls.push({ command, args });
      return backend(command, args);
    });
    try {
      await renderApp();
      await activate();
      await selectScenario('planTemplates');

      fireEvent.click(screen.getByRole('button', { name: /自动挂机/ }));
      fireEvent.click(screen.getByRole('button', { name: '选择颜色' }));
      await settle();
      expect(
        screen.getByRole('button', { name: '屏幕取色' }),
      ).toBeInTheDocument();
      dispatchPageEvent(COLOR_PICK_RESULT_EVENT, { color: '#336699' });
      await waitFor(() =>
        expect(screen.getByText('#336699')).toBeInTheDocument(),
      );

      fireEvent.click(screen.getByRole('button', { name: '保存规则' }));
      await waitFor(() =>
        expect(
          calls.some((call) => call.command === 'save_global_template'),
        ).toBe(true),
      );

      const saved = calls.find(
        (call) => call.command === 'save_global_template',
      )?.args?.template as MapTemplate;
      const autoGrind = saved.recognitionItems.find(
        (item) => item.item === 'autoGrind',
      );
      expect(
        autoGrind?.config.dataType === 'boolean'
          ? autoGrind.config.method
          : null,
      ).toMatchObject({
        kind: 'templateMatch',
        colorFallback: { targetColor: '#336699' },
      });
    } finally {
      restore();
    }
  });

  test('tests template matching and shows the similarity', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');

    fireEvent.click(screen.getByRole('button', { name: /自动挂机/ }));
    fireEvent.click(screen.getByRole('button', { name: '测试识别' }));

    await waitFor(() => expect(screen.getByText('命中')).toBeInTheDocument());
    expect(screen.getByText('相似度 0.970 · 阈值 0.85')).toBeInTheDocument();
    expect(screen.getByText('模板匹配命中 · 相似度 0.970')).toBeInTheDocument();
  });

  test('shows the color fallback ratio when the template is below threshold', async () => {
    const backend = createMockInvoke();
    const restore = installMockInvoke(async (command, args) => {
      if (command === 'test_template_match') {
        return {
          matched: true,
          similarity: 0.42,
          colorRatio: 0.12,
          matchedBy: 'color',
        };
      }
      return backend(command, args);
    });
    try {
      await renderApp();
      await activate();
      await selectScenario('planTemplates');

      fireEvent.click(screen.getByRole('button', { name: /自动挂机/ }));
      fireEvent.click(screen.getByRole('button', { name: '测试识别' }));

      await waitFor(() =>
        expect(
          screen.getByText('颜色占比 12.0% · 阈值 0.85'),
        ).toBeInTheDocument(),
      );
      expect(
        screen.getByText('模板匹配命中 · 颜色占比 12.0%'),
      ).toBeInTheDocument();
    } finally {
      restore();
    }
  });

  test('saves the parse rule currently entered in the form', async () => {
    const calls: { command: string; args?: Record<string, unknown> }[] = [];
    const backend = createMockInvoke();
    const restore = installMockInvoke(async (command, args) => {
      calls.push({ command, args });
      return backend(command, args);
    });
    try {
      await renderApp();
      await activate();
      await selectScenario('planTemplates');

      fireEvent.click(screen.getByRole('button', { name: /总HP/ }));
      fireEvent.click(
        screen.getByRole('button', { name: '解析方式：分段取值' }),
      );
      await settle();
      fireEvent.click(
        within(screen.getByRole('listbox', { name: '解析方式' })).getByRole(
          'option',
          { name: /正则提取/ },
        ),
      );
      fireEvent.change(screen.getByLabelText('正则'), {
        target: { value: '(\\d+)/' },
      });
      fireEvent.click(screen.getByRole('button', { name: '保存规则' }));
      await settle();

      const save = calls.find(
        (call) => call.command === 'save_global_template',
      );
      const saved = save?.args?.template as MapTemplate | undefined;
      const config = saved?.recognitionItems.find(
        (item) => item.item === 'maxHp',
      )?.config;
      expect(config).toMatchObject({
        dataType: 'number',
        parse: { method: 'regex', pattern: '(\\d+)/' },
      });
    } finally {
      restore();
    }
  });

  test('fills the OCR text into the test value and parses it', async () => {
    const calls: { command: string; args?: Record<string, unknown> }[] = [];
    const backend = createMockInvoke();
    const restore = installMockInvoke(async (command, args) => {
      calls.push({ command, args });
      return backend(command, args);
    });
    try {
      await renderApp();
      await activate();
      await selectScenario('planTemplates');

      fireEvent.click(screen.getByRole('button', { name: /总HP/ }));
      fireEvent.click(screen.getByRole('button', { name: '测试识别' }));
      await waitFor(() =>
        expect(
          screen.getByText(/原始文本：21139406\/21139406/),
        ).toBeInTheDocument(),
      );

      const batch = calls.find(
        (call) => call.command === 'recognize_template_rois',
      )?.args;
      expect(batch).toMatchObject({ id: PRIMARY_PLAN_ID });
      expect(batch?.rois).toEqual(
        expect.arrayContaining([
          expect.objectContaining({
            item: 'hp',
            roi: expect.objectContaining({ width: 100, height: 28 }),
          }),
        ]),
      );
      expect(batch?.items).toEqual(expect.arrayContaining(['hp']));
      expect(calls.some((call) => call.command === 'ocr_region')).toBe(false);
      expect(
        calls.find((call) => call.command === 'evaluate_recognition')?.args,
      ).toMatchObject({
        text: '21139406/21139406',
        config: {
          dataType: 'number',
          parse: { method: 'segment' },
        },
      });
      expect(screen.getByLabelText('测试值')).toHaveValue('21139406/21139406');
    } finally {
      restore();
    }
  });

  test('re-parses when the test value changes', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');

    fireEvent.click(screen.getByRole('button', { name: /总HP/ }));
    fireEvent.click(screen.getByRole('button', { name: '测试识别' }));
    await waitFor(() =>
      expect(screen.getByLabelText('测试值')).toHaveValue('21139406/21139406'),
    );

    fireEvent.change(screen.getByLabelText('测试值'), {
      target: { value: '111/9876' },
    });
    await waitFor(() =>
      expect(screen.getByText(/原始文本：111\/9876/)).toBeInTheDocument(),
    );
    expect(screen.getByText('9876')).toBeInTheDocument();
  });

  test('re-parses the test value when the parse rule changes', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');

    fireEvent.click(screen.getByRole('button', { name: /总HP/ }));
    fireEvent.click(screen.getByRole('button', { name: '测试识别' }));
    await waitFor(() =>
      expect(screen.getByLabelText('测试值')).toHaveValue('21139406/21139406'),
    );

    fireEvent.change(screen.getByLabelText('测试值'), {
      target: { value: '111/222' },
    });
    await waitFor(() =>
      expect(screen.getByText(/原始文本：111\/222/)).toBeInTheDocument(),
    );
    expect(screen.getByText('222')).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('段序'), {
      target: { value: '1' },
    });
    await waitFor(() =>
      expect(screen.getByText(/原始文本：111\/222/)).toBeInTheDocument(),
    );
    expect(screen.getByText('111')).toBeInTheDocument();
  });

  test('recognizes and parses immediately after ROI recording', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');
    fireEvent.click(screen.getByRole('button', { name: /总HP/ }));
    await settle();

    dispatchPageEvent(ROI_RESULT_EVENT, {
      itemId: 'maxHp',
      rect: { x: 18, y: 812, width: 100, height: 28 },
    });

    await waitFor(() =>
      expect(screen.getByLabelText('测试值')).toHaveValue('21139406/21139406'),
    );
    expect(
      screen.getByText(/原始文本：21139406\/21139406/),
    ).toBeInTheDocument();
    expect(screen.getByText('X 18 · Y 812 · W 100 · H 28')).toBeInTheDocument();
    expect(screen.getByText('识别成功：21139406')).toBeInTheDocument();
  });

  test('requires an ROI before testing recognition', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');

    fireEvent.click(screen.getByRole('button', { name: /人物坐标/ }));
    fireEvent.click(screen.getByRole('button', { name: '测试识别' }));

    expect(screen.getByText('请先在实例窗口圈选 ROI')).toBeInTheDocument();
  });

  test('switches parse rules and shows the template-match variant', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');

    fireEvent.click(screen.getByRole('button', { name: /当前地图/ }));
    fireEvent.click(screen.getByRole('button', { name: '解析方式：整段文本' }));
    await settle();
    fireEvent.click(
      within(screen.getByRole('listbox', { name: '解析方式' })).getByRole(
        'option',
        { name: /正则提取/ },
      ),
    );
    expect(screen.getByLabelText('正则')).toBeInTheDocument();
    expect(screen.getByLabelText('捕获组')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /自动挂机/ }));
    expect(screen.getAllByText('模板匹配').length).toBeGreaterThan(0);
    expect(screen.getByLabelText('相似度阈值')).toBeInTheDocument();
    expect(screen.getByText('颜色取值（可选）')).toBeInTheDocument();
  });

  test('offers every numeric parse method with horizontal parameter rows', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');
    fireEvent.click(screen.getByRole('button', { name: /总HP/ }));

    for (const label of ['分隔符', '段序', '去前缀', '测试值']) {
      expect(screen.getByLabelText(label)).toBeInTheDocument();
    }

    const switchMethod = async (from: string, to: RegExp) => {
      fireEvent.click(
        screen.getByRole('button', { name: `解析方式：${from}` }),
      );
      await settle();
      fireEvent.click(
        within(screen.getByRole('listbox', { name: '解析方式' })).getByRole(
          'option',
          { name: to },
        ),
      );
    };

    await switchMethod('分段取值', /正则提取/);
    for (const label of ['正则', '捕获组', '去千分位', '测试值']) {
      expect(screen.getByLabelText(label)).toBeInTheDocument();
    }

    await switchMethod('正则提取', /第几个数字/);
    for (const label of ['序位', '忽略小数', '忽略千分位', '测试值']) {
      expect(screen.getByLabelText(label)).toBeInTheDocument();
    }

    await switchMethod('第几个数字', /整段文本/);
    for (const label of ['保留', '小数位', '空值时', '测试值']) {
      expect(screen.getByLabelText(label)).toBeInTheDocument();
    }
  });

  test('offers every text parse method with horizontal parameter rows', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');
    fireEvent.click(screen.getByRole('button', { name: /当前地图/ }));

    for (const label of ['去空白', '去前后缀', '输出长度', '测试值']) {
      expect(screen.getByLabelText(label)).toBeInTheDocument();
    }

    const switchMethod = async (from: string, to: RegExp) => {
      fireEvent.click(
        screen.getByRole('button', { name: `解析方式：${from}` }),
      );
      await settle();
      fireEvent.click(
        within(screen.getByRole('listbox', { name: '解析方式' })).getByRole(
          'option',
          { name: to },
        ),
      );
    };

    await switchMethod('整段文本', /分段取值/);
    for (const label of ['分隔符', '段序', '去空白', '测试值']) {
      expect(screen.getByLabelText(label)).toBeInTheDocument();
    }

    await switchMethod('分段取值', /关键词匹配/);
    for (const label of ['关键词', '命中时', '未命中', '测试值']) {
      expect(screen.getByLabelText(label)).toBeInTheDocument();
    }
  });

  test('switches the boolean condition from the parse card', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');
    fireEvent.click(screen.getByRole('button', { name: /自动捡物/ }));

    expect(screen.getByText('判为真')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '条件：非空' }));
    await settle();
    const menu = screen.getByRole('listbox', { name: '解析条件' });
    for (const condition of ['包含', '等于', '正则', '非空']) {
      expect(
        within(menu).getByRole('option', { name: new RegExp(condition) }),
      ).toBeInTheDocument();
    }
    fireEvent.click(within(menu).getByRole('option', { name: /包含/ }));
    expect(screen.getByLabelText('值')).toBeInTheDocument();
  });
});

describe('workbench states', () => {
  test('renders the unbound state', async () => {
    await renderApp();
    await activate();
    await selectScenario('workbenchUnbound');

    expect(
      screen.getByRole('heading', { name: '还没有实例' }),
    ).toBeInTheDocument();
    expect(screen.getByText('0 个实例')).toBeInTheDocument();
    expect(
      screen.getByText(
        'AUTO-BIND 待启用 · 新建方案并配置规则后开始每 60 秒扫描',
      ),
    ).toBeInTheDocument();
  });

  test('renders the settled state', async () => {
    await renderApp();
    await activate();
    await selectScenario('workbenchSettled');

    expect(
      screen.getByRole('heading', { name: '地狱杀神 · 谁家小猪' }),
    ).toBeInTheDocument();
    expect(screen.getByText('SETTLED')).toBeInTheDocument();
    expect(screen.getByText('重跑本轮')).toBeInTheDocument();
    expect(screen.getByText('20 / 20')).toBeInTheDocument();
  });

  test('shows only the remaining HUD rows', async () => {
    await renderApp();
    await activate();
    await selectScenario('workbenchLive');

    expect(screen.getAllByText('HP').length).toBeGreaterThan(0);
    for (const label of ['神力倍数', '人物吸血', '打怪伤害', '人物爆率']) {
      expect(screen.queryByText(label)).toBeNull();
    }
  });

  test('renders random and AI rotation hints', async () => {
    await renderApp();
    await activate();

    await selectScenario('workbenchRandom');
    expect(screen.getByText('下一路线 · 待抽取')).toBeInTheDocument();

    await selectScenario('workbenchAi');
    expect(screen.getByText('AI 下一选 · 打宝专线 0.82')).toBeInTheDocument();
  });
});

describe('license states', () => {
  test('renders the grace period page', async () => {
    await renderApp();
    await activate();
    await selectScenario('licenseGrace');

    expect(
      screen.getByRole('heading', { name: '授权已过期' }),
    ).toBeInTheDocument();
    expect(screen.getByText('宽限 4 / 7 天')).toBeInTheDocument();
  });

  test('walks through the change-key verification', async () => {
    await renderApp();
    await activate();
    await selectScenario('licenseChange');

    expect(
      screen.getByRole('heading', { name: '更换密钥 · 只换号，不换机' }),
    ).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('新序列号'), {
      target: { value: 'LA4F-NEW-KEY' },
    });
    fireEvent.click(screen.getByRole('button', { name: '更换并激活' }));

    expect(screen.getByText('正在校验')).toBeInTheDocument();
    expect(await screen.findByText('授权已恢复')).toBeInTheDocument();
  });
});

describe('update, feedback, tray and brand', () => {
  test('shows the update dialog and download notification', async () => {
    await renderApp();
    await activate();
    await selectScenario('update');

    const dialog = screen.getByRole('dialog', { name: '发现新版本' });
    fireEvent.click(within(dialog).getByRole('button', { name: '立即更新' }));

    expect(screen.getByText('正在下载 v1.5.0')).toBeInTheDocument();
  });

  test('shows the feedback gallery and danger confirm', async () => {
    await renderApp();
    await activate();
    await selectScenario('feedback');

    expect(
      screen.getByRole('heading', { name: '弹窗与反馈' }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '触发示例 Toast' }));
    expect(
      screen.getAllByText('路线 03「打宝专线」已保存').length,
    ).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole('button', { name: '删除步骤 2' }));
    const dialog = screen.getByRole('dialog', { name: '删除步骤 2？' });
    fireEvent.click(within(dialog).getByRole('button', { name: '删除' }));
    expect(screen.getByText('步骤已删除')).toBeInTheDocument();
  });

  test('renders the brand page', async () => {
    await renderApp();
    await activate();

    await selectScenario('brand');
    expect(
      screen.getByRole('heading', { name: '墨金印章' }),
    ).toBeInTheDocument();
    expect(screen.getAllByText('传奇助手').length).toBeGreaterThan(0);
    expect(screen.getAllByText('512 × 512').length).toBeGreaterThan(0);
  });
});
