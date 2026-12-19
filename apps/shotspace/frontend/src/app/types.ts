import type { RecognitionConfig } from './planTypes';

export type View = 'workbench' | 'plans' | 'templates' | 'authorization';

export type PlanSection = 'binding' | 'rules' | 'routes';

export type WorkbenchMode = 'live' | 'unbound' | 'settled' | 'random' | 'ai';

export type LicenseMode = 'lock' | 'grace' | 'change' | 'manage';

export type Scenario =
  | 'app'
  | 'licenseLock'
  | 'licenseGrace'
  | 'licenseChange'
  | 'workbenchLive'
  | 'workbenchUnbound'
  | 'workbenchSettled'
  | 'workbenchRandom'
  | 'workbenchAi'
  | 'planBinding'
  | 'planRules'
  | 'planRoutes'
  | 'planTemplates'
  | 'update'
  | 'feedback'
  | 'brand';

export type InstanceStatus = 'running' | 'waiting' | 'abnormal';

export type StepStatus = 'done' | 'active' | 'pending';

export type StagePanelStatus = 'done' | 'active' | 'pending';

export interface StageTabSummary {
  id: string;
  index: string;
  name: string;
  stepCount: number;
  status: StagePanelStatus;
}

export interface StageSummaryRow {
  id: string;
  index: string;
  name: string;
  steps: string;
  duration: string;
  done: boolean;
}

export interface StagePanelSummary {
  title: string;
  meta: string;
  rows: StageSummaryRow[];
}

export interface InstanceSummary {
  id: string;
  name: string;
  mapName?: string;
  account: string;
  status: InstanceStatus;
  server: string;
  route: string;
  stage: string;
  mode: string;
}

export interface RouteSummary {
  id: string;
  name: string;
  progress: string;
  disabled?: boolean;
}

export interface StepRow {
  index: string;
  kind: string;
  name: string;
  target: string;
  duration: string;
  status: StepStatus;
}

export interface HudRow {
  label: string;
  value: string;
}

export interface EventRow {
  time: string;
  text: string;
}

export interface PlanSummary {
  id: string;
  name: string;
  instances: number;
  enabled: boolean;
}

export interface PlanDetail extends PlanSummary {
  ordinal: number;
  routes: number;
  updatedAt: string;
}

export interface MatchConditionRow {
  field: string;
  operator: string;
  value: string;
  hits: string;
}

export interface MatchGroupRow {
  id: string;
  name: string;
  logic: 'AND' | 'OR';
  description: string;
  hits: string;
  conditions: MatchConditionRow[];
}

export interface RouteStageRow {
  id: string;
  kind: string;
  name: string;
  steps: number;
  map: string;
}

export interface RouteRow {
  id: string;
  name: string;
  enabled: boolean;
  time: string;
  stages: RouteStageRow[];
}

export interface TemplateRow {
  id: string;
  name: string;
  isDefault: boolean;
  overrideCount: number;
  inheritedCount: number;
  ready: string;
}

export type RecognitionType = 'number' | 'text' | 'boolean';

export interface RecognitionItemRow {
  id: string;
  label: string;
  type: RecognitionType;
  required: boolean;
  source: string;
  method: string;
  parse: string;
  roi: string;
  status: string;
  config?: RecognitionConfig;
}

export type ToastTone = 'jade' | 'red' | 'amber' | 'blue';

export interface ToastExample {
  message: string;
  description: string;
  action?: string;
  tone: ToastTone;
}

export interface StatusExample {
  name: string;
  trigger: string;
  feedback: string;
  tone: 'jade' | 'amber' | 'red' | 'faint';
}
