import type { Customer, LicenseKey, StoreSnapshot, StoreStats } from './types';

function escapeCsv(value: unknown): string {
  const text = String(value ?? '');
  if (/[",\n\r]/.test(text)) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

function csvRow(values: unknown[]): string {
  return values.map(escapeCsv).join(',');
}

export function keysToCsv(keys: LicenseKey[], customers: Customer[]): string {
  const customerNames = new Map(
    customers.map((customer) => [customer.id, customer.name]),
  );
  const rows = [
    [
      '密钥',
      '套餐',
      '天数',
      '窗口',
      '绑定机器码',
      '客户',
      '售出时间',
      '到期',
      '状态',
      '备注',
    ],
    ...keys.map((key) => [
      key.serial,
      key.plan,
      key.days,
      key.windows,
      key.machine || '—',
      customerNames.get(key.customerId) ?? '—',
      key.soldAt,
      key.expires,
      key.status,
      key.note,
    ]),
  ];
  return rows.map(csvRow).join('\n');
}

export function customersToCsv(customers: Customer[]): string {
  const rows = [
    [
      '客户编号',
      '客户名',
      '联系方式',
      '备用联系方式',
      '性别',
      '年龄',
      '游戏账号',
      '区服',
      '角色名',
      '地区',
      '已购密钥',
      '在售中',
      '状态',
      '首次购买',
      '最近售出',
      '备注',
    ],
    ...customers.map((customer) => [
      customer.code,
      customer.name,
      `${customer.contactType} ${customer.contact}`,
      customer.backup,
      customer.gender,
      customer.age,
      customer.gameAccount,
      customer.server,
      customer.role,
      customer.region,
      customer.purchasedCount,
      customer.activeCount,
      customer.status,
      customer.firstPurchase,
      customer.lastSold,
      customer.note,
    ]),
  ];
  return rows.map(csvRow).join('\n');
}

function asRecord(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) {
    throw new Error('密钥库格式无效');
  }
  return value as Record<string, unknown>;
}

function requiredString(row: Record<string, unknown>, key: string): string {
  const value = row[key];
  if (typeof value !== 'string' || value.length === 0) {
    throw new Error(`密钥库字段无效：${key}`);
  }
  return value;
}

function optionalString(row: Record<string, unknown>, key: string): string {
  const value = row[key];
  return typeof value === 'string' ? value : '';
}

function optionalNumber(row: Record<string, unknown>, key: string): number {
  const value = row[key];
  return typeof value === 'number' && Number.isFinite(value) ? value : 0;
}

function computeStats(customers: Customer[], keys: LicenseKey[]): StoreStats {
  return {
    totalKeys: keys.length,
    activeKeys: keys.filter((key) => key.status !== '已过期').length,
    expiringKeys: keys.filter((key) => key.status === '即将到期').length,
    expiredKeys: keys.filter((key) => key.status === '已过期').length,
    totalCustomers: customers.length,
    newCustomers: 0,
    repeatCustomers: customers.filter(
      (customer) => customer.purchasedCount >= 2,
    ).length,
    expiringCustomers: customers.filter(
      (customer) => customer.status === '即将到期',
    ).length,
  };
}

export function parseStoreSnapshot(text: string): StoreSnapshot {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new Error('密钥库 JSON 无法解析');
  }

  const envelope = asRecord(parsed);
  const rawSnapshot =
    'snapshot' in envelope ? asRecord(envelope.snapshot) : envelope;
  if (
    !Array.isArray(rawSnapshot.customers) ||
    !Array.isArray(rawSnapshot.keys)
  ) {
    throw new Error('密钥库缺少客户或密钥列表');
  }

  const customers = rawSnapshot.customers.map((item) => {
    const row = asRecord(item);
    return {
      id: requiredString(row, 'id'),
      code: optionalString(row, 'code'),
      name: requiredString(row, 'name'),
      contactType: optionalString(row, 'contactType') || '微信',
      contact: optionalString(row, 'contact'),
      backup: optionalString(row, 'backup'),
      gender: optionalString(row, 'gender') || '保密',
      age: optionalString(row, 'age'),
      region: optionalString(row, 'region'),
      gameAccount: optionalString(row, 'gameAccount'),
      server: optionalString(row, 'server'),
      role: optionalString(row, 'role'),
      note: optionalString(row, 'note'),
      tags: Array.isArray(row.tags)
        ? row.tags.filter((tag): tag is string => typeof tag === 'string')
        : [],
      firstPurchase: optionalString(row, 'firstPurchase'),
      lastSold: optionalString(row, 'lastSold'),
      purchasedCount: optionalNumber(row, 'purchasedCount'),
      activeCount: optionalNumber(row, 'activeCount'),
      status:
        typeof row.status === 'string'
          ? (row.status as Customer['status'])
          : '未购',
    };
  }) as Customer[];

  const keys = rawSnapshot.keys.map((item) => {
    const row = asRecord(item);
    return {
      id: requiredString(row, 'id'),
      serial: requiredString(row, 'serial'),
      plan: optionalString(row, 'plan'),
      days: optionalNumber(row, 'days'),
      windows: optionalNumber(row, 'windows'),
      machine: optionalString(row, 'machine'),
      customerId: requiredString(row, 'customerId'),
      soldAt: optionalString(row, 'soldAt'),
      expires: optionalString(row, 'expires'),
      status:
        typeof row.status === 'string'
          ? (row.status as LicenseKey['status'])
          : '已过期',
      note: optionalString(row, 'note'),
    };
  }) as LicenseKey[];

  const statsValue = rawSnapshot.stats;
  const stats =
    statsValue && typeof statsValue === 'object'
      ? (statsValue as StoreStats)
      : computeStats(customers, keys);

  return { customers, keys, stats };
}

export function serializeStoreSnapshot(snapshot: StoreSnapshot): string {
  return JSON.stringify(
    {
      schemaVersion: 1,
      exportedAt: new Date().toISOString(),
      snapshot,
    },
    null,
    2,
  );
}

export function downloadText(
  filename: string,
  content: string,
  mime = 'text/plain;charset=utf-8',
): boolean {
  if (
    typeof document === 'undefined' ||
    typeof URL === 'undefined' ||
    typeof URL.createObjectURL !== 'function'
  ) {
    return false;
  }
  const blob = new Blob([`﻿${content}`], { type: mime });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = filename;
  anchor.style.display = 'none';
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  return true;
}

export function storeFilename(extension: string): string {
  return `legend-keygen-${new Date().toISOString().slice(0, 10)}.${extension}`;
}
