import { useCallback, useEffect, useRef, useState } from 'react';
import { planApi } from './planApi';
import type { InputEvent, Plan, Route, Stage, Step } from './planTypes';
import {
  type RecognitionValue,
  type RuntimeCheckpoint,
  type RuntimeEvent,
  type RuntimeInstanceStatus,
  type RuntimeSnapshot,
  type RuntimeStatus,
  runtimeEvents,
  runtimeSnapshot,
  runtimeStatus,
  subscribeRuntimeStatus,
} from './runtimeApi';
import type {
  EventRow,
  HudRow,
  InstanceStatus,
  InstanceSummary,
  RouteSummary,
  StagePanelStatus,
  StageTabSummary,
  StepRow,
  StepStatus,
} from './types';
import { isTauriWindow } from './windowControls';

/** 仅在服务运行且已有实例时轮询事件与识别快照；关闭服务后停止轮询避免刷库。 */
export function shouldPollRuntime(status: RuntimeStatus): boolean {
  return status.state === 'running' && status.instances.length > 0;
}

/** 工作台从运行时命令拿到的原始数据。 */
export interface RuntimeWorkbenchData {
  status: RuntimeStatus;
  plans: Plan[];
  events: RuntimeEvent[];
  snapshot: RuntimeSnapshot | null;
  selectedId?: string;
  selectInstance: (id: string) => void;
  serviceRunning: boolean;
  /** 将命令返回的最新状态立即应用到视图（宿主 hook 提供）。 */
  applyStatus?: (status: RuntimeStatus) => void;
  /** 主动重新拉取状态、事件、快照与方案。 */
  refresh?: () => void;
}

export interface WorkbenchHud {
  rows: HudRow[];
  map: string;
  hpPercent: number;
  mpPercent: number;
}

export interface WorkbenchStatusMetrics {
  stage: string;
  route: string;
  routeId: string | null;
  routeName: string;
  steps: string;
  stageProgress: string;
  elapsed: string;
  eta: string;
  heartbeat: string;
  progress: number;
  routeHeadline: string;
  routeStagesLabel: string;
  stepsLabel: string;
  subtitle: string;
  sidebarFooter: string;
  roundText: string;
  liveLabel: string;
  liveTone: 'jade' | 'amber' | 'red';
  rotationLabel: string;
  windowNote: string;
  stepFootnote: string;
}

export interface RuntimeStepPanel {
  countLabel: string;
  modeLabel: string;
  footnote: string;
  selectedStageId?: string;
  stages: StageTabSummary[];
}

export interface RuntimeWorkbenchView {
  instances: InstanceSummary[];
  routes: RouteSummary[];
  steps: StepRow[];
  events: EventRow[];
  hud: WorkbenchHud;
  status: WorkbenchStatusMetrics;
  stepPanel: RuntimeStepPanel;
  runtimeMeta: Record<string, { planId: string; fingerprint: string }>;
  serviceRunning: boolean;
}

function pad2(value: number): string {
  return String(Math.max(0, value)).padStart(2, '0');
}

function rotationModeLabel(
  mode: Plan['routePlan']['rotation']['mode'],
): string {
  if (mode === 'random') return '随机';
  if (mode === 'ai') return 'AI 自动';
  return '顺序';
}

function stepPanelModeLabel(
  mode: Plan['routePlan']['rotation']['mode'] | undefined,
): string {
  if (mode === 'random') return '随机';
  if (mode === 'ai') return 'AI 择优';
  return '顺序';
}

function rotationLabel(plan: Plan): string {
  const rotation = plan.routePlan.rotation;
  const loop = rotation.loopForever ? '无限循环' : '单次执行';
  return `路线间 ${rotationModeLabel(rotation.mode)} · ${loop} · 线内固定顺序`;
}

function findRoute(
  plan: Plan | undefined,
  progress: RuntimeCheckpoint | null | undefined,
): Route | undefined {
  if (!plan || !progress) return undefined;
  return plan.routePlan.routes.find((route) => route.id === progress.routeId);
}

function findStage(
  route: Route | undefined,
  progress: RuntimeCheckpoint | null | undefined,
): Stage | undefined {
  if (!route || !progress) return undefined;
  return route.stages.find((stage) => stage.id === progress.stageId);
}

