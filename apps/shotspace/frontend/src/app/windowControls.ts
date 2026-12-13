export type WindowAction = 'minimize' | 'toggle-maximize' | 'close' | 'drag';

export function isTauriWindow() {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function runWindowAction(action: WindowAction): Promise<void> {
  if (!isTauriWindow()) return;

  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    const current = getCurrentWindow();

    if (action === 'minimize') await current.minimize();
    else if (action === 'toggle-maximize') await current.toggleMaximize();
    else if (action === 'close') await current.close();
    else await current.startDragging();
  } catch {
    // 浏览器预览中窗口装饰是可选的。
  }
}
