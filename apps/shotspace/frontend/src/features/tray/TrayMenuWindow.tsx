import { useEffect, useState } from 'react';
import {
  TRAY_MENU_STATE_EVENT,
  type TrayMenuAction,
  type TrayMenuState,
} from '../../app/tray';
import { TrayMenuPanel } from './TrayMenuPanel';

const emptyState: TrayMenuState = {
  activated: false,
  status: '未激活',
  version: '1.4.0',
  running: 0,
  waiting: 0,
  error: 0,
};

export function TrayMenuWindow() {
  const [state, setState] = useState<TrayMenuState>(emptyState);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        const { invoke } = await import('@tauri-apps/api/core');
        const current = await invoke<TrayMenuState>('tray_menu_state');
        if (!disposed) setState(current);
      } catch {
        // 预览环境中没有 Tauri 命令。
      }
      try {
        const { listen } = await import('@tauri-apps/api/event');
        const off = await listen<TrayMenuState>(
          TRAY_MENU_STATE_EVENT,
          (event) => {
            setState(event.payload);
          },
        );
        if (disposed) off();
        else unlisten = off;
      } catch {
        // 预览环境中没有 Tauri 事件通道。
      }
    })();
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') void hideWindow();
    };
    window.addEventListener('keydown', handleKey);
    return () => {
      disposed = true;
      unlisten?.();
      window.removeEventListener('keydown', handleKey);
    };
  }, []);

  const hideWindow = async () => {
    try {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      await getCurrentWindow().hide();
    } catch {
      // 预览环境中没有原生窗口。
    }
  };

  const handleAction = async (action: TrayMenuAction) => {
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      await invoke('tray_menu_action', { action });
    } catch {
      // 预览环境中没有 Tauri 命令。
    }
    await hideWindow();
  };

  return (
    <TrayMenuPanel
      state={state}
      onAction={(action) => void handleAction(action)}
    />
  );
}