function summarizeInput(input: readonly InputEvent[]): string {
  const parts = input.map((event) => {
    if (event.kind === 'key') return event.key;
    if (event.button === 'left') return '左键';
    if (event.button === 'right') return '右键';
    return '中键';
  });
  return parts.length > 0 ? parts.join(' + ') : '—';
}

function stepKind(step: Step): string {
  if (step.coordinate) return 'MAP';
  if (step.input?.some((event) => event.kind === 'mouseButton')) return 'MOUSE';
  if (step.input && step.input.length > 0) return 'KEY';
  return 'WAIT';
}

function stepTarget(step: Step): string {
  if (step.coordinate) return `${step.coordinate.x}:${step.coordinate.y}`;
  if (step.input && step.input.length > 0) return summarizeInput(step.input);
  if (step.delayMs) return `等待 ${step.delayMs} ms`;
  return '—';
}

function buildStepRows(
  stage: Stage | undefined,
  progressStepIndex: number | null,
): { rows: StepRow[]; completed: number; total: number } {
  const steps = stage?.steps ?? [];
  const total = steps.length;
  const current =
    progressStepIndex === null
      ? null
      : Math.min(Math.max(0, progressStepIndex), total);
  const rows = steps.map((step, index) => {
    let status: StepStatus = 'pending';
    if (current !== null) {
      if (index < current) status = 'done';
      else if (index === current && current < total) status = 'active';
    }
    return {
      index: pad2(index + 1),
      kind: stepKind(step),
      name: step.name,
      target: stepTarget(step),
      duration: step.delayMs != null ? `${step.delayMs} ms` : '—',
      status,
    };
  });
  return { rows, completed: current ?? 0, total };
}

function timeLabel(atMs: number): string {
  const date = new Date(atMs);
  return [date.getHours(), date.getMinutes(), date.getSeconds()]
    .map((value) => String(value).padStart(2, '0'))
    .join(':');
}

/** 把运行时事件渲染成事件流单行文本。 */
export function formatRuntimeEvent(event: RuntimeEvent): string {
  const kind = event.kind as Record<string, unknown> & { type: string };
  const text = (key: string) => String(kind[key] ?? '');
  switch (kind.type) {
    case 'roundStarted':
      return `round ${pad2(Number(kind.round ?? 0))}  start`;
    case 'roundSettled':
      return `round ${pad2(Number(kind.round ?? 0))}  settle  ${text('stepsCompleted')} 步 · ${text('durationMs')}ms`;
    case 'stepSucceeded':
      return `step ${pad2(Number(kind.stepIndex ?? 0) + 1)}  ${text('stageId')}  ok`;
    case 'stepFailed':
      return `step ${pad2(Number(kind.stepIndex ?? 0) + 1)}  ${text('stageId')}  失败(${text('attempt')}/${text('maxAttempts')}) ${text('reason')}`;
    case 'instanceBound':
      return `绑定窗口 ${text('fingerprint')} · 方案 ${text('planId')}`;
    case 'instanceLost':
      return `丢失窗口 ${text('fingerprint')} · ${text('reason')}`;
    case 'instanceStateChanged':
      return `实例状态 ${text('from')} → ${text('to')}`;
    case 'serviceStateChanged':
      return `服务状态 ${text('from')} → ${text('to')}`;
    case 'notification':
    case 'log':
      return text('message');
    default:
      return kind.type;
  }
}

function buildEventRows(events: readonly RuntimeEvent[]): EventRow[] {
  return events.map((event) => ({
    time: timeLabel(event.atMs),
    text: formatRuntimeEvent(event),
  }));
}

function formatNumber(value: number): string {
  if (Number.isInteger(value)) return String(value);
  return String(Math.round(value * 100) / 100);
}

function numberValue(value: RecognitionValue | undefined): number | null {
  return value?.kind === 'number' ? value.value : null;
}

function booleanLabel(value: RecognitionValue | undefined): string {
  if (value?.kind !== 'boolean') return '—';
  if (value.value === 'true') return '真';
  if (value.value === 'false') return '假';
  if (value.value === 'unknown') return '无法判定';
  return '—';
}

function booleanFlag(
  value: RecognitionValue | undefined,
): 'true' | 'false' | 'unknown' | null {
  if (value?.kind !== 'boolean') return null;
  if (
    value.value === 'true' ||
    value.value === 'false' ||
    value.value === 'unknown'
  ) {
    return value.value;
  }
  return null;
}

