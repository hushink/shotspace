import { describe, expect, test } from '@rstest/core';
import {
  configFromDraft,
  defaultDraft,
  draftFromItem,
  evaluateDraftText,
  ocrBatchRequests,
  resolveTemplateConfig,
  snapshotTemplateRecognitionItems,
  templateWithConfig,
  withDraftRoi,
} from '../src/app/templateDraft';
import { makePlanFixture } from './fixtures/plans';

describe('recognition drafts', () => {
  test('a blank template does not inherit default recognition rules', () => {
    const plan = makePlanFixture();
    const blank = { ...plan.mapTemplates[0], inheritDefault: false, recognitionItems: [] };
    expect(
      resolveTemplateConfig(
        [blank, ...plan.mapTemplates.slice(1)],
        blank.id,
        'currentMap',
      ),
    ).toBeUndefined();
  });

  test('a new template copies only its own rules without sharing nested config', () => {
    const plan = makePlanFixture();
    const source = plan.mapTemplates[0];
    const defaults = plan.mapTemplates[2];
    const override = structuredClone(
      defaults.recognitionItems.find((item) => item.item === 'hp')!,
    );
    override.config.roi.x = 999;
    source.recognitionItems = [override];
    source.disabledItems = ['maxHp'];

    const copied = snapshotTemplateRecognitionItems(plan.mapTemplates, source);
    expect(copied.find((item) => item.item === 'currentMap')).toBeUndefined();
    expect(copied.find((item) => item.item === 'hp')?.config.roi.x).toBe(999);
    expect(copied.some((item) => item.item === 'maxHp')).toBe(false);
    copied.find((item) => item.item === 'hp')!.config.roi.x = 1000;
    expect(source.recognitionItems[0].config.roi.x).toBe(999);
  });
  test('leaves optional choices empty for an unconfigured item', () => {
    expect(defaultDraft('number')).toEqual({
      dataType: 'number',
      roi: null,
      parse: null,
    });
    expect(defaultDraft('text')).toEqual({
      dataType: 'text',
      roi: null,
      parse: null,
    });
    expect(defaultDraft('boolean')).toEqual({
      dataType: 'boolean',
      roi: null,
      method: null,
    });
  });

  test('requires a parse method or recognition method before saving', () => {
    const roi = { x: 10, y: 20, width: 30, height: 40 };
    expect(configFromDraft({ dataType: 'number', roi, parse: null })).toEqual({
      ok: false,
      error: '请选择解析方式',
    });
    expect(configFromDraft({ dataType: 'boolean', roi, method: null })).toEqual(
      { ok: false, error: '请选择识别方式' },
    );
  });

  test('loads the saved config into the form', () => {
    const plan = makePlanFixture();
    const saved = plan.mapTemplates[2].recognitionItems.find(
      (item) => item.item === 'hp',
    );

    expect(draftFromItem('hp', saved?.config)).toMatchObject({
      dataType: 'number',
      roi: saved?.config.roi,
      parse: { method: 'segment', segment: 1 },
    });
  });

  test('keeps the current parse edits when the ROI is recorded', () => {
    const draft = {
      dataType: 'text' as const,
      roi: null,
      parse: {
        method: 'regex' as const,
        pattern: '★(.+?)★',
        captureGroup: 1,
        trim: true,
      },
    };
    const next = withDraftRoi(draft, {
      x: 18,
      y: 812,
      width: 100,
      height: 28,
    });

    expect(next.roi).toEqual({ x: 18, y: 812, width: 100, height: 28 });
    expect(next.parse).toBe(draft.parse);
  });

  test('builds the config from the current form values, not defaults', () => {
    const draft = {
      dataType: 'boolean' as const,
      roi: { x: 10, y: 20, width: 30, height: 40 },
      method: {
        kind: 'ocr' as const,
        parse: { condition: 'contains' as const, value: '已完成' },
      },
    };

    expect(configFromDraft(draft)).toEqual({
      ok: true,
      config: {
        dataType: 'boolean',
        roi: draft.roi,
        method: draft.method,
      },
    });
  });

  test('refuses to save before an ROI is recorded', () => {
    const result = configFromDraft(defaultDraft('text'));
    expect(result).toEqual({ ok: false, error: '请先在实例窗口圈选 ROI' });
  });

  test('tests the current draft and returns the parsed value', async () => {
    const calls: unknown[] = [];
    const draft = {
      dataType: 'number' as const,
      roi: { x: 10, y: 20, width: 30, height: 40 },
      parse: {
        method: 'segment' as const,
        delimiter: '/',
        segment: 2,
        stripPrefix: null,
      },
    };

    const outcome = await evaluateDraftText(
      draft,
      '1/99',
      async (config, text) => {
        calls.push({ config, text });
        return { rawText: text, parsedText: '99', value: '99', matched: null };
      },
    );

    expect(outcome).toEqual({
      ok: true,
      result: { rawText: '1/99', parsedText: '99', value: '99', matched: null },
    });
    expect(calls).toEqual([
      {
        config: {
          dataType: 'number',
          roi: draft.roi,
          parse: draft.parse,
        },
        text: '1/99',
      },
    ]);
  });

  test('does not test an incomplete draft', async () => {
    let called = false;
    const outcome = await evaluateDraftText(
      {
        dataType: 'text',
        roi: { x: 10, y: 20, width: 30, height: 40 },
        parse: null,
      },
      '任意文字',
      async () => {
        called = true;
        return { rawText: '', parsedText: '', value: '', matched: null };
      },
    );

    expect(outcome).toEqual({ ok: false, error: '请选择解析方式' });
    expect(called).toBe(false);
  });

  test('treats an empty parsed value as a failed recognition', async () => {
    const outcome = await evaluateDraftText(
      {
        dataType: 'text',
        roi: { x: 10, y: 20, width: 30, height: 40 },
        parse: {
          method: 'keyword',
          keyword: '王座',
          keepWholeOnHit: true,
          emptyOnMiss: true,
        },
      },
      '比奇省',
      async (_config, text) => ({
        rawText: text,
        parsedText: '',
        value: '',
        matched: null,
      }),
    );

    expect(outcome).toEqual({
      ok: false,
      error: '未解析出有效值（原始文本：比奇省）',
    });
  });

  test('reports a recognition error', async () => {
    const outcome = await evaluateDraftText(
      {
        dataType: 'text',
        roi: { x: 10, y: 20, width: 30, height: 40 },
        parse: {
          method: 'whole',
          trim: true,
          stripWrapper: null,
          maxChars: null,
        },
      },
      '任意文字',
      async () => {
        throw new Error('未找到匹配窗口');
      },
    );

    expect(outcome).toEqual({ ok: false, error: '未找到匹配窗口' });
  });

  test('resolves an item config only through the selected template', () => {
    const plan = makePlanFixture();
    const defaultTemplate = plan.mapTemplates.find(
      (template) => template.isDefault,
    );
    const nonDefault = plan.mapTemplates[0];

    expect(
      resolveTemplateConfig(
        plan.mapTemplates,
        defaultTemplate?.id ?? '',
        'currentMap',
      ),
    ).toMatchObject({
      dataType: 'text',
    });
    expect(
      resolveTemplateConfig(plan.mapTemplates, nonDefault.id, 'currentMap'),
    ).toMatchObject({ dataType: 'text' });
    expect(
      resolveTemplateConfig(plan.mapTemplates, nonDefault.id, 'isDead'),
    ).toBeUndefined();
  });

  test('writes the edited config into an existing template item', () => {
    const plan = makePlanFixture();
    const template = plan.mapTemplates[2];
    const config = {
      dataType: 'number' as const,
      roi: { x: 40, y: 820, width: 120, height: 30 },
      parse: {
        method: 'regex' as const,
        pattern: '(\\d+)',
        captureGroup: 1,
        stripThousands: false,
      },
    };

    const next = templateWithConfig(template, 'hp', config);
    expect(
      next.recognitionItems.find((item) => item.item === 'hp')?.config,
    ).toEqual(config);
    expect(
      next.recognitionItems.find((item) => item.item === 'maxHp')?.config,
    ).toEqual(
      template.recognitionItems.find((item) => item.item === 'maxHp')?.config,
    );
  });

  test('adds a missing item with the edited config and default fallback', () => {
    const plan = makePlanFixture();
    const config = {
      dataType: 'text' as const,
      roi: { x: 40, y: 820, width: 120, height: 30 },
      parse: {
        method: 'whole' as const,
        trim: true,
        stripWrapper: null,
        maxChars: null,
      },
    };

    const next = templateWithConfig(
      plan.mapTemplates[0],
      'characterPosition',
      config,
    );
    expect(next.recognitionItems).toContainEqual({
      item: 'characterPosition',
      config,
      fallback: { retries: 2, onExhausted: 'unknown' },
    });
  });

  test('batches OCR drafts and skips template matching or missing ROIs', () => {
    const roi = { x: 1, y: 2, width: 3, height: 4 };
    const requests = ocrBatchRequests([
      {
        id: 'hp',
        draft: {
          dataType: 'number',
          roi,
          parse: {
            method: 'segment',
            delimiter: '/',
            segment: 1,
            stripPrefix: null,
          },
        },
      },
      {
        id: 'currentMap',
        draft: { dataType: 'text', roi: null, parse: null },
      },
      {
        id: 'autoGrind',
        draft: {
          dataType: 'boolean',
          roi,
          method: {
            kind: 'templateMatch',
            templateImage: 'auto_on.png',
            similarityThreshold: 0.85,
            colorFallback: null,
          },
        },
      },
      {
        id: 'autoLoot',
        draft: {
          dataType: 'boolean',
          roi,
          method: {
            kind: 'ocr',
            parse: { condition: 'notEmpty' },
          },
        },
      },
    ]);

    expect(requests).toEqual([
      { item: 'hp', roi },
      { item: 'autoLoot', roi },
    ]);
  });
});
