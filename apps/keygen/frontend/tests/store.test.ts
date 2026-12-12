import { describe, expect, test } from '@rstest/core';
import { initialState } from '../src/app/appState';
import { initialCustomers, initialKeys } from '../src/app/mockData';
import {
  customersToCsv,
  keysToCsv,
  parseStoreSnapshot,
} from '../src/app/storeTransfer';

describe('store transfer', () => {
  test('exports keys with resolved customer names', () => {
    const csv = keysToCsv(initialKeys.slice(0, 1), initialCustomers);
    const lines = csv.trim().split('\n');

    expect(lines[0]).toContain('密钥');
    expect(lines[1]).toContain('LA4F-9C2D-7E1B-30AA');
    expect(lines[1]).toContain('老张');
  });

  test('escapes CSV values containing commas and quotes', () => {
    const customer = {
      ...initialCustomers[0],
      name: '老,张"先生"',
    };
    const csv = customersToCsv([customer]);

    expect(csv).toContain('"老,张""先生"""');
  });

  test('parses exported envelopes and direct snapshots', () => {
    const snapshot = {
      customers: initialCustomers.slice(0, 1),
      keys: initialKeys.slice(0, 1),
      stats: initialState.stats,
    };

    const envelope = JSON.stringify({
      schemaVersion: 1,
      exportedAt: '2026-12-07 12:00',
      snapshot,
    });
    expect(parseStoreSnapshot(envelope).keys).toHaveLength(1);
    expect(parseStoreSnapshot(JSON.stringify(snapshot)).customers).toHaveLength(
      1,
    );
  });

  test('rejects malformed stores', () => {
    expect(() => parseStoreSnapshot('{}')).toThrow();
    expect(() =>
      parseStoreSnapshot(JSON.stringify({ customers: [], keys: [{}] })),
    ).toThrow();
  });
});
