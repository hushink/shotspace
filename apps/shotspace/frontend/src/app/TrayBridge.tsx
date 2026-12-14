import { useQuery } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { useEffect, useRef, useState } from 'react';
import { useToast } from '../components/ui/Toast';
import { useAppState } from './appState';
import { instancesQuery } from './queries';
import {
  EMERGENCY_HOTKEY_LABEL,
  isRuntimeRunning,
  type RuntimeServiceState,
  type RuntimeStatus,
  runtimeResume,
  runtimeStatus,
  runtimeTrayCounts,
  subscribeRuntimeStatus,
} from './runtimeApi';
import {
  computeTrayCounts,
  computeTrayStatus,
  TRAY_NAVIGATE_EVENT,
  TRAY_SERVICE_EVENT,
} from './tray';
import { isTauriWindow } from './windowControls';

export function TrayBridge() {
  const navigate = useNavigate();
  const { pushToast } = useToast();
  const { activated, serviceRunning, setServiceRunning } = useAppState();
  const { data: instances = [] } = useQuery(instancesQuery);
  const [runtime, setRuntime] = useState<RuntimeStatus | null>(null);
  const previousRuntimeState = useRef<RuntimeServiceState | null>(null);

  useEffect(() => {
    if (!isTauriWindow()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      const initial = await runtimeStatus();
      if (!disposed && initial) setRuntime(initial);
      const off = await subscribeRuntimeStatus((status) => {
        if (!disposed) setRuntime(status);
      });
      if (disposed) off();
      else unlisten = off;
    })();
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    const running = isRuntimeRunning(runtime);
    if (running !== null && running !== serviceRunning) {
      setServiceRunning(running);
    }
  }, [runtime, serviceRunning, setServiceRunning]);

  useEffect(() => {
    if (!runtime) return;
    const previous = previousRuntimeState.current;
    previousRuntimeState.current = runtime.state;
    if (!previous) return;
    const wasActive = previous === 'running' || previous === 'starting';
    const nowPaused = runtime.state === 'paused' || runtime.state === 'pausing';
    if (wasActive && nowPaused) {
      pushToast(`已暂停全部自动化 · 急停 ${EMERGENCY_HOTKEY_LABEL}`, {
        tone: 'amber',
        description: `按下 ${EMERGENCY_HOTKEY_LABEL} 或检测到真实键鼠操作时自动暂停并释放按键；确认安全后点击「继续全部」恢复。`,
        action: '继续全部',
        onAction: () => {
          void runtimeResume();
        },
      });
    }
  }, [runtime, pushToast]);

  useEffect(() => {
    if (!isTauriWindow()) return;
    const counts = runtimeTrayCounts(runtime) ?? computeTrayCounts(instances);
    const statusRunning = isRuntimeRunning(runtime) ?? serviceRunning;
    void (async () => {
      try {
        const { invoke } = await import('@tauri-apps/api/core');
        await invoke('sync_tray_state', {
          activated,
          status: computeTrayStatus(activated, statusRunning, counts),
          running: counts.running,
          waiting: counts.waiting,
          error: counts.error,
        });
      } catch {
        // 浏览器预览中没有宿主托盘。
      }
    })();
  }, [activated, serviceRunning, instances, runtime]);

  useEffect(() => {
    if (!isTauriWindow()) return;
    let disposed = false;
    let unlistenNavigate: (() => void) | undefined;
    let unlistenService: (() => void) | undefined;
    void (async () => {
      try {
        const { listen } = await import('@tauri-apps/api/event');
        const offNavigate = await listen<string>(
          TRAY_NAVIGATE_EVENT,
          (event) => {
            void navigate({ to: event.payload });
          },
        );
        const offService = await listen<string>(TRAY_SERVICE_EVENT, (event) => {
          setServiceRunning(event.payload === 'start');
        });
        if (disposed) {
          offNavigate();
          offService();
        } else {
          unlistenNavigate = offNavigate;
          unlistenService = offService;
        }
      } catch {
        // 浏览器预览中没有宿主托盘事件。
      }
    })();
    return () => {
      disposed = true;
      unlistenNavigate?.();
      unlistenService?.();
    };
  }, [navigate, setServiceRunning]);

  return null;
}
