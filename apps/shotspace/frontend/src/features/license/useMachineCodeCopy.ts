import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { useEffect, useRef, useState } from 'react';
import { isTauriWindow } from '../../app/windowControls';
import { useToast } from '../../components/ui/Toast';

export function useMachineCodeCopy() {
  const { pushToast } = useToast();
  const [copied, setCopied] = useState(false);
  const resetTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => () => {
    if (resetTimer.current) clearTimeout(resetTimer.current);
  }, []);

  const copyMachineCode = async (machineCode: string) => {
    if (!machineCode) return;
    try {
      if (isTauriWindow()) {
        await writeText(machineCode);
      } else {
        await navigator.clipboard.writeText(machineCode);
      }
      setCopied(true);
      pushToast('已复制', { description: '机器码已写入剪贴板' });
      if (resetTimer.current) clearTimeout(resetTimer.current);
      resetTimer.current = setTimeout(() => setCopied(false), 2000);
    } catch {
      pushToast('复制失败，请手动复制机器码', { tone: 'red' });
    }
  };

  return { copyMachineCode, copyLabel: copied ? '已复制' : '复制机器码' };
}
