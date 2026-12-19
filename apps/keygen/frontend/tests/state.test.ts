import { describe, expect, test } from '@rstest/core';
import {
  appReducer,
  initialState,
  keyMatchesSearch,
  sortKeys,
} from '../src/app/appState';
import { initialCustomers, initialKeys } from '../src/app/mockData';

describe('store hydration', () => {
  test('replaces the store and moves stale selections to valid rows', () => {
    const snapshot = {
      customers: [initialCustomers[1]],
      keys: [initialKeys[1]],
      stats: {
        ...initialState.stats,
        totalKeys: 1,
        activeKeys: 1,
        expiringKeys: 0,
        expiredKeys: 0,
        totalCustomers: 1,
      },
    };

    const state = appReducer(initialState, {
      type: 'HYDRATE',
      snapshot,
    });

    expect(state.customers).toHaveLength(1);
    expect(state.selectedCustomerId).toBe('c2');
    expect(state.keys).toHaveLength(1);
    expect(state.selectedKeyId).toBe(initialKeys[1].id);
    expect(state.lastGenerated).toBeNull();
  });

  test('keeps an explicitly issued serial after hydration', () => {
    const snapshot = {
      customers: [initialCustomers[0]],
      keys: [initialKeys[0]],
      stats: initialState.stats,
    };

    const state = appReducer(initialState, {
      type: 'HYDRATE',
      snapshot,
      lastGenerated: {
        serial: initialKeys[0].serial,
        customerId: initialKeys[0].customerId,
      },
    });

    expect(state.lastGenerated).toEqual({
      serial: initialKeys[0].serial,
      customerId: initialKeys[0].customerId,
    });
  });
});

describe('license lookup and ordering', () => {
  test('finds a device code with or without separators and case', () => {
    const key = {
      ...initialKeys[0],
      machine: 'SS-A1B2-C3D4-E5F6-7788-99AA-BBCC-DDEE-FF00',
    };
    expect(keyMatchesSearch(key, '测试客户', 'ss-a1b2-c3d4')).toBe(true);
    expect(keyMatchesSearch(key, '测试客户', 'a1b2c3d4e5f6')).toBe(true);
    expect(keyMatchesSearch(key, '测试客户', 'not-this-device')).toBe(false);
  });

  test('orders by issue time and expiry time in both directions', () => {
    const older = {
      ...initialKeys[0],
      id: 'older',
      soldAt: '2026-01-01 09:00',
      expires: '2027-01-01',
    };
    const newer = {
      ...initialKeys[1],
      id: 'newer',
      soldAt: '2026-12-01 09:00',
      expires: '2026-12-31',
    };
    expect(sortKeys([older, newer], 'sold-new').map((key) => key.id)).toEqual([
      'newer',
      'older',
    ]);
    const sameMinute = {
      ...older,
      id: 'same-minute',
      soldAt: '2026-12-01 09:00:00.001',
    };
    const laterInMinute = {
      ...older,
      id: 'later-in-minute',
      soldAt: '2026-12-01 09:00:00.002',
    };
    expect(
      sortKeys([sameMinute, laterInMinute], 'sold-new').map((key) => key.id),
    ).toEqual(['later-in-minute', 'same-minute']);
    expect(sortKeys([older, newer], 'sold-old').map((key) => key.id)).toEqual([
      'older',
      'newer',
    ]);
    expect(
      sortKeys([older, newer], 'expires-old').map((key) => key.id),
    ).toEqual(['newer', 'older']);
    expect(
      sortKeys([older, newer], 'expires-new').map((key) => key.id),
    ).toEqual(['older', 'newer']);
  });
});
