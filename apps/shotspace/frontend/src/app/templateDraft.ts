import type {
  BooleanParseRule,
  BooleanRecognitionMethod,
  MapTemplate,
  NumberParseRule,
  RecognitionConfig,
  RecognitionItemId,
  RecognitionRoiRequest,
  RecognitionTestResult,
  Rect,
  TextParseRule,
} from './planTypes';
import type { RecognitionType } from './types';

export const recognitionItemTypes: Record<RecognitionItemId, RecognitionType> =
  {
    currentMap: 'text',
    characterPosition: 'text',
    autoGrind: 'boolean',
    autoLoot: 'boolean',
    reviveAvailable: 'boolean',
    isDead: 'boolean',
    hp: 'number',
    maxHp: 'number',
    mp: 'number',
    maxMp: 'number',
    level: 'number',
  };

/** 表单中的识别配置草稿；未选择的方法与 ROI 都保持为空。 */
export type RecognitionDraft =
  | { dataType: 'number'; roi: Rect | null; parse: NumberParseRule | null }
  | { dataType: 'text'; roi: Rect | null; parse: TextParseRule | null }
  | {
      dataType: 'boolean';
      roi: Rect | null;
      method: BooleanRecognitionMethod | null;
    };

export function numberParseFor(
  method: NumberParseRule['method'],
): NumberParseRule {
  switch (method) {
    case 'segment':
      return { method, delimiter: '/', segment: 2, stripPrefix: null };
    case 'regex':
      return {
        method,
        pattern: '([\\d,]+)',
        captureGroup: 1,
        stripThousands: true,
      };
    case 'nthNumber':
      return {
        method,
        index: 1,
        ignoreDecimals: false,
        ignoreThousands: true,
      };
    case 'wholeText':
      return {
        method,
        digitsOnly: true,
        decimals: 0,
        keepLastOnEmpty: false,
      };
  }
}

export function textParseFor(method: TextParseRule['method']): TextParseRule {
  switch (method) {
    case 'whole':
      return { method, trim: true, stripWrapper: null, maxChars: null };
    case 'regex':
      return { method, pattern: '(.+)', captureGroup: 1, trim: true };
    case 'segment':
      return { method, delimiter: '/', segment: 1, trim: true };
    case 'keyword':
      return {
        method,
        keyword: '',
        keepWholeOnHit: true,
        emptyOnMiss: true,
      };
  }
}

export function booleanParseFor(
  condition: BooleanParseRule['condition'],
): BooleanParseRule {
  switch (condition) {
    case 'contains':
      return { condition, value: '' };
    case 'equals':
      return { condition, value: '' };
    case 'regex':
      return { condition, pattern: '' };
    case 'notEmpty':
      return { condition };
  }
}

export function booleanMethodFor(
  kind: BooleanRecognitionMethod['kind'],
): BooleanRecognitionMethod {
  if (kind === 'templateMatch') {
    return {
      kind,
      templateImage: '',
      similarityThreshold: 0.85,
      colorFallback: null,
    };
  }
  return { kind, parse: booleanParseFor('notEmpty') };
}

export function defaultDraft(type: RecognitionType): RecognitionDraft {
  if (type === 'number') {
    return { dataType: 'number', roi: null, parse: null };
  }
  if (type === 'text') {
    return { dataType: 'text', roi: null, parse: null };
  }
  return { dataType: 'boolean', roi: null, method: null };
}

/** 用已保存配置初始化表单；没有配置时给同类型的空白草稿。 */
export function draftFromItem(
  itemId: RecognitionItemId,
  config?: RecognitionConfig,
): RecognitionDraft {
  if (config?.dataType === 'number') {
    return { dataType: 'number', roi: config.roi, parse: config.parse };
  }
  if (config?.dataType === 'text') {
    return { dataType: 'text', roi: config.roi, parse: config.parse };
  }
  if (config?.dataType === 'boolean') {
    return { dataType: 'boolean', roi: config.roi, method: config.method };
  }
  return defaultDraft(recognitionItemTypes[itemId]);
}

export function withDraftRoi(
  draft: RecognitionDraft,
  roi: Rect,
): RecognitionDraft {
  return { ...draft, roi };
}

/** 汇总可批量 OCR 的草稿；模板匹配与尚未圈选 ROI 的项不参与。 */
export function ocrBatchRequests(
  entries: Array<{ id: RecognitionItemId; draft: RecognitionDraft }>,
): RecognitionRoiRequest[] {
  return entries.flatMap(({ id, draft }) => {
    const roi = draft.roi;
    if (!roi || roi.width <= 0 || roi.height <= 0) return [];
    if (
      draft.dataType === 'boolean' &&
      draft.method?.kind === 'templateMatch'
    ) {
      return [];
    }
    return [{ item: id, roi }];
  });
}

/** 取指定地图模板自身保存的识别配置。 */
export function resolveTemplateConfig(
  templates: MapTemplate[] | undefined,
  templateId: string,
  itemId: RecognitionItemId,
): RecognitionConfig | undefined {
  const template = templates?.find((item) => item.id === templateId);
  if (template?.disabledItems.includes(itemId)) return undefined;
  const own = template?.recognitionItems.find((item) => item.item === itemId);
  return own?.config;
}

