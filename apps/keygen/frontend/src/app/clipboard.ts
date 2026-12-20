import type { Dispatch } from 'react';
import type { AppAction } from './appState';

export async function copyText(text: string): Promise<void> {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      // WebView may deny the modern clipboard API; try the legacy copy command.
    }
  }

  const input = document.createElement('textarea');
  input.value = text;
  input.style.position = 'fixed';
  input.style.opacity = '0';
  document.body.appendChild(input);
  input.select();
  try {
    if (!document.execCommand?.('copy')) throw new Error('clipboard unavailable');
  } finally {
    input.remove();
  }
}

export async function copyWithToast(text: string, dispatch: Dispatch<AppAction>) {
  try {
    await copyText(text);
    dispatch({ type: 'SHOW_TOAST', message: '已复制', tone: 'jade' });
  } catch {
    dispatch({ type: 'SHOW_TOAST', message: '复制失败，请手动复制', tone: 'red' });
  }
}
