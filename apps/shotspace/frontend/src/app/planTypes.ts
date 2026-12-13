export type PlanId = string;
export type RouteId = string;
export type StageId = string;
export type StepId = string;
export type TemplateId = string;
export type RuleGroupId = string;
export type PurchaseItemId = string;

export type MatchField =
  | 'processName'
  | 'windowTitle'
  | 'processPath'
  | 'appName'
  | 'windowClass'
  | 'windowHandle'
  | 'windowSize';

export type MatchOperator = 'prefix' | 'contains' | 'regex';

export interface MatchCondition {
  field: MatchField;
  operator: MatchOperator;
  value: string;
}

export type RuleLogic = 'and' | 'or';

export interface RuleGroup {
  id: RuleGroupId;
  name: string;
  logic?: RuleLogic;
  conditions: MatchCondition[];
}

export interface SecondaryCheck {
  minWidth: number;
  minHeight: number;
  requireVisible: boolean;
  requireNotMinimized: boolean;
  requireProcessResponsive: boolean;
  titleExcludes: string[];
}

export interface MatchRules {
  groups: RuleGroup[];
  secondaryCheck: SecondaryCheck;
}

export interface WindowBinding {
  matchRules: MatchRules;
  excludedWindowFingerprints: string[];
  scanIntervalSeconds: number;
  gameRoot?: string | null;
}

export interface WindowCandidate {
  fingerprint: string;
  processName: string;
  processPath: string;
  appName: string;
  title: string;
  className: string;
  handle: string;
  width: number;
  height: number;
  minimized: boolean;
  matchedGroup: string;
}

export interface WindowScanResult {
  scanned: number;
  matched: WindowCandidate[];
  elapsedMs: number;
}

export interface WindowTarget {
  handle: string;
  x: number;
  y: number;
  width: number;
  height: number;
  title: string;
  processName: string;
}

export interface PlayerAnchorResult {
  x: number;
  y: number;
  ocrText: string;
}

export interface StepCoordinateResult {
  x: number;
  y: number;
  playerX: number;
  playerY: number;
  ocrText: string;
}

export interface RecognitionTestResult {
  rawText: string;
  parsedText: string;
  value: string;
  matched: boolean | null;
}

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface NumberRange {
  min: number;
  max: number;
}

export type ExhaustedFallback = 'unknown' | 'useLastValid';

export interface FailureFallback {
  retries: number;
  onExhausted: ExhaustedFallback;
}

export type NumberParseRule =
  | {
      method: 'segment';
      delimiter: string;
      segment: number;
      stripPrefix?: string | null;
    }
  | {
      method: 'regex';
      pattern: string;
      captureGroup: number;
      stripThousands: boolean;
    }
  | {
      method: 'nthNumber';
      index: number;
      ignoreDecimals: boolean;
      ignoreThousands: boolean;
    }
  | {
      method: 'wholeText';
      digitsOnly: boolean;
      decimals: number;
      keepLastOnEmpty: boolean;
    };

export type TextParseRule =
  | {
      method: 'whole';
      trim: boolean;
      stripWrapper?: string | null;
      maxChars?: number | null;
    }
  | {
      method: 'regex';
      pattern: string;
      captureGroup: number;
      trim: boolean;
    }
  | {
      method: 'segment';
      delimiter: string;
      segment: number;
      trim: boolean;
    }
  | {
      method: 'keyword';
      keyword: string;
      keepWholeOnHit: boolean;
      emptyOnMiss: boolean;
    };

export type BooleanParseRule =
  | { condition: 'contains'; value: string }
  | { condition: 'equals'; value: string }
  | { condition: 'regex'; pattern: string }
  | { condition: 'notEmpty' };

export interface TemplateMatch {
  templateImage: string;
  similarityThreshold: number;
  colorFallback?: {
    targetColor: string;
    tolerance: number;
    minPixelRatio: number;
  } | null;
}

export interface TemplateImageInfo {
  name: string;
  bytes: number[];
}

export interface TemplateMatchTestResult {
  matched: boolean;
  similarity: number;
  colorRatio?: number | null;
  matchedBy: 'similarity' | 'color' | 'none';
}

export type BooleanRecognitionMethod =
  | { kind: 'ocr'; parse: BooleanParseRule }
  | ({ kind: 'templateMatch' } & TemplateMatch);

