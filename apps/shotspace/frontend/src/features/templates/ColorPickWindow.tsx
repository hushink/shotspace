import { Box, chakra, Flex, Text } from '@chakra-ui/react';
import {
  type PointerEvent as ReactPointerEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react';
import {
  COLOR_PICK_RESULT_EVENT,
  type ColorPickResult,
} from '../../app/roiOverlay';

/** 全屏透明取色叠层：点击吸色，Esc / 右键 / 取消按钮退出。 */
export function ColorPickWindow() {
  const [point, setPoint] = useState({
    x: typeof window === 'undefined' ? 0 : window.innerWidth / 2,
    y: typeof window === 'undefined' ? 0 : window.innerHeight / 2,
  });
  const busyRef = useRef(false);

  const finish = useCallback(async (result: ColorPickResult) => {
    if (busyRef.current) return;
    busyRef.current = true;
    try {
      const [{ emitTo }, { getCurrentWindow }] = await Promise.all([
        import('@tauri-apps/api/event'),
        import('@tauri-apps/api/window'),
      ]);
      try {
        await emitTo('main', COLOR_PICK_RESULT_EVENT, result);
      } finally {
        await getCurrentWindow().destroy();
      }
    } catch {
      busyRef.current = false;
    }
  }, []);

  const pick = async (event: ReactPointerEvent) => {
    event.preventDefault();
    event.stopPropagation();
    if (busyRef.current) return;
    busyRef.current = true;
    try {
      const [{ invoke }, { getCurrentWindow }, { emitTo }] = await Promise.all([
        import('@tauri-apps/api/core'),
        import('@tauri-apps/api/window'),
        import('@tauri-apps/api/event'),
      ]);
      const win = getCurrentWindow();
      try {
        const pending = invoke<string>('pick_screen_color');
        await win.hide();
        try {
          const color = await pending;
          await emitTo('main', COLOR_PICK_RESULT_EVENT, { color });
        } catch (cause) {
          await emitTo('main', COLOR_PICK_RESULT_EVENT, {
            error: cause instanceof Error ? cause.message : String(cause),
          });
        }
      } finally {
        try {
          await win.destroy();
        } catch {
          // 窗口可能已关闭。
        }
      }
    } catch {
      busyRef.current = false;
    }
  };

  useEffect(() => {
    void (async () => {
      try {
        const { getCurrentWindow } = await import('@tauri-apps/api/window');
        await getCurrentWindow().setFocus();
      } catch {
        // 预览环境中没有原生窗口。
      }
    })();
  }, []);

  useEffect(() => {
    const html = document.documentElement;
    const body = document.body;
    const htmlBackground = html.style.background;
    const bodyBackground = body.style.background;
    html.style.background = 'transparent';
    body.style.background = 'transparent';
    body.style.overflow = 'hidden';
    return () => {
      html.style.background = htmlBackground;
      body.style.background = bodyBackground;
      body.style.overflow = '';
    };
  }, []);

  useEffect(() => {
    const move = (event: PointerEvent) => {
      setPoint({ x: event.clientX, y: event.clientY });
    };
    const key = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') void finish({ color: null });
    };
    const context = (event: MouseEvent) => {
      event.preventDefault();
      event.stopPropagation();
      void finish({ color: null });
    };
    window.addEventListener('pointermove', move, true);
    window.addEventListener('keydown', key, true);
    window.addEventListener('contextmenu', context, true);
    return () => {
      window.removeEventListener('pointermove', move, true);
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('contextmenu', context, true);
    };
  }, [finish]);

  return (
    <chakra.div
      data-testid="color-pick-overlay"
      position="fixed"
      inset="0"
      bg="transparent"
      cursor="crosshair"
      userSelect="none"
      onPointerUp={(event) => void pick(event)}
      onContextMenu={(event) => event.preventDefault()}
    >
      <Box
        position="fixed"
        left={`${point.x}px`}
        top="0"
        width="1px"
        height="100vh"
        bg="gold"
        opacity={0.7}
        pointerEvents="none"
      />
      <Box
        position="fixed"
        left="0"
        top={`${point.y}px`}
        width="100vw"
        height="1px"
        bg="gold"
        opacity={0.7}
        pointerEvents="none"
      />
      <Box
        position="fixed"
        left={`${point.x - 9}px`}
        top={`${point.y - 9}px`}
        boxSize="18px"
        borderWidth="1px"
        borderColor="gold"
        borderRadius="full"
        pointerEvents="none"
      />
      <Box
        position="fixed"
        left={`${point.x - 1}px`}
        top={`${point.y - 1}px`}
        boxSize="2px"
        bg="gold"
        pointerEvents="none"
      />
      <Flex
        position="fixed"
        top="16px"
        left="50%"
        transform="translateX(-50%)"
        align="center"
        gap="8px"
        bg="panelHi"
        borderWidth="1px"
        borderColor="goldDim"
        borderRadius="2px"
        px="12px"
        py="7px"
        boxShadow="0 10px 28px rgba(0, 0, 0, 0.45)"
        pointerEvents="none"
      >
        <Text fontSize="10.5px" color="textMain">
          点击吸取屏幕颜色
        </Text>
        <Text fontSize="9px" color="textFaint">
          Esc / 右键取消
        </Text>
        <chakra.button
          type="button"
          aria-label="取消取色"
          pointerEvents="auto"
          px="8px"
          height="20px"
          borderWidth="1px"
          borderColor="goldDim"
          bg="transparent"
          color="gold"
          fontSize="9px"
          cursor="pointer"
          onPointerUp={(event) => event.stopPropagation()}
          onClick={() => void finish({ color: null })}
        >
          取消
        </chakra.button>
      </Flex>
    </chakra.div>
  );
}
