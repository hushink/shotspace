import { describe, expect, test } from '@rstest/core';
import {
  configFromDraft,
  defaultDraft,
  draftFromItem,
  templateWithConfig,
  withDraftRoi,
} from '../src/app/templateDraft';
import { makePlanFixture } from './fixtures/plans';

describe('recognition drafts', () => {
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
});
