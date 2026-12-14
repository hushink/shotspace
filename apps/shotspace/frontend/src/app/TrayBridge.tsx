import { useQuery } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { useEffect, useState } from 'react';
import { useAppState } from './appState';
import { instancesQuery } from './queries';
import {
  isRuntimeRunning,
  type RuntimeStatus,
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
  const { activated, serviceRunning, setServiceRunning } = useAppState();
  const { data: instances = [] } = useQuery(instancesQuery);
  const [runtime, setRuntime] = useState<RuntimeStatus | null>(null);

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
