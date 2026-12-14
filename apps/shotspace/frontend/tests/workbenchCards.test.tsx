import { afterEach, describe, expect, test } from '@rstest/core';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from '@testing-library/react';
import App from '../src/App';
import {
  buildRuntimeWorkbenchView,
  type RuntimeWorkbenchData,
} from '../src/app/runtimeWorkbench';
import { makePlanFixture } from './fixtures/plans';

afterEach(() => {
  cleanup();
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
  fireEvent.change(screen.getByLabelText('序列号'), {
    target: { value: 'LA4F-9C2E-71BD-30A6' },
  });
  fireEvent.click(screen.getByRole('button', { name: '激活并进入工作台' }));
  await settle();
}

async function selectScenario(value: string) {
  fireEvent.change(screen.getByLabelText('场景预览'), {
    target: { value },
  });
  await settle();
}

describe('workbench redesigned cards', () => {
  test('renders the redesigned step sequence header, stage band and columns', async () => {
    await renderApp();
    await activate();

    expect(screen.getByText('当前环节步骤')).toBeInTheDocument();
    expect(
      screen.getByText('路线 01 白天刷图 · 环节 02/04 · 顺序'),
    ).toBeInTheDocument();
    expect(screen.getByText('传送至中转地图')).toBeInTheDocument();
    expect(screen.getByText('地图循环打怪')).toBeInTheDocument();
    expect(screen.getByText('6 步 · 已完成')).toBeInTheDocument();
    expect(screen.getByText('12 步 · 进行中')).toBeInTheDocument();
    expect(screen.getByText('5 步 · 待执行')).toBeInTheDocument();
    expect(screen.getByText('参数')).toBeInTheDocument();
    expect(
      screen.getByText(
        '步骤属于环节 02「地图循环打怪」，由 方案 › 进图路线 定义；实例只读',
      ),
    ).toBeInTheDocument();
  });

  test('renders redesigned role status and event stream cards', async () => {
    await renderApp();
    await activate();

    expect(screen.getByText('HUD · READ')).toBeInTheDocument();
    expect(screen.getByText('等级')).toBeInTheDocument();
    expect(screen.getByText('复活状态')).toBeInTheDocument();
    expect(screen.queryByText('自动挂机')).toBeNull();
    expect(
      screen.getByRole('button', { name: '复制全部' }),
    ).toBeInTheDocument();
    expect(screen.getByText('10 条 · 自动滚动')).toBeInTheDocument();
  });

  test('switches step sequence mode label for random and ai scenarios', async () => {
    await renderApp();
    await activate();

    await selectScenario('workbenchRandom');
    expect(
      screen.getByText('路线 01 白天刷图 · 环节 02/04 · 随机'),
    ).toBeInTheDocument();

    await selectScenario('workbenchAi');
    expect(
      screen.getByText('路线 01 白天刷图 · 环节 02/04 · AI 择优'),
    ).toBeInTheDocument();
  });

  test('renders settled stage summary and settled card metadata', async () => {
    await renderApp();
    await activate();
    await selectScenario('workbenchSettled');

    expect(screen.getByText('本轮环节执行')).toBeInTheDocument();
    expect(screen.getByText('4 / 4 完成 · 用时 12:06')).toBeInTheDocument();
    expect(
      screen.getByText(
        '步骤属于环节 04「收尾结算」，由 方案 › 进图路线 定义；实例只读本轮结果',
      ),
    ).toBeInTheDocument();
    expect(screen.getByText('HUD · SETTLED')).toBeInTheDocument();
  });
});

describe('runtime step panel mapping', () => {
  test('maps route stages and current stage progress for real runtime data', () => {
    const plan = makePlanFixture('p1', '主号日常');
    const data: RuntimeWorkbenchData = {
      status: {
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
              round: 2,
              savedAt: 1_000,
            },
          },
        ],
      },
      plans: [plan],
      events: [],
      snapshot: null,
      selectedId: 'i-1',
      selectInstance: () => {},
      serviceRunning: true,
    };

    const view = buildRuntimeWorkbenchView(data);

    expect(view.stepPanel).toEqual({
      countLabel: '02 / 02 步',
      modeLabel: '路线 route-1 白天刷图 · 环节 02/02 · 顺序',
      footnote:
        '步骤属于环节 02「地图循环打怪」，由 方案 › 进图路线 定义；实例只读',
      selectedStageId: 'stage-2',
      stages: [
        {
          id: 'stage-1',
          index: '01',
          name: '传送至中转地图',
          stepCount: 2,
          status: 'done',
        },
        {
          id: 'stage-2',
          index: '02',
          name: '地图循环打怪',
          stepCount: 2,
          status: 'active',
        },
      ],
    });
  });
});