/** 把最近一次识别快照映射成 HUD 行与血蓝条比例。 */
export function buildRuntimeHud(
  snapshot: RuntimeSnapshot | null,
): WorkbenchHud {
  const values = snapshot?.values ?? {};
  const hp = numberValue(values.hp);
  const maxHp = numberValue(values.maxHp);
  const mp = numberValue(values.mp);
  const maxMp = numberValue(values.maxMp);
  const level = numberValue(values.level);
  const revive = booleanFlag(values.reviveAvailable);
  const dead = booleanFlag(values.isDead);
  const mapName =
    values.currentMap?.kind === 'text' ? values.currentMap.value : null;
  const coordinate =
    values.characterPosition?.kind === 'text'
      ? values.characterPosition.value
      : null;
  const percent = (current: number | null, maximum: number | null) =>
    current !== null && maximum !== null && maximum > 0
      ? Math.max(0, Math.min(100, Math.round((current / maximum) * 100)))
      : 0;
  return {
    rows: [
      {
        label: 'HP',
        value:
          hp !== null && maxHp !== null
            ? `${formatNumber(hp)} / ${formatNumber(maxHp)}`
            : '—',
      },
      {
        label: 'MP',
        value:
          mp !== null && maxMp !== null
            ? `${formatNumber(mp)} / ${formatNumber(maxMp)}`
            : '—',
      },
      { label: '等级', value: level !== null ? formatNumber(level) : '—' },
      {
        label: '复活状态',
        value: revive === 'true' ? '可用' : revive === 'false' ? '不可用' : '—',
      },
      { label: '自动挂机', value: booleanLabel(values.autoGrind) },
      { label: '自动捡物', value: booleanLabel(values.autoLoot) },
      {
        label: '是否死亡',
        value: dead === 'true' ? '是' : dead === 'false' ? '否' : '—',
      },
    ],
    map: mapName
      ? coordinate
        ? `${mapName} · ${coordinate}`
        : mapName
      : (coordinate ?? '—'),
    hpPercent: percent(hp, maxHp),
    mpPercent: percent(mp, maxMp),
  };
}

function routeProgress(
  route: Route,
  progress: RuntimeCheckpoint | null,
): string {
  if (!route.enabled) return '关闭';
  const total = route.stages.length;
  if (!progress || progress.routeId !== route.id) return `0 / ${total}`;
  const stageIndex = route.stages.findIndex(
    (stage) => stage.id === progress.stageId,
  );
  return `${Math.min(Math.max(stageIndex, 0) + 1, total)} / ${total}`;
}

function toInstanceSummary(
  runtime: RuntimeInstanceStatus,
  plan: Plan | undefined,
  serviceRunning: boolean,
  observedMapName?: string,
): InstanceSummary {
  const status: InstanceStatus =
    runtime.state === 'abnormal'
      ? 'abnormal'
      : runtime.state === 'running' && !runtime.frozen && serviceRunning
        ? 'running'
        : 'waiting';
  const progress = runtime.progress;
  const route = findRoute(plan, progress);
  const stage = findStage(route, progress);
  const stageSteps = stage?.steps.length ?? 0;
  const stepIndex = progress ? Math.min(progress.stepIndex, stageSteps) : 0;
  const windowTitle = runtime.windowTitle?.trim();
  const planName = plan?.name;
  const name = windowTitle || planName || `实例 ${runtime.id}`;
  const account =
    windowTitle && planName ? planName : runtime.fingerprint.slice(0, 8);
  return {
    id: runtime.id,
    name,
    mapName: observedMapName || stage?.mapName || '地图识别中',
    account,
    status,
    server: runtime.fingerprint.slice(0, 8),
    route: route ? `${route.id} ${route.name}` : '待轮转',
    stage: stage
      ? `${stage.name} · ${pad2(stepIndex)}/${pad2(stageSteps)}`
      : '— · 00/00',
    mode: plan ? rotationModeLabel(plan.routePlan.rotation.mode) : '—',
  };
}

function liveStatus(status: RuntimeStatus): {
  label: string;
  tone: 'jade' | 'amber' | 'red';
} {
  switch (status.state) {
    case 'running':
      return { label: 'LIVE', tone: 'jade' };
    case 'starting':
      return { label: 'STARTING', tone: 'amber' };
    case 'pausing':
    case 'paused':
      return { label: '已暂停', tone: 'amber' };
    case 'stopping':
    case 'stopped':
      return { label: 'STOPPED', tone: 'amber' };
    case 'error':
      return { label: 'ERROR', tone: 'red' };
  }
}

