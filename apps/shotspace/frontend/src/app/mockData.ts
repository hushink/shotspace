import type {
  EventRow,
  HudRow,
  InstanceSummary,
  PlanSummary,
  RouteSummary,
  StagePanelSummary,
  StageTabSummary,
  StepRow,
} from './types';

export const MACHINE_CODE = '4F2A-91C7-BD30-8E55';

export const instances: InstanceSummary[] = [
  {
    id: '01',
    name: '地狱杀神',
    account: '谁家小猪',
    status: 'running',
    server: '0729-0730',
    route: '路线 01 白天刷图',
    stage: '环节 2 · 06/12',
    mode: '顺序',
  },
  {
    id: '02',
    name: '雷霆二区',
    account: '云中鹤',
    status: 'running',
    server: '0730',
    route: '路线 01 白天刷图',
    stage: '环节 1 · 01/06',
    mode: '随机',
  },
  {
    id: '03',
    name: '比奇一区',
    account: '老王',
    status: 'running',
    server: '0729',
    route: '路线 03 打宝专线',
    stage: '环节 3 · 03/05',
    mode: '顺序',
  },
  {
    id: '04',
    name: '苍月二区',
    account: '阿强',
    status: 'waiting',
    server: '0731',
    route: '路线 01 · 待轮转',
    stage: '— · 00/04',
    mode: '顺序',
  },
  {
    id: '05',
    name: '雷霆二区',
    account: '小雨',
    status: 'abnormal',
    server: '0730',
    route: '路线 02 · 已中断',
    stage: '环节 2 · 04/12',
    mode: '顺序',
  },
];

export const routes: RouteSummary[] = [
  { id: '01', name: '白天刷图', progress: '2 / 4' },
  { id: '02', name: '回城补给', progress: '0 / 2' },
  { id: '03', name: '打宝专线', progress: '0 / 3' },
  { id: '04', name: '夜间挂机', progress: '关闭', disabled: true },
];

export const stepStages: StageTabSummary[] = [
  {
    id: 'stage-1',
    index: '01',
    name: '传送至中转地图',
    stepCount: 6,
    status: 'done',
  },
  {
    id: 'stage-2',
    index: '02',
    name: '地图循环打怪',
    stepCount: 12,
    status: 'active',
  },
  {
    id: 'stage-3',
    index: '03',
    name: '回城补给',
    stepCount: 5,
    status: 'pending',
  },
  {
    id: 'stage-4',
    index: '04',
    name: '收尾结算',
    stepCount: 3,
    status: 'pending',
  },
];

export const settledStages: StageTabSummary[] = stepStages.map((stage) => ({
  ...stage,
  status: 'done',
}));

export const settledSteps: StepRow[] = [
  {
    index: '01',
    kind: 'SETTLE',
    name: '汇总本轮收益',
    target: '36 件 · 金币 1.2 万',
    duration: '0.8s',
    status: 'done',
  },
  {
    index: '02',
    kind: 'LOG',
    name: '写入本轮日志',
    target: '第 03 轮记录',
    duration: '0.5s',
    status: 'done',
  },
  {
    index: '03',
    kind: 'NEXT',
    name: '计算下一路线',
    target: '路线 02 · 00:42 后',
    duration: '0.3s',
    status: 'done',
  },
];

export const settledStageSummaries: StagePanelSummary = {
  title: '本轮环节执行',
  meta: '4 / 4 完成 · 用时 12:06',
  rows: [
    {
      id: 'stage-1',
      index: '01',
      name: '传送至中转地图',
      steps: '6 / 6 步',
      duration: '01:12',
      done: true,
    },
    {
      id: 'stage-2',
      index: '02',
      name: '地图循环打怪',
      steps: '12 / 12 步',
      duration: '08:34',
      done: true,
    },
    {
      id: 'stage-3',
      index: '03',
      name: '回城补给',
      steps: '5 / 5 步',
      duration: '02:12',
      done: true,
    },
    {
      id: 'stage-4',
      index: '04',
      name: '收尾结算',
      steps: '3 / 3 步',
      duration: '00:08',
      done: true,
    },
  ],
};

export const steps: StepRow[] = [
  {
    index: '01',
    kind: 'TP',
    name: '传送 · 盟重省',
    target: '★大陆直通车★',
    duration: '2.1s',
    status: 'done',
  },
  {
    index: '02',
    kind: 'WAIT',
    name: '等待地图加载',
    target: '混沌世界',
    duration: '1.4s',
    status: 'done',
  },
  {
    index: '03',
    kind: '传送',
    name: '与传送员对话',
    target: 'N3 传送员',
    duration: '3.0s',
    status: 'done',
  },
  {
    index: '04',
    kind: 'MAP',
    name: '选择目标地图',
    target: '★元素王座★',
    duration: '1.8s',
    status: 'done',
  },
  {
    index: '05',
    kind: 'ENTER',
    name: '进入 ★元素王座★',
    target: '32:31 · 4大陆图1',
    duration: '0.9s',
    status: 'done',
  },
  {
    index: '06',
    kind: 'SCAN',
    name: '检测当前地图',
    target: '★元素王座★',
    duration: '0.6s',
    status: 'active',
  },
  {
    index: '07',
    kind: 'LOOT',
    name: '自动拾取 18 件',
    target: '地面掉落',
    duration: '—',
    status: 'pending',
  },
  {
    index: '08',
    kind: 'BAG',
    name: '清理背包',
    target: '剩余 3 格',
    duration: '—',
    status: 'pending',
  },
  {
    index: '09',
    kind: 'TOWN',
    name: '回城补给',
    target: '+3 回城石',
    duration: '—',
    status: 'pending',
  },
  {
    index: '10',
    kind: 'SETTLE',
    name: '本轮结算',
    target: '写入本轮日志',
    duration: '—',
    status: 'pending',
  },
];

export const hudRows: HudRow[] = [
  { label: 'HP', value: '21139406 / 21139406' },
  { label: 'MP', value: '2809990 / 2809990' },
  { label: '等级', value: '128' },
  { label: '复活状态', value: '可用' },
];

export const currentMap = '盟重省 · 136:166';

export const events: EventRow[] = [
  { time: '21:02:31', text: 'round 02  settle  10/12 步' },
  { time: '21:02:58', text: 'refill 随机传送石  +3' },
  { time: '21:03:22', text: 'bag  背包剩余 3 格' },
  { time: '21:03:41', text: 'loot  拾取 18 件' },
  { time: '21:03:58', text: 'step 02 对话传送员  ok' },
  { time: '21:04:18', text: 'refill 回城石  +3' },
  { time: '21:04:24', text: 'settle  12/12 步 · 用时 3m12s' },
  { time: '21:04:26', text: 'round 03  start' },
  { time: '21:04:29', text: 'step 02 对话传送员  ok' },
  { time: '21:04:31', text: 'step 03 切换 4大陆  ok' },
];

export const plans: PlanSummary[] = [
  { id: '01', name: '主号日常', instances: 3, enabled: true },
  { id: '02', name: '夜间挂机', instances: 1, enabled: true },
  { id: '03', name: '打宝专线', instances: 1, enabled: true },
];

export const sideSummary =
  '5 个实例 · 方案 01 · 3 条路线 · 3 运行中 · 1 待运行 · 1 异常 · 心跳 1.2 s';