/** 复制来源地图模板的识别规则，生成独立模板。 */
export function snapshotTemplateRecognitionItems(
  templates: MapTemplate[],
  source: MapTemplate,
): MapTemplate['recognitionItems'] {
  void templates;
  const items = new Map<
    RecognitionItemId,
    MapTemplate['recognitionItems'][number]
  >();
  for (const item of source.recognitionItems) items.set(item.item, item);
  for (const itemId of source.disabledItems) items.delete(itemId);
  return Array.from(items.values(), (item) => structuredClone(item));
}

export type DraftConfigResult =
  { ok: true; config: RecognitionConfig } | { ok: false; error: string };

function isPositiveInteger(value: number) {
  return Number.isInteger(value) && value >= 1;
}

export function configFromDraft(draft: RecognitionDraft): DraftConfigResult {
  if (!draft.roi || draft.roi.width <= 0 || draft.roi.height <= 0) {
    return { ok: false, error: '请先在实例窗口圈选 ROI' };
  }
  if (draft.dataType === 'number') {
    const parse = draft.parse;
    if (!parse) return { ok: false, error: '请选择解析方式' };
    if (parse.method === 'segment') {
      if (!parse.delimiter) return { ok: false, error: '请填写分段的标识符' };
      if (!isPositiveInteger(parse.segment)) {
        return { ok: false, error: '分段序号需从 1 开始' };
      }
    } else if (parse.method === 'regex') {
      if (!parse.pattern) return { ok: false, error: '请填写正则表达式' };
      if (parse.captureGroup < 0) {
        return { ok: false, error: '捕获组不能为负数' };
      }
    } else if (parse.method === 'nthNumber') {
      if (!isPositiveInteger(parse.index)) {
        return { ok: false, error: '数字序号需从 1 开始' };
      }
    }
    return {
      ok: true,
      config: { dataType: 'number', roi: draft.roi, parse },
    };
  }
  if (draft.dataType === 'text') {
    const parse = draft.parse;
    if (!parse) return { ok: false, error: '请选择解析方式' };
    if (parse.method === 'regex' && !parse.pattern) {
      return { ok: false, error: '请填写正则表达式' };
    }
    if (parse.method === 'segment') {
      if (!parse.delimiter) return { ok: false, error: '请填写分段的标识符' };
      if (!isPositiveInteger(parse.segment)) {
        return { ok: false, error: '分段序号需从 1 开始' };
      }
    }
    if (parse.method === 'keyword' && !parse.keyword.trim()) {
      return { ok: false, error: '请填写关键词' };
    }
    return {
      ok: true,
      config: { dataType: 'text', roi: draft.roi, parse },
    };
  }
  const method = draft.method;
  if (!method) return { ok: false, error: '请选择识别方式' };
  if (method.kind === 'templateMatch') {
    if (!method.templateImage.trim()) {
      return { ok: false, error: '模板匹配需先上传模板图' };
    }
    if (method.similarityThreshold < 0 || method.similarityThreshold > 1) {
      return { ok: false, error: '相似度阈值需在 0 到 1 之间' };
    }
  }
  return {
    ok: true,
    config: { dataType: 'boolean', roi: draft.roi, method },
  };
}

export type DraftTestOutcome =
  { ok: true; result: RecognitionTestResult } | { ok: false; error: string };

/** 用当前草稿解析测试值；测试值为空或解析值为空都视为失败。 */
export async function evaluateDraftText(
  draft: RecognitionDraft,
  text: string,
  evaluate: (
    config: RecognitionConfig,
    text: string,
  ) => Promise<RecognitionTestResult>,
): Promise<DraftTestOutcome> {
  const built = configFromDraft(draft);
  if (!built.ok) return built;
  if (!text.trim()) return { ok: false, error: '测试值为空' };
  try {
    const result = await evaluate(built.config, text);
    if (!result.value.trim()) {
      return {
        ok: false,
        error: `未解析出有效值（原始文本：${result.rawText}）`,
      };
    }
    return { ok: true, result };
  } catch (cause) {
    return {
      ok: false,
      error: cause instanceof Error ? cause.message : String(cause),
    };
  }
}

/** 把当前表单配置写入模板；已有项只替换配置，不另外生成默认值。 */
export function templateWithConfig(
  template: MapTemplate,
  itemId: RecognitionItemId,
  config: RecognitionConfig,
): MapTemplate {
  const existing = template.recognitionItems.find(
    (item) => item.item === itemId,
  );
  if (existing) {
    return {
      ...template,
      recognitionItems: template.recognitionItems.map((item) =>
        item.item === itemId ? { ...item, config } : item,
      ),
    };
  }
  return {
    ...template,
    recognitionItems: [
      ...template.recognitionItems,
      {
        item: itemId,
        config,
        fallback: { retries: 2, onExhausted: 'unknown' },
      },
    ],
  };
}
