import type { InstanceSummary } from './types';

export const TRAY_MENU_STATE_EVENT = 'tray-menu-state';
export const TRAY_NAVIGATE_EVENT = 'tray-navigate';
export const TRAY_SERVICE_EVENT = 'tray-service';

export type TrayStatus =
  | 'unlicensed'
  | 'error'
  | 'queued'
  | 'running'
  | 'paused'
  | 'idle';

export type TrayMenuAction =
  | 'open'
  | 'start'
  | 'pause'
  | 'stop'
  | 'license'
  | 'about'
  | 'quit';

export interface TrayCounts {
  running: number;
  waiting: number;
  error: number;
}

export interface TrayMenuState {
  activated: boolean;
  status: string;
  version: string;
  running: number;
  waiting: number;
  error: number;
}

export function isTrayMenuWindow(): boolean {
  if (typeof window === 'undefined') return false;
  return (
    (window as { __SHOTSPACE_TRAY__?: boolean }).__SHOTSPACE_TRAY__ === true
  );
}

export function computeTrayCounts(
  instances: readonly InstanceSummary[],
): TrayCounts {
  return {
    running: instances.filter((instance) => instance.status === 'running')
      .length,
    waiting: instances.filter((instance) => instance.status === 'waiting')
      .length,
    error: instances.filter((instance) => instance.status === 'abnormal')
      .length,
  };
}

export function computeTrayStatus(
  activated: boolean,
  serviceRunning: boolean,
  counts: TrayCounts,
): TrayStatus {
  if (!activated) return 'unlicensed';
  if (counts.error > 0) return 'error';
  if (!serviceRunning) return 'paused';
  if (counts.waiting > 0) return 'queued';
  if (counts.running > 0) return 'running';
  return 'idle';
}
