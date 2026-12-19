import { describe, expect, test } from '@rstest/core';
import type { Plan } from '../src/app/planTypes';
import type { RuntimeStatus } from '../src/app/runtimeApi';
import {
  buildRuntimeHud,
  buildRuntimeWorkbenchView,
  formatRuntimeEvent,
  type RuntimeWorkbenchData,
  shouldPollRuntime,
} from '../src/app/runtimeWorkbench';

const plan = {
  id: 'p1',
  name: '主号日常',
  enabled: true,
  createdAt: 0,
  updatedAt: 0,
  mapTemplates: [],
  windowBinding: {
    matchRules: { groups: [], secondaryCheck: {} },
    excludedWindowFingerprints: [],
    scanIntervalSeconds: 60,
    gameRoot: null,
  },
  routePlan: {
    rotation: {
      mode: 'sequential',
      loopForever: true,
      retries: 2,
      allowSlotOverride: true,
    },
    routes: [
      {
        id: 'route-1',
        name: '白天刷图',
        enabled: true,
        timeWindow: null,
        stages: [
          {
            id: 'stage-1',
            name: '传送',
            kind: 'transfer',
            mapName: '盟重省',
            templateId: null,
            steps: [
              {
                id: 's1',
                name: '点击传送员',
                coordinate: { x: 1, y: 2 },
                delayMs: null,
                input: null,
              },
            ],
          },
          {
            id: 'stage-2',
            name: '地图循环打怪',
            kind: 'grind',
            mapName: '元素王座',
            templateId: null,
            steps: [
              {
                id: 's2',
                name: '点击坐标',
                coordinate: { x: 10, y: 20 },
                delayMs: 100,
                input: null,
              },
              {
                id: 's3',
                name: '释放技能',
                coordinate: null,
                delayMs: null,
                input: [
                  { kind: 'key', key: 'F2', pressed: true },
                  { kind: 'key', key: 'F2', pressed: false },
                ],
              },
            ],
          },
        ],
      },
      {
        id: 'route-2',
        name: '回城补给',
        enabled: false,
        timeWindow: null,
        stages: [],
      },
    ],
  },
} as unknown as Plan;

