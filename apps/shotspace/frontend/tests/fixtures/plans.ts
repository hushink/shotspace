import type {
  MapTemplate,
  Plan,
  RecognitionConfig,
  RotationStrategy,
  Route,
  Stage,
  Step,
  WindowBinding,
} from '../../src/app/planTypes';

const fallback = { retries: 2, onExhausted: 'unknown' as const };

function recognitionConfig() {
  return {
    currentMap: {
      item: 'currentMap' as const,
      config: {
        dataType: 'text' as const,
        roi: { x: 18, y: 12, width: 180, height: 24 },
        parse: {
          method: 'whole' as const,
          trim: true,
          stripWrapper: null,
          maxChars: 24,
        },
      },
      fallback,
    },
    autoLoot: {
      item: 'autoLoot' as const,
      config: {
        dataType: 'boolean' as const,
        roi: { x: 420, y: 700, width: 120, height: 24 },
        method: {
          kind: 'ocr' as const,
          parse: { condition: 'notEmpty' as const },
        },
      },
      fallback,
    },
    autoGrind: {
      item: 'autoGrind' as const,
      config: {
        dataType: 'boolean' as const,
        roi: { x: 300, y: 660, width: 44, height: 44 },
        method: {
          kind: 'templateMatch' as const,
          templateImage: 'auto_on.png',
          similarityThreshold: 0.85,
          colorFallback: {
            targetColor: '#e8c15a',
            tolerance: 12,
            minPixelRatio: 0.6,
          },
        },
      },
      fallback,
    },
    hp: {
      item: 'hp' as const,
      config: {
        dataType: 'number' as const,
        roi: { x: 18, y: 812, width: 100, height: 28 },
        parse: {
          method: 'segment' as const,
          delimiter: '/',
          segment: 1,
          stripPrefix: 'HP:',
        },
      },
      fallback,
    },
    maxHp: {
      item: 'maxHp' as const,
      config: {
        dataType: 'number' as const,
        roi: { x: 120, y: 812, width: 100, height: 28 },
        parse: {
          method: 'segment' as const,
          delimiter: '/',
          segment: 2,
          stripPrefix: null,
        },
      },
      fallback,
    },
  };
}

function defaultTemplate(): MapTemplate {
  const configs = recognitionConfig();
  return {
    id: 'tpl-default',
    name: '默认模板',
    isDefault: true,
    recognitionItems: [
      configs.currentMap,
      configs.autoGrind,
      configs.autoLoot,
      configs.hp,
      configs.maxHp,
    ],
    disabledItems: [],
  };
}

function step(id: string, x: number, y: number): Step {
  return {
    id,
    name: '点击坐标',
    coordinate: { x, y },
    input: null,
  };
}

function stage(id: string, name: string, mapName: string): Stage {
  return {
    id,
    name,
    kind: 'grind',
    mapName,
    templateId: null,
    steps: [step(`${id}-step-1`, 311, 340), step(`${id}-step-2`, 128, 96)],
  };
}

function routes(): Route[] {
  return [
    {
      id: 'route-1',
      name: '白天刷图',
      enabled: true,
      timeWindow: {
        start: { hour: 8, minute: 0 },
        end: { hour: 22, minute: 0 },
      },
      stages: [
        stage('stage-1', '传送至中转地图', '★大陆直通车★'),
        stage('stage-2', '地图循环打怪', '★元素王座★'),
      ],
    },
    {
      id: 'route-2',
      name: '回城补给',
      enabled: true,
      timeWindow: null,
      stages: [stage('stage-3', '回城补给', '比奇城')],
    },
  ];
}

export const PRIMARY_PLAN_ID = 'plan-3fe80f36-5bf0-4c89-8489-9a0dbc771dc3';
export const SECONDARY_PLAN_ID = 'plan-8a91c2d4-7f3e-4b10-a5d6-2c9e4f1a7b30';
export const THIRD_PLAN_ID = 'plan-c4e7a1b2-9d38-4f60-b8e2-5a1c7d3f9e04';