export type RecognitionConfig =
  | ({ dataType: 'number'; roi: Rect } & {
      parse: NumberParseRule;
    })
  | ({ dataType: 'text'; roi: Rect } & {
      parse: TextParseRule;
    })
  | ({ dataType: 'boolean'; roi: Rect } & {
      method: BooleanRecognitionMethod;
    });

export type RecognitionItemId =
  | 'currentMap'
  | 'characterPosition'
  | 'autoGrind'
  | 'autoLoot'
  | 'hp'
  | 'maxHp'
  | 'mp'
  | 'maxMp'
  | 'level'
  | 'lifesteal'
  | 'monsterDamage'
  | 'dropRate'
  | 'spiritMultiplier'
  | 'reviveAvailable'
  | 'isDead'
  | 'networkSpeed';

export interface RecognitionItemConfig {
  item: RecognitionItemId;
  config: RecognitionConfig;
  fallback: FailureFallback;
}

export interface MapTemplate {
  id: TemplateId;
  name: string;
  isDefault: boolean;
  recognitionItems: RecognitionItemConfig[];
  disabledItems: RecognitionItemId[];
}

export type TimeOfDay = { hour: number; minute: number };

export interface TimeWindow {
  start: TimeOfDay;
  end: TimeOfDay;
}

export type RouteRotationMode = 'sequential' | 'random' | 'ai';

export interface RotationStrategy {
  mode: RouteRotationMode;
  loopForever: boolean;
  retries: number;
  allowSlotOverride: boolean;
}

export type StageKind =
  | 'transfer'
  | 'grind'
  | 'purchase'
  | 'loot'
  | 'return'
  | 'other';

export type MouseButton = 'left' | 'right' | 'middle';

export type InputEvent =
  | { kind: 'key'; key: string; pressed: boolean }
  | { kind: 'mouseButton'; button: MouseButton; pressed: boolean }
  | { kind: 'delay'; milliseconds: number };

export interface Point {
  x: number;
  y: number;
}

export interface Step {
  id: StepId;
  name: string;
  coordinate?: Point | null;
  input?: InputEvent[] | null;
}

export interface Stage {
  id: StageId;
  name: string;
  kind: StageKind;
  mapName: string;
  templateId?: TemplateId | null;
  steps: Step[];
}

export interface Route {
  id: RouteId;
  name: string;
  enabled: boolean;
  timeWindow?: TimeWindow | null;
  stages: Stage[];
}

export interface RoutePlan {
  rotation: RotationStrategy;
  routes: Route[];
}

export type PurchaseRule = 'systemLinked' | 'manual';

export interface PurchaseItem {
  id: PurchaseItemId;
  name: string;
  rule: PurchaseRule;
  triggerBelow: number;
  target: number;
  enabled: boolean;
}

export interface PurchaseItems {
  autoPurchase: boolean;
  refreshIntervalSeconds: number;
  restockThreshold: number;
  items: PurchaseItem[];
}

export interface ValueRange {
  min: number;
  max: number;
}

export interface ReturnItemNames {
  returnStone: string;
  randomTeleportStone: string;
  redNameCleaner: string;
}

export interface ReturnTrigger {
  noMonsterSeconds: number;
  stayLimitMinutes: number;
  autoReturnOnStageFailure: boolean;
}

export interface ReturnAndItems {
  itemNames: ReturnItemNames;
  trigger: ReturnTrigger;
}

export interface RedNameHandling {
  detectAndClean: boolean;
  waitAfterUseSeconds: number;
}

export interface RunCycle {
  runMinutes: number;
  restMinutes: number;
}

export interface DistanceAndWait {
  npcApproach: ValueRange;
  returnWait: ValueRange;
  transferWait: ValueRange;
}

export interface LoggingAndAlerts {
  detailedOnError: boolean;
  resumeAfterReconnect: boolean;
  notifyOnRestockFailure: boolean;
  retentionDays: number;
}

export interface OtherSettings {
  returnAndItems: ReturnAndItems;
  redName: RedNameHandling;
  runCycle: RunCycle;
  distanceAndWait: DistanceAndWait;
  loggingAndAlerts: LoggingAndAlerts;
}

export interface Plan {
  id: PlanId;
  name: string;
  enabled: boolean;
  createdAt: number;
  updatedAt: number;
  windowBinding: WindowBinding;
  mapTemplates: MapTemplate[];
  routePlan: RoutePlan;
  purchaseItems: PurchaseItems;
  otherSettings: OtherSettings;
}

export interface PlanLibrary {
  plans: Plan[];
}
