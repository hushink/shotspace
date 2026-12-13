import { chakra, Flex } from '@chakra-ui/react';
import { Copy, Minus, Square, X } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import {
  isTauriWindow,
  runWindowAction,
  type WindowAction,
} from '../../app/windowControls';

function WindowButton({
  label,
  action,
  children,
}: {
  label: string;
  action: WindowAction;
  children: ReactNode;
}) {
  return (
    <chakra.button
      type="button"
      aria-label={label}
      boxSize="26px"
      display="flex"
      alignItems="center"
      justifyContent="center"
      color="textFaint"
      borderRadius="1px"
      _hover={{ color: 'textMain', bg: 'panelHi' }}
      onClick={() => void runWindowAction(action)}
    >
      {children}
    </chakra.button>
  );
}

export function WindowControls() {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!isTauriWindow()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;

    void (async () => {
      try {
        const { getCurrentWindow } = await import('@tauri-apps/api/window');
        const current = getCurrentWindow();
        const sync = async () => {
          const next = await current.isMaximized();
          if (!disposed) setMaximized(next);
        };
        await sync();
        unlisten = await current.onResized(() => {
          void sync();
        });
      } catch {
        // 浏览器预览中窗口装饰是可选的。
      }
    })();

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  return (
    <Flex gap="4px" align="center" flexShrink={0}>
      <WindowButton label="最小化" action="minimize">
        <Minus size={12} />
      </WindowButton>
      <WindowButton
        label={maximized ? '还原' : '最大化'}
        action="toggle-maximize"
      >
        {maximized ? <Copy size={12} /> : <Square size={12} />}
      </WindowButton>
      <WindowButton label="关闭窗口" action="close">
        <X size={12} />
      </WindowButton>
    </Flex>
  );
}