export function makePlanFixture(id = PRIMARY_PLAN_ID, name = '主号日常'): Plan {
  const binding: WindowBinding = {
    matchRules: {
      groups: [
        {
          id: 'group-main',
          name: '主窗口',
          logic: 'and',
          conditions: [
            {
              field: 'processName',
              operator: 'prefix',
              value: 'Mir2',
            },
          ],
        },
      ],
      secondaryCheck: {
        minWidth: 1024,
        minHeight: 768,
        requireVisible: true,
        requireNotMinimized: true,
        requireProcessResponsive: true,
        titleExcludes: ['更新'],
      },
    },
    excludedWindowFingerprints: [],
    scanIntervalSeconds: 60,
    gameRoot: 'E:/wu4游戏/传奇客户端',
  };
  const rotation: RotationStrategy = {
    mode: 'sequential',
    loopForever: true,
    retries: 2,
    allowSlotOverride: true,
  };
  return {
    id,
    name,
    enabled: true,
    createdAt: Date.parse('2026-12-13T08:00:00Z'),
    updatedAt: Date.parse('2026-12-13T21:04:33Z'),
    windowBinding: binding,
    mapTemplates: [
      {
        id: 'tpl-fugu',
        name: '复古通用',
        isDefault: false,
        recognitionItems: defaultTemplate().recognitionItems,
        disabledItems: [],
      },
      {
        id: 'tpl-bichon',
        name: '比奇省 · GOM',
        isDefault: false,
        recognitionItems: [],
        disabledItems: [],
      },
      defaultTemplate(),
    ],
    routePlan: { rotation, routes: routes() },
  };
}

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function blankPlan(id: string, name: string): Plan {
  const template = defaultTemplate();
  return {
    id,
    name,
    enabled: true,
    createdAt: Date.now(),
    updatedAt: Date.now(),
    windowBinding: makePlanFixture().windowBinding,
    mapTemplates: [
      {
        ...template,
        recognitionItems: [],
      },
    ],
    routePlan: {
      rotation: makePlanFixture().routePlan.rotation,
      routes: [],
    },
  };
}

export function createMockPlanApi() {
  const invoke = createMockInvoke();
  return {
    loadLibrary: async () => {
      const result = (await invoke('load_plan_library', {})) as {
        plans: Plan[];
      };
      return result.plans;
    },
    loadPlan: (id: string) => invoke('load_plan', { id }),
    createPlan: (id: string, name: string) =>
      invoke('create_plan', { id, name }),
    savePlan: (plan: Plan) => invoke('save_plan', { plan }),
    deletePlan: (id: string) => invoke('delete_plan', { id }),
    updatePlanMeta: (id: string, name: string, enabled: boolean) =>
      invoke('update_plan_meta', { id, name, enabled }),
    saveWindowBinding: (id: string, binding: WindowBinding) =>
      invoke('save_window_binding', { id, binding }),
    saveRotation: (id: string, rotation: RotationStrategy) =>
      invoke('save_rotation', { id, rotation }),
    saveTemplate: (id: string, template: MapTemplate) =>
      invoke('save_template', { id, template }),
    deleteTemplate: (id: string, templateId: string) =>
      invoke('delete_template', { id, templateId }),
    saveRoute: (id: string, route: Route) =>
      invoke('save_route', { id, route }),
    deleteRoute: (id: string, routeId: string) =>
      invoke('delete_route', { id, routeId }),
    saveStage: (id: string, routeId: string, stage: Stage) =>
      invoke('save_stage', { id, routeId, stage }),
    deleteStage: (id: string, routeId: string, stageId: string) =>
      invoke('delete_stage', { id, routeId, stageId }),
    saveStep: (id: string, routeId: string, stageId: string, step: Step) =>
      invoke('save_step', { id, routeId, stageId, step }),
    deleteStep: (
      id: string,
      routeId: string,
      stageId: string,
      stepId: string,
    ) => invoke('delete_step', { id, routeId, stageId, stepId }),
  };
}

