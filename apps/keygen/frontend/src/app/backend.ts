import type { Customer, LicenseKey, StoreSnapshot } from './types';

export function isDesktop(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

async function call<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<T>(command, args);
}

export interface IssueLicensePayload {
  customerId: string;
  plan: string;
  start: string;
  days: number;
  windows: number;
  machine: string;
  note: string;
}

export interface IssueLicenseResult {
  snapshot: StoreSnapshot;
  key: LicenseKey;
}

export async function loadStore(): Promise<StoreSnapshot | null> {
  if (!isDesktop()) return null;
  return call<StoreSnapshot>('load_store');
}

export async function saveStore(store: {
  customers: Customer[];
  keys: LicenseKey[];
}): Promise<StoreSnapshot | null> {
  if (!isDesktop()) return null;
  return call<StoreSnapshot>('save_store', { input: store });
}

export async function issueLicense(
  input: IssueLicensePayload,
): Promise<IssueLicenseResult | null> {
  if (!isDesktop()) return null;
  return call<IssueLicenseResult>('issue_license', { input });
}

export async function importStore(
  payload: string,
): Promise<StoreSnapshot | null> {
  if (!isDesktop()) return null;
  return call<StoreSnapshot>('import_store', { payload });
}

export async function exportStore(): Promise<string | null> {
  if (!isDesktop()) return null;
  return call<string>('export_store');
}

export async function verifyLicense(
  serial: string,
  machineId: string,
): Promise<boolean> {
  if (!isDesktop()) return false;
  try {
    await call<unknown>('verify_license', { serial, machineId });
    return true;
  } catch {
    return false;
  }
}
