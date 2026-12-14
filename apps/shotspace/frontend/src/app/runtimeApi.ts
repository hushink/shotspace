import type { TrayCounts } from './tray';
import { isTauriWindow } from './windowControls';

export const RUNTIME_STATUS_EVENT = 'runtime-status';
/** 全局急停热键：不依赖窗口焦点，按下立即暂停全部自动化并释放键鼠。 */
export const EMERGENCY_HOTKEY_LABEL = 'Ctrl+Alt+F12';

export type RuntimeServiceState =
  | 'stopped'
  | 'starting'
  | 'running'
  | 'pausing'
  | 'paused'
  | 'stopping'
  | 'error';

export type RuntimeInstanceState =
  'idle' | 'starting' | 'running' | 'frozen' | 'stopping' | 'abnormal';

export interface RuntimeCheckpoint {
  planId: string;
  routeId: string;
  stageId: string;
  stepIndex: number;
  round: number;
  savedAt: number;
}

export interface RuntimeInstanceStatus {
  id: string;
  fingerprint: string;
  planId: string;
  windowTitle?: string;
  frozen: boolean;
  state: RuntimeInstanceState;
  progress: RuntimeCheckpoint | null;
}

export interface RuntimeStatus {
  masterSwitch: boolean;
  state: RuntimeServiceState;
  instances: RuntimeInstanceStatus[];
}

export interface RuntimeEvent {
  atMs: number;
  instanceId?: string;
  kind: { type: string; [key: string]: unknown };
}

export type RecognitionValue =
  | { kind: 'number'; value: number }
  | { kind: 'text'; value: string }
  | { kind: 'boolean'; value: string }
  | { kind: 'unknown' };

export interface RuntimeSnapshot {
  windowFingerprint: string;
  capturedAtMs: number;
  values: Record<string, RecognitionValue>;
}

async function invokeRuntime<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T | null> {
  if (!isTauriWindow()) return null;
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    return await invoke<T>(command, args);
  } catch {
    return null;
  }
}

export function runtimeStatus(): Promise<RuntimeStatus | null> {
  return invokeRuntime<RuntimeStatus>('runtime_status');
}

export function runtimeEvents(): Promise<RuntimeEvent[] | null> {
  return invokeRuntime<RuntimeEvent[]>('runtime_events');
}

export function runtimeSnapshot(id: string): Promise<RuntimeSnapshot | null> {
  return invokeRuntime<RuntimeSnapshot>('runtime_snapshot', { id });
}

export function runtimeSetMasterSwitch(
  on: boolean,
): Promise<RuntimeStatus | null> {
  return invokeRuntime<RuntimeStatus>('runtime_set_master_switch', { on });
}

export function runtimeRescan(): Promise<RuntimeStatus | null> {
  return invokeRuntime<RuntimeStatus>('runtime_rescan');
}

export function runtimePause(): Promise<RuntimeStatus | null> {
  return invokeRuntime<RuntimeStatus>('runtime_pause');
}

export function runtimeResume(): Promise<RuntimeStatus | null> {
  return invokeRuntime<RuntimeStatus>('runtime_resume');
}

export function runtimeFreezeInstance(
  id: string,
): Promise<RuntimeStatus | null> {
  return invokeRuntime<RuntimeStatus>('runtime_freeze_instance', { id });
}

export function runtimeStartInstance(
  id: string,
): Promise<RuntimeStatus | null> {
  return invokeRuntime<RuntimeStatus>('runtime_start_instance', { id });
}

export function runtimeUnfreezeInstance(
  id: string,
): Promise<RuntimeStatus | null> {
  return invokeRuntime<RuntimeStatus>('runtime_unfreeze_instance', { id });
}

export function runtimeStopInstance(id: string): Promise<RuntimeStatus | null> {
  return invokeRuntime<RuntimeStatus>('runtime_stop_instance', { id });
}

export function runtimeRestartInstance(
  id: string,
): Promise<RuntimeStatus | null> {
  return invokeRuntime<RuntimeStatus>('runtime_restart_instance', { id });
}

/** 把运行时实例状态折算为托盘计数；没有运行时数据时返回 null。 */
export function runtimeTrayCounts(
  status: RuntimeStatus | null,
): TrayCounts | null {
  if (!status) return null;
  let running = 0;
  let waiting = 0;
  let error = 0;
  for (const instance of status.instances) {
    if (instance.state === 'abnormal') error += 1;
    else if (instance.state === 'running' && !instance.frozen) running += 1;
    else waiting += 1;
  }
  return { running, waiting, error };
}

/** 服务是否处于运行（含启动中）；无运行时数据时返回 null 以便回退。 */
export function isRuntimeRunning(status: RuntimeStatus | null): boolean | null {
  if (!status) return null;
  return status.state === 'running' || status.state === 'starting';
}

/** 订阅宿主运行时状态推送；浏览器预览或测试环境返回空取消函数。 */
export async function subscribeRuntimeStatus(
  onStatus: (status: RuntimeStatus) => void,
): Promise<() => void> {
  if (!isTauriWindow()) return () => {};
  try {
    const { listen } = await import('@tauri-apps/api/event');
    return await listen<RuntimeStatus>(RUNTIME_STATUS_EVENT, (event) => {
      onStatus(event.payload);
    });
  } catch {
    return () => {};
  }
}