export function defaultPlans(): Plan[] {
  return [
    makePlanFixture(PRIMARY_PLAN_ID, '主号日常'),
    makePlanFixture(SECONDARY_PLAN_ID, '夜间挂机'),
    makePlanFixture(THIRD_PLAN_ID, '打宝专线'),
  ];
}

type MockInvoke = (
  command: string,
  args?: Record<string, unknown>,
) => Promise<unknown>;

export function installMockInvoke(invoke: MockInvoke) {
  const internals = window as unknown as {
    __TAURI_INTERNALS__: { invoke: MockInvoke };
  };
  const restore = internals.__TAURI_INTERNALS__.invoke;
  internals.__TAURI_INTERNALS__.invoke = invoke;
  return () => {
    internals.__TAURI_INTERNALS__.invoke = restore;
  };
}

export function createMockInvoke(initialPlans: Plan[] = defaultPlans()) {
  let licenseActive = false;
  const plans = new Map<string, Plan>(
    initialPlans.map((plan) => [plan.id, clone(plan)]),
  );
  const globalTemplates = new Map<string, MapTemplate>(
    initialPlans
      .flatMap((plan) => plan.mapTemplates)
      .map((template) => [template.id, clone(template)]),
  );

  return async (command: string, args: Record<string, unknown> = {}) => {
    const planId = String(args.id ?? '');
    const plan = plans.get(planId);
    switch (command) {
      case 'license_status':
        return {
          mode: licenseActive ? 'active' : 'locked',
          plan: licenseActive ? 'basic' : null,
          windows: licenseActive ? 1 : 0,
          expiresOn: licenseActive ? '2099-12-31' : null,
          daysLeft: licenseActive ? 999 : 0,
          machineCode: 'TEST-MACHINE',
        };
      case 'license_activate':
        licenseActive = true;
        return {
          mode: 'active',
          plan: 'basic',
          windows: 1,
          expiresOn: '2099-12-31',
          daysLeft: 999,
          machineCode: 'TEST-MACHINE',
        };
      case 'load_plan_library':
        return { plans: clone([...plans.values()]) };
      case 'load_plan':
        return clone(plan ?? null);
      case 'load_global_templates':
        return clone([...globalTemplates.values()]);
      case 'save_global_template': {
        const template = clone(args.template as MapTemplate);
        globalTemplates.set(template.id, template);
        for (const item of plans.values()) {
          item.mapTemplates = item.mapTemplates.map((selected) =>
            selected.id === template.id
              ? { ...template, isDefault: selected.isDefault }
              : selected,
          );
        }
        return null;
      }
      case 'delete_global_template':
        return globalTemplates.delete(String(args.templateId));
      case 'create_plan': {
        const created = blankPlan(String(args.id), String(args.name));
        const selected = (args.templateIds as string[] | undefined) ?? [];
        if (selected.length > 0) {
          created.mapTemplates = selected
            .map((id, index) => {
              const template = globalTemplates.get(id);
              return template
                ? { ...clone(template), isDefault: index === 0 }
                : null;
            })
            .filter((template): template is MapTemplate => template !== null);
        }
        plans.set(created.id, created);
        return clone(created);
      }
      case 'save_plan': {
        const value = clone(args.plan as Plan);
        plans.set(value.id, value);
        return clone(value);
      }
      case 'update_plan_meta': {
        if (!plan) throw new Error('方案不存在');
        plan.name = String(args.name);
        plan.enabled = Boolean(args.enabled);
        plan.updatedAt = Date.now();
        return null;
      }
      case 'delete_plan':
        return plans.delete(planId);
      case 'ocr_region': {
        if (!plan) throw new Error('方案不存在');
        return '21139406/21139406';
      }
      case 'recognize_template_rois': {
        if (!plan) throw new Error('方案不存在');
        const requests =
          (args.rois as Array<{ item: string; roi: unknown }> | undefined) ??
          [];
        const keys =
          requests.length > 0
            ? requests.map((request) => request.item)
            : ((args.items as string[] | undefined) ?? []);
        const results: Record<string, { kind: 'text'; text: string }> = {};
        for (const key of keys) {
          results[key] = { kind: 'text', text: '21139406/21139406' };
        }
        return results;
      }
      case 'evaluate_recognition': {
        const config = args.config as RecognitionConfig;
        const text = String(args.text ?? '');
        if (config.dataType === 'boolean') {
          const matched = text.trim().length > 0;
          return {
            rawText: text,
            parsedText: matched ? text : '',
            value: matched ? '真' : '假',
            matched,
          };
        }
        if (config.dataType === 'number') {
          if (config.parse.method === 'segment') {
            const value =
              text.split(config.parse.delimiter)[config.parse.segment - 1] ??
              '';
            return {
              rawText: text,
              parsedText: value.trim(),
              value: value.trim(),
              matched: null,
            };
          }
          const value = text.replace(/[^\d.]/g, '');
          return { rawText: text, parsedText: value, value, matched: null };
        }
        return {
          rawText: text,
          parsedText: text,
          value: text,
          matched: null,
        };
      }
      case 'save_window_binding':
        if (!plan) throw new Error('方案不存在');
        plan.windowBinding = clone(args.binding as WindowBinding);
        plan.updatedAt = Date.now();
        return null;
      case 'resolve_step_coordinate': {
        if (!plan) throw new Error('方案不存在');
        return {
          x: 334,
          y: 337,
          playerX: 333,
          playerY: 333,
          ocrText: '333:333',
        };
      }
      case 'read_player_anchor': {
        if (!plan) throw new Error('方案不存在');
        return { x: 333, y: 333, ocrText: '333:333' };
      }
      case 'focus_matched_window': {
        if (!plan) throw new Error('方案不存在');
        const binding =
          (args.windowBinding as WindowBinding | undefined) ??
          plan.windowBinding;
        if (binding.matchRules.groups.length === 0) return null;
        return {
          handle: '0xB013',
          x: 120,
          y: 80,
          width: 1280,
          height: 720,
          title: '地狱杀神 · 0729-0730区',
          processName: 'game.exe',
        };
      }
      case 'scan_plan_windows': {
        if (!plan) throw new Error('方案不存在');
        const binding =
          (args.windowBinding as WindowBinding | undefined) ??
          plan.windowBinding;
        if (binding.matchRules.groups.length === 0) {
          return { scanned: 5, matched: [], elapsedMs: 18 };
        }
        const groupName = binding.matchRules.groups[0]?.name ?? '主窗口';
        const candidates = [
          {
            fingerprint: '8C4A2F71',
            processName: 'game.exe',
            processPath: 'E:/wu4游戏/传奇客户端/game.exe',
            appName: 'game',
            title: '地狱杀神 · 0729-0730区',
            className: 'LegendWindow',
            handle: '0xA2F7',
            width: 1280,
            height: 720,
            minimized: false,
            matchedGroup: groupName,
          },
          {
            fingerprint: '1D9B7C02',
            processName: 'game.exe',
            processPath: 'E:/wu4游戏/传奇客户端/game.exe',
            appName: 'game',
            title: '雷霆二区 · 0730区',
            className: 'LegendWindow',
            handle: '0xB013',
            width: 1600,
            height: 900,
            minimized: false,
            matchedGroup: groupName,
          },
        ];
        return {
          scanned: 5,
          matched: candidates.filter(
            (candidate) =>
              !plan.windowBinding.excludedWindowFingerprints.includes(
                candidate.fingerprint,
              ),
          ),
          elapsedMs: 18,
        };
      }
      case 'save_rotation':
        if (!plan) throw new Error('方案不存在');
        plan.routePlan.rotation = clone(args.rotation as RotationStrategy);
        plan.updatedAt = Date.now();
        return null;
      case 'save_template': {
        if (!plan) throw new Error('方案不存在');
        const template = clone(args.template as MapTemplate);
        const index = plan.mapTemplates.findIndex(
          (item) => item.id === template.id,
        );
        if (template.isDefault) {
          plan.mapTemplates = plan.mapTemplates.map((item) => ({
            ...item,
            isDefault: false,
          }));
        }
        if (index >= 0) plan.mapTemplates[index] = template;
        else plan.mapTemplates.push(template);
        plan.updatedAt = Date.now();
        return null;
      }
      case 'delete_template':
        if (!plan) throw new Error('方案不存在');
        plan.mapTemplates = plan.mapTemplates.filter(
          (item) => item.id !== args.templateId,
        );
        plan.updatedAt = Date.now();
        return null;
      case 'choose_template_image':
        return { name: 'uploaded-template.png', bytes: [] };
      case 'read_template_image':
        return [];
      case 'test_template_match':
        return {
          matched: true,
          similarity: 0.97,
          colorRatio: null,
          matchedBy: 'similarity',
        };
      case 'save_route': {
        if (!plan) throw new Error('方案不存在');
        const route = clone(args.route as Route);
        const index = plan.routePlan.routes.findIndex(
          (item) => item.id === route.id,
        );
        if (index >= 0) plan.routePlan.routes[index] = route;
        else plan.routePlan.routes.push(route);
        plan.updatedAt = Date.now();
        return null;
      }
      case 'delete_route': {
        if (!plan) throw new Error('方案不存在');
        plan.routePlan.routes = plan.routePlan.routes.filter(
          (item) => item.id !== args.routeId,
        );
        plan.updatedAt = Date.now();
        return null;
      }
      case 'save_stage': {
        if (!plan) throw new Error('方案不存在');
        const route = plan.routePlan.routes.find(
          (item) => item.id === args.routeId,
        );
        if (!route) throw new Error('路线不存在');
        const value = clone(args.stage as Stage);
        const index = route.stages.findIndex((item) => item.id === value.id);
        if (index >= 0) route.stages[index] = value;
        else route.stages.push(value);
        plan.updatedAt = Date.now();
        return null;
      }
      case 'delete_stage': {
        if (!plan) throw new Error('方案不存在');
        const route = plan.routePlan.routes.find(
          (item) => item.id === args.routeId,
        );
        if (route) {
          route.stages = route.stages.filter(
            (item) => item.id !== args.stageId,
          );
        }
        plan.updatedAt = Date.now();
        return null;
      }
      case 'save_step': {
        if (!plan) throw new Error('方案不存在');
        const route = plan.routePlan.routes.find(
          (item) => item.id === args.routeId,
        );
        const stage = route?.stages.find((item) => item.id === args.stageId);
        if (!stage) throw new Error('环节不存在');
        const value = clone(args.step as Step);
        const index = stage.steps.findIndex((item) => item.id === value.id);
        if (index >= 0) stage.steps[index] = value;
        else stage.steps.push(value);
        plan.updatedAt = Date.now();
        return null;
      }
      case 'delete_step': {
        if (!plan) throw new Error('方案不存在');
        const route = plan.routePlan.routes.find(
          (item) => item.id === args.routeId,
        );
        const stage = route?.stages.find((item) => item.id === args.stageId);
        if (stage) {
          stage.steps = stage.steps.filter((item) => item.id !== args.stepId);
        }
        plan.updatedAt = Date.now();
        return null;
      }
      case 'plugin:dialog|open':
        return 'D:/Games/Mir2';
      default:
        if (command.startsWith('plugin:') || command === 'sync_tray_state') {
          return null;
        }
        throw new Error(`未模拟的 Tauri 命令：${command}`);
    }
  };
}
