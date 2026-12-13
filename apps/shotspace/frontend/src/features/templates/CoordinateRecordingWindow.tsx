import { Box, Flex, Text } from '@chakra-ui/react';
import { Plus } from 'lucide-react';
import {
  type PointerEvent as ReactPointerEvent,
  useEffect,
  useRef,
  useState,
} from 'react';
import {
  COORDINATE_RESULT_EVENT,
  type CoordinateOverlayRequest,
  type CoordinateSelectionResult,
} from '../../app/roiOverlay';
import { isTauriWindow } from '../../app/windowControls';
import { MonoText } from '../../components/ui/Primitives';

type Point = { x: number; y: number };

export function CoordinateRecordingWindow({
  request,
}: {
  request: CoordinateOverlayRequest;
}) {
  const [cursor, setCursor] = useState<Point | null>(null);
  const done = useRef(false);
  const finishRef = useRef<(value: Point | null) => Promise<void>>(
    async () => undefined,
  );

  const finish = async (value: Point | null) => {
    if (done.current) return;
    done.current = true;
    try {
      const { emitTo } = await import('@tauri-apps/api/event');
      const payload: CoordinateSelectionResult = {
        point: value,
        ratio: value
          ? {
              x: window.innerWidth > 0 ? value.x / window.innerWidth : 0,
              y: window.innerHeight > 0 ? value.y / window.innerHeight : 0,
            }
          : null,
      };
      await emitTo('main', COORDINATE_RESULT_EVENT, payload);
    } catch {
      // 预览环境中没有 Tauri 事件通道。
    }
    try {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      await getCurrentWindow().destroy();
    } catch {
      // 预览环境中没有原生窗口。
    }
  };
  finishRef.current = finish;

  useEffect(() => {
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        void finishRef.current(null);
      }
    };
    window.addEventListener('keydown', handleKey);
    return () => window.removeEventListener('keydown', handleKey);
  }, []);

  useEffect(() => {
    if (!isTauriWindow()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        const { getCurrentWindow } = await import('@tauri-apps/api/window');
        const off = await getCurrentWindow().onCloseRequested(() => {
          void finishRef.current(null);
        });
        if (disposed) off();
        else unlisten = off;
      } catch {
        // 预览环境中没有原生窗口。
      }
    })();
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const handleMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    setCursor({ x: event.clientX, y: event.clientY });
  };

  const handleDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    if ((event.target as HTMLElement).closest('[data-coordinate-toolbar]')) {
      return;
    }
    void finish({ x: event.clientX, y: event.clientY });
  };

  return (
    <Box
      position="fixed"
      inset="0"
      bg="#07090840"
      cursor="crosshair"
      userSelect="none"
      overflow="hidden"
      role="application"
      aria-label="录制坐标"
      data-testid="coordinate-overlay"
      onPointerMove={handleMove}
      onPointerDown={handleDown}
      onContextMenu={(event) => {
        event.preventDefault();
        void finish(null);
      }}
    >
      {cursor ? (
        <>
          <Box
            position="absolute"
            left={`${cursor.x}px`}
            top="0"
            width="1px"
            height="100%"
            bg="#C8A469AA"
          />
          <Box
            position="absolute"
            left="0"
            top={`${cursor.y}px`}
            width="100%"
            height="1px"
            bg="#C8A469AA"
          />
          <Flex
            position="absolute"
            left={`${cursor.x + 18}px`}
            top={`${cursor.y + 14}px`}
            height="21px"
            px="9px"
            gap="8px"
            align="center"
            bg="panel"
            borderWidth="1px"
            borderColor="goldDim"
            pointerEvents="none"
          >
            <MonoText fontSize="10px" color="gold" whiteSpace="nowrap">
              X {cursor.x} · Y {cursor.y}
            </MonoText>
          </Flex>
        </>
      ) : null}

      <Flex
        data-coordinate-toolbar
        position="absolute"
        left="50%"
        bottom="24px"
        transform="translateX(-50%)"
        width="720px"
        maxW="calc(100vw - 48px)"
        height="52px"
        bg="panel"
        borderWidth="1px"
        borderColor="goldDim"
        align="center"
        px="16px"
        gap="12px"
        cursor="default"
        onPointerDown={(event) => event.stopPropagation()}
      >
        <Flex
          boxSize="26px"
          bg="goldWash"
          borderWidth="1px"
          borderColor="goldDim"
          align="center"
          justify="center"
          flexShrink={0}
        >
          <Plus size={13} color="var(--chakra-colors-gold)" />
        </Flex>
        <Text fontSize="11.5px" color="textMain" whiteSpace="nowrap">
          录制坐标
        </Text>
        <Text fontSize="9.5px" color="textFaint" whiteSpace="nowrap">
          {request.template}
        </Text>
        <Box flex="1" />
        <Text fontSize="10px" color="gold" whiteSpace="nowrap">
          左键 确认
        </Text>
        <Box width="1px" height="18px" bg="line" flexShrink={0} />
        <Text fontSize="10px" color="textSub" whiteSpace="nowrap">
          右键 / Esc 取消
        </Text>
        <Box width="1px" height="18px" bg="line" flexShrink={0} />
        <MonoText fontSize="10px" color="textSub" whiteSpace="nowrap">
          {cursor ? `${cursor.x}, ${cursor.y}` : '—'}
        </MonoText>
      </Flex>
    </Box>
  );
}