const status: RuntimeStatus = {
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

function data(
  overrides: Partial<RuntimeWorkbenchData> = {},
): RuntimeWorkbenchData {
  return {
    status,
    plans: [plan],
    events: [],
    snapshot: null,
    selectedId: 'i-1',
    selectInstance: () => {},
    serviceRunning: true,
    ...overrides,
  };
}

describe('runtimeWorkbench mapping', () => {
  test('maps runtime status, plan routes and steps into the live workbench view', () => {
    const view = buildRuntimeWorkbenchView(data());

    expect(view.instances).toHaveLength(1);
    expect(view.instances[0]).toMatchObject({
      id: 'i-1',
      name: '地狱杀神 · 0729-0730区',
      account: '主号日常',
      status: 'running',
      server: '8C4A2F71',
      route: 'route-1 白天刷图',
      stage: '地图循环打怪 · 01/02',
      mode: '顺序',
    });
    expect(view.routes).toEqual([
      { id: 'route-1', name: '白天刷图', disabled: false, progress: '2 / 2' },
      { id: 'route-2', name: '回城补给', disabled: true, progress: '关闭' },
    ]);
    expect(view.steps).toEqual([
      {
        index: '01',
        kind: 'MAP',
        name: '点击坐标',
        target: '10:20',
        duration: '100 ms',
        status: 'done',
      },
      {
        index: '02',
        kind: 'KEY',
        name: '释放技能',
        target: 'F2 + F2',
        duration: '—',
        status: 'active',
      },
    ]);
    expect(view.status).toMatchObject({
      stage: '地图循环打怪',
      route: 'route-1 · 白天刷图',
      routeId: 'route-1',
      routeName: '白天刷图',
      steps: '02 / 03',
      stageProgress: '02 / 02 · 100%',
      routeStagesLabel: '路线 route-1 · 环节 02/02',
      stepsLabel: '02 / 03 步',
      liveLabel: 'LIVE',
      liveTone: 'jade',
      windowNote: '窗口 8C4A2F71',
      rotationLabel: '路线间 顺序 · 无限循环 · 线内固定顺序',
    });
    expect(view.status.progress).toBe(67);
    expect(view.status.subtitle).toContain(
      '1 个实例 · 方案 主号日常 · 2 条路线 · 1 运行中',
    );
    expect(view.status.roundText).toBe(
      '第 03 轮 · 路线 route-1 白天刷图 · 环节 02/02 · 步骤 02/03',
    );
    expect(view.runtimeMeta['i-1']).toEqual({
      planId: 'p1',
      fingerprint: '8C4A2F71AABBCCDD',
    });
    expect(view.hud.map).toBe('—');
  });

  test('maps paused service state to waiting instances and a paused badge', () => {
    const view = buildRuntimeWorkbenchView(
      data({ status: { ...status, state: 'paused' }, serviceRunning: false }),
    );
    expect(view.instances[0].status).toBe('waiting');
    expect(view.status.liveLabel).toBe('已暂停');
    expect(view.status.liveTone).toBe('amber');
    expect(view.serviceRunning).toBe(false);
  });

  test('maps a recognition snapshot into HUD rows and bar percentages', () => {
    const hud = buildRuntimeHud({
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
        autoLoot: { kind: 'boolean', value: 'unknown' },
        isDead: { kind: 'boolean', value: 'false' },
        currentMap: { kind: 'text', value: '元素王座' },
        characterPosition: { kind: 'text', value: '136:166' },
      },
    });

    expect(hud.rows).toEqual([
      { label: 'HP', value: '500 / 1000' },
      { label: 'MP', value: '30 / 60' },
      { label: '等级', value: '128' },
      { label: '复活状态', value: '可用' },
      { label: '自动挂机', value: '真' },
      { label: '自动捡物', value: '无法判定' },
      { label: '是否死亡', value: '否' },
    ]);
    expect(hud.map).toBe('元素王座 · 136:166');
    expect(hud.hpPercent).toBe(50);
    expect(hud.mpPercent).toBe(50);
  });

  test('polls runtime details only while running with assigned instances', () => {
    expect(shouldPollRuntime(status)).toBe(true);
    expect(
      shouldPollRuntime({
        ...status,
        state: 'paused',
        masterSwitch: false,
      }),
    ).toBe(false);
    expect(
      shouldPollRuntime({
        ...status,
        state: 'stopped',
        masterSwitch: false,
      }),
    ).toBe(false);
    expect(
      shouldPollRuntime({
        ...status,
        state: 'running',
        instances: [],
      }),
    ).toBe(false);
  });

  test('formats runtime events into event stream rows', () => {
    expect(
      formatRuntimeEvent({
        atMs: 0,
        kind: { type: 'roundStarted', round: 3, routeId: 'route-1' },
      }),
    ).toBe('round 03  start');
    expect(
      formatRuntimeEvent({
        atMs: 0,
        kind: {
          type: 'roundSettled',
          round: 3,
          routeId: 'route-1',
          stepsCompleted: 3,
          durationMs: 120,
        },
      }),
    ).toBe('round 03  settle  3 步 · 120ms');
    expect(
      formatRuntimeEvent({
        atMs: 0,
        kind: {
          type: 'notification',
          level: 'warn',
          message: '已暂停：全局急停热键',
        },
      }),
    ).toBe('已暂停：全局急停热键');

    const view = buildRuntimeWorkbenchView(
      data({
        events: [
          {
            atMs: 1_000,
            kind: {
              type: 'notification',
              level: 'warn',
              message: '已暂停：全局急停热键',
            },
          },
        ],
      }),
    );
    expect(view.events).toHaveLength(1);
    expect(view.events[0].text).toBe('已暂停：全局急停热键');
  });
});
