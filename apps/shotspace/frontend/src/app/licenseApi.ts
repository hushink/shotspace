import { isTauriWindow } from './windowControls';

export interface LicenseStatus {
  mode: 'locked' | 'grace' | 'active';
  plan: 'trial' | 'basic' | 'pro' | 'superadmin' | null;
  windows: number;
  expiresOn: string | null;
  expiresAt?: string | null;
  daysLeft: number;
  machineCode: string | null;
}

export async function readLicenseStatus(): Promise<LicenseStatus> {
  if (!isTauriWindow()) {
    return {
      mode: 'locked',
      plan: null,
      windows: 0,
      expiresOn: null,
      daysLeft: 0,
      machineCode: null,
    };
  }
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<LicenseStatus>('license_status');
}

export async function activateLicense(serial: string): Promise<LicenseStatus> {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<LicenseStatus>('license_activate', { serial });
}