/** 把运行时原始数据映射成工作台视图模型（纯函数，便于测试）。 */
export function buildRuntimeWorkbenchView(
  data: RuntimeWorkbenchData,
): RuntimeWorkbenchView {
  const { status, plans, events, snapshot } = data;
  const serviceRunning =
    status.state === 'running' || status.state === 'starting';
  const selectedRuntime =
    status.instances.find((instance) => instance.id === data.selectedId) ??
    status.instances[0];
  const planFor = (planId: string) => plans.find((plan) => plan.id === planId);
  const observedMapName =
    snapshot?.values.currentMap?.kind === 'text'
      ? snapshot.values.currentMap.value
      : undefined;
  const instances = status.instances.map((runtime) =>
    toInstanceSummary(
      runtime,
      planFor(runtime.planId),
      serviceRunning,
      runtime.id === selectedRuntime?.id ? observedMapName : undefined,
    ),
  );
  const plan = selectedRuntime ? planFor(selectedRuntime.planId) : undefined;
  const progress = selectedRuntime?.progress ?? null;
  const route = findRoute(plan, progress);
  const stage = findStage(route, progress);
  const panelRoute =
    route ??
    plan?.routePlan.routes.find((item) => item.enabled) ??
    plan?.routePlan.routes[0];
  const panelStage = stage ?? panelRoute?.stages[0];
  const panelStageIndex =
    panelRoute && panelStage
      ? panelRoute.stages.findIndex((item) => item.id === panelStage.id)
      : -1;
  const panelStageOrdinal = panelStageIndex >= 0 ? panelStageIndex + 1 : 0;
  const panelStagesCount = panelRoute?.stages.length ?? 0;
  const panelProgressStageIndex =
    progress && panelRoute && progress.routeId === panelRoute.id
      ? panelRoute.stages.findIndex((item) => item.id === progress.stageId)
      : -1;
  const panelStages: StageTabSummary[] = (panelRoute?.stages ?? []).map(
    (item, index) => {
      let stageStatus: StagePanelStatus = 'pending';
      if (panelProgressStageIndex >= 0) {
        if (index < panelProgressStageIndex) stageStatus = 'done';
        else if (index === panelProgressStageIndex) stageStatus = 'active';
      }
      return {
        id: item.id,
        index: pad2(index + 1),
        name: item.name,
        stepCount: item.steps.length,
        status: stageStatus,
      };
    },
  );
  const routeRows: RouteSummary[] = (plan?.routePlan.routes ?? []).map(
    (item) => ({
      id: item.id,
      name: item.name,
      disabled: !item.enabled,
      progress: routeProgress(item, progress),
    }),
  );
  const stageIndex =
    progress && route
      ? route.stages.findIndex((item) => item.id === progress.stageId)
      : -1;
  const stagesCount = route?.stages.length ?? 0;
  const stageOrdinal = stageIndex >= 0 ? stageIndex + 1 : 0;
  const { rows: steps, completed } = buildStepRows(
    panelStage,
    progress ? progress.stepIndex : null,
  );
  const panelStepTotal = panelStage?.steps.length ?? 0;
  const progressOnPanelStage =
    progress !== null &&
    panelRoute !== undefined &&
    progress.routeId === panelRoute.id &&
    progress.stageId === panelStage?.id;
  const stepPointer = progressOnPanelStage
    ? Math.min(progress.stepIndex, panelStepTotal)
    : 0;
  const displayedStep =
    progressOnPanelStage && panelStepTotal > 0
      ? Math.min(
          stepPointer >= panelStepTotal ? panelStepTotal : stepPointer + 1,
          panelStepTotal,
        )
      : 0;
  const stepCountLabel = `${pad2(displayedStep)} / ${pad2(panelStepTotal)} 步`;
  const stepModeLabel = `路线 ${
    panelRoute ? `${panelRoute.id} ${panelRoute.name}` : '—'
  } · 环节 ${pad2(panelStageOrdinal)}/${pad2(panelStagesCount)} · ${stepPanelModeLabel(
    plan?.routePlan.rotation.mode,
  )}`;
  const stepFootnote = panelStage
    ? `步骤属于环节 ${pad2(panelStageOrdinal)}「${panelStage.name}」，由 方案 › 进图方案 定义；实例只读`
    : '尚未绑定环节，等待运行时扫描后展示步骤';
  const stepsBefore =
    route && stageIndex > 0
      ? route.stages
          .slice(0, stageIndex)
          .reduce((sum, item) => sum + item.steps.length, 0)
      : 0;
  const routeTotalSteps = route
    ? route.stages.reduce((sum, item) => sum + item.steps.length, 0)
    : 0;
  const routeCompletedSteps = stepsBefore + completed;
  const overallProgress =
    routeTotalSteps > 0
      ? Math.round((routeCompletedSteps / routeTotalSteps) * 100)
      : 0;
  const stagePercent =
    stagesCount > 0 ? Math.round((stageOrdinal / stagesCount) * 100) : 0;
  const counts = {
    running: instances.filter((instance) => instance.status === 'running')
      .length,
    waiting: instances.filter((instance) => instance.status === 'waiting')
      .length,
    abnormal: instances.filter((instance) => instance.status === 'abnormal')
      .length,
  };
  const live = liveStatus(status);
  const runtimeMeta: Record<string, { planId: string; fingerprint: string }> =
    {};
  for (const instance of status.instances) {
    runtimeMeta[instance.id] = {
      planId: instance.planId,
      fingerprint: instance.fingerprint,
    };
  }
  return {
    instances,
    routes: routeRows,
    steps,
    events: buildEventRows(events),
    hud: buildRuntimeHud(snapshot),
    status: {
      stage: stage?.name ?? '—',
      route: route ? `${route.id} · ${route.name}` : '—',
      routeId: route?.id ?? null,
      routeName: route?.name ?? '待选择路线',
      steps: `${pad2(routeCompletedSteps)} / ${pad2(routeTotalSteps)}`,
      stageProgress:
        stagesCount > 0 && stageOrdinal > 0
          ? `${pad2(stageOrdinal)} / ${pad2(stagesCount)} · ${stagePercent}%`
          : '00 / 00 · 0%',
      elapsed: '—',
      eta: '—',
      heartbeat: '—',
      progress: overallProgress,
      routeHeadline: route ? `${route.id} ${route.name}` : '—',
      routeStagesLabel: route
        ? `路线 ${route.id} · 环节 ${pad2(stageOrdinal)}/${pad2(stagesCount)}`
        : '路线 — · 环节 00/00',
      stepsLabel: `${pad2(routeCompletedSteps)} / ${pad2(routeTotalSteps)} 步`,
      subtitle: `${instances.length} 个实例 · ${plan ? `方案 ${plan.name}` : '无方案'} · ${routeRows.length} 条路线 · ${counts.running} 运行中 · ${counts.waiting} 待运行 · ${counts.abnormal} 异常`,
      sidebarFooter: `INSTANCES · ${counts.running} 运行 · ${counts.waiting} 待运行 · ${counts.abnormal} 异常`,
      roundText:
        progress && route
          ? `第 ${pad2(progress.round)} 轮 · 路线 ${route.id} ${route.name} · 环节 ${pad2(stageOrdinal)}/${pad2(stagesCount)} · 步骤 ${pad2(routeCompletedSteps)}/${pad2(routeTotalSteps)}`
          : `第 ${pad2(progress?.round ?? 0)} 轮 · 等待开始`,
      liveLabel: live.label,
      liveTone: live.tone,
      rotationLabel: plan
        ? rotationLabel(plan)
        : '路线间 顺序 · 无限循环 · 线内固定顺序',
      windowNote: selectedRuntime
        ? `窗口 ${selectedRuntime.fingerprint.slice(0, 8)}`
        : '—',
      stepFootnote,
    },
    stepPanel: {
      countLabel: stepCountLabel,
      modeLabel: stepModeLabel,
      footnote: stepFootnote,
      selectedStageId: panelStage?.id,
      stages: panelStages,
    },
    runtimeMeta,
    serviceRunning,
  };
}

