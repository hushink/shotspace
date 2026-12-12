import { describe, expect, test } from '@rstest/core';
import { appReducer, initialState } from '../src/app/appState';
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