/** 订阅宿主运行时命令；浏览器预览或测试环境（无宿主数据）返回 null。 */
export function useRuntimeWorkbench(): RuntimeWorkbenchData | null {
  const active = isTauriWindow();
  const [status, setStatus] = useState<RuntimeStatus | null>(null);
  const [plans, setPlans] = useState<Plan[]>([]);
  const [events, setEvents] = useState<RuntimeEvent[]>([]);
  const [snapshot, setSnapshot] = useState<RuntimeSnapshot | null>(null);
  const [selectedId, setSelectedId] = useState<string | undefined>(undefined);
  const selectedRef = useRef<string | undefined>(undefined);
  const disposedRef = useRef(false);
  const libraryRef = useRef<{ at: number; plans: Plan[] }>({
    at: 0,
    plans: [],
  });

  const applyStatus = useCallback((next: RuntimeStatus) => {
    setStatus(next);
    if (next.instances.length === 0) {
      selectedRef.current = undefined;
      setSelectedId(undefined);
    } else if (
      !selectedRef.current ||
      !next.instances.some((instance) => instance.id === selectedRef.current)
    ) {
      const nextId = next.instances[0]?.id;
      selectedRef.current = nextId;
      setSelectedId(nextId);
    }
  }, []);

  const refreshDetails = useCallback(
    async (options?: { includeLibrary?: boolean; forceLibrary?: boolean }) => {
      if (!isTauriWindow()) return;
      const id = selectedRef.current;
      const now = Date.now();
      const includeLibrary = options?.includeLibrary ?? false;
      const forceLibrary = options?.forceLibrary ?? false;
      const needLibrary =
        includeLibrary &&
        (forceLibrary ||
          libraryRef.current.at === 0 ||
          now - libraryRef.current.at > 5_000);
      const [eventList, snap, library] = await Promise.all([
        runtimeEvents(),
        id ? runtimeSnapshot(id) : Promise.resolve(null),
        needLibrary
          ? planApi.loadLibrary().catch(() => null)
          : Promise.resolve(null),
      ]);
      if (disposedRef.current) return;
      if (eventList) setEvents(eventList);
      setSnapshot(snap ?? null);
      if (library) {
        libraryRef.current = { at: Date.now(), plans: library };
        setPlans(library);
      }
    },
    [],
  );

  const refresh = useCallback(() => {
    void (async () => {
      if (disposedRef.current) return;
      const next = await runtimeStatus();
      if (disposedRef.current || !next) return;
      applyStatus(next);
      libraryRef.current = { at: 0, plans: libraryRef.current.plans };
      await refreshDetails({ includeLibrary: true, forceLibrary: true });
    })();
  }, [applyStatus, refreshDetails]);

  useEffect(() => {
    if (!active) return;
    disposedRef.current = false;
    let unlisten: (() => void) | undefined;
    let refreshTimer: number | undefined;
    const scheduleRefresh = () => {
      if (refreshTimer !== undefined) return;
      refreshTimer = window.setTimeout(() => {
        refreshTimer = undefined;
        void refreshDetails();
      }, 250);
    };
    void (async () => {
      const initial = await runtimeStatus();
      if (disposedRef.current || !initial) return;
      setStatus(initial);
      const firstId = initial.instances[0]?.id;
      selectedRef.current = firstId;
      setSelectedId(firstId);
      await refreshDetails({ includeLibrary: true, forceLibrary: true });
      let lastState = initial.state;
      const off = await subscribeRuntimeStatus((next) => {
        if (disposedRef.current) return;
        const previousState = lastState;
        lastState = next.state;
        applyStatus(next);
        if (shouldPollRuntime(next)) {
          scheduleRefresh();
        } else if (previousState !== next.state) {
          void refreshDetails({ includeLibrary: false });
        }
      });
      if (disposedRef.current) off();
      else unlisten = off;
    })();
    return () => {
      disposedRef.current = true;
      if (refreshTimer !== undefined) window.clearTimeout(refreshTimer);
      unlisten?.();
    };
  }, [active, applyStatus, refreshDetails]);

  const selectInstance = useCallback((id: string) => {
    selectedRef.current = id;
    setSelectedId(id);
    void (async () => {
      const snap = await runtimeSnapshot(id);
      if (!disposedRef.current) setSnapshot(snap ?? null);
    })();
  }, []);

  if (!status) return null;
  return {
    status,
    plans,
    events,
    snapshot,
    selectedId,
    selectInstance,
    serviceRunning: status.state === 'running' || status.state === 'starting',
    applyStatus,
    refresh,
  };
}
