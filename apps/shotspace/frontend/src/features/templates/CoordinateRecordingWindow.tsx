import { Box, Flex, Text } from '@chakra-ui/react';
import { Crosshair } from 'lucide-react';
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
  mapPointFromRatio,
} from '../../app/roiOverlay';
import { isTauriWindow } from '../../app/windowControls';
import { MonoText } from '../../components/ui/Primitives';

type Point = { x: number; y: number };

const GRID_LINES = [13, 26, 39, 52, 65, 78, 91];

function MagnifierGrid() {
  return (
    <Box
      data-testid="coordinate-magnifier"
      position="relative"
      width="104px"
      height="104px"
      bg="panelHi"
      borderWidth="1px"
      borderColor="goldDim"
      overflow="hidden"
      pointerEvents="none"
    >
      {GRID_LINES.map((offset) => (
        <Box
          key={`v-${offset}`}
          position="absolute"
          left={`${offset}px`}
          top="0"
          width="1px"
          height="104px"
          bg="#28322E"
        />
      ))}
      {GRID_LINES.map((offset) => (
        <Box
          key={`h-${offset}`}
          position="absolute"
          left="0"
          top={`${offset}px`}
          width="104px"
          height="1px"
          bg="#28322E"
        />
      ))}
      <Box
        position="absolute"
        left="48px"
        top="48px"
        boxSize="13px"
        borderWidth="1px"
        borderColor="gold"
        bg="#C8A46966"
      />
    </Box>
  );
}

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
      await new Promise((resolve) => setTimeout(resolve, 16));
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      await getCurrentWindow().destroy();
    } catch {
      // 预览环境中没有原生窗口。
    }
  };
  finishRef.current = finish;

  useEffect(() => {
    const handleKey = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') {
        void finishRef.current(null);
      }
    };
    window.addEventListener('keydown', handleKey, true);
    return () => window.removeEventListener('keydown', handleKey, true);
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
    event.preventDefault();
    setCursor({ x: event.clientX, y: event.clientY });
  };

  const handleDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    if (event.button !== 0) return;
    if ((event.target as HTMLElement).closest('[data-coordinate-toolbar]')) {
      return;
    }
    void finish({ x: event.clientX, y: event.clientY });
  };

  const viewportWidth = window.innerWidth || 1;
  const viewportHeight = window.innerHeight || 1;
  const cursorRatio = cursor
    ? {
        x: cursor.x / viewportWidth,
        y: cursor.y / viewportHeight,
      }
    : null;
  const clientPoint =
    cursorRatio && cursor
      ? {
          x: Math.round(cursorRatio.x * (request.clientWidth ?? viewportWidth)),
          y: Math.round(
            cursorRatio.y * (request.clientHeight ?? viewportHeight),
          ),
        }
      : null;
  const mapPoint =
    cursorRatio && request.anchor
      ? mapPointFromRatio(request.anchor, cursorRatio.x, cursorRatio.y)
      : null;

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
      data-template={request.template}
      onPointerMove={handleMove}
      onPointerDown={handleDown}
      onContextMenu={(event) => {
        event.preventDefault();
        void finish(null);
      }}
    >
      {request.instanceInfo ? (
        <MonoText
          position="absolute"
          left="24px"
          top="20px"
          fontSize="9px"
          color="textFaint"
          whiteSpace="nowrap"
          pointerEvents="none"
        >
          {request.instanceInfo}
        </MonoText>
      ) : null}

      {cursor ? (
        <>
          <Box
            position="absolute"
            left="0"
            top={`${cursor.y}px`}
            width={`${Math.max(0, cursor.x - 6)}px`}
            height="1px"
            bg="#C8A469AA"
            pointerEvents="none"
          />
          <Box
            position="absolute"
            left={`${cursor.x + 6}px`}
            top={`${cursor.y}px`}
            right="0"
            height="1px"
            bg="#C8A469AA"
            pointerEvents="none"
          />
          <Box
            position="absolute"
            left={`${cursor.x}px`}
            top="0"
            width="1px"
            height={`${Math.max(0, cursor.y - 6)}px`}
            bg="#C8A469AA"
            pointerEvents="none"
          />
          <Box
            position="absolute"
            left={`${cursor.x}px`}
            top={`${cursor.y + 6}px`}
            width="1px"
            bottom="0"
            bg="#C8A469AA"
            pointerEvents="none"
          />
          <Box
            data-testid="coordinate-crosshair-ring"
            position="absolute"
            left={`${cursor.x - 12}px`}
            top={`${cursor.y - 12}px`}
            boxSize="24px"
            borderWidth="1px"
            borderColor="gold"
            borderRadius="full"
            pointerEvents="none"
          />
          <Box
            position="absolute"
            left={`${cursor.x - 1.5}px`}
            top={`${cursor.y - 1.5}px`}
            boxSize="3px"
            bg="gold"
            pointerEvents="none"
          />
          <Flex
            position="absolute"
            left={`${cursor.x + 22}px`}
            top={`${cursor.y + 18}px`}
            direction="column"
            align="flex-start"
            gap="2px"
            px="8px"
            py="4px"
            bg="panel"
            borderWidth="1px"
            borderColor="goldDim"
            pointerEvents="none"
          >
            <MonoText fontSize="10px" color="gold" whiteSpace="nowrap">
              地图 X {mapPoint?.x ?? '—'} · Y {mapPoint?.y ?? '—'}
            </MonoText>
            <MonoText fontSize="9px" color="textSub" whiteSpace="nowrap">
              客户 X {clientPoint?.x ?? '—'} · Y {clientPoint?.y ?? '—'}
            </MonoText>
          </Flex>
          <Box
            position="absolute"
            left={`${cursor.x + 26}px`}
            top={`${cursor.y + 68}px`}
            pointerEvents="none"
          >
            <MagnifierGrid />
            <Text
              mt="6px"
              fontSize="8.5px"
              color="textFaint"
              whiteSpace="nowrap"
            >
              8× 像素放大 · 对齐格子边缘
            </Text>
          </Box>
        </>
      ) : null}

      <Flex
        data-coordinate-toolbar
        position="absolute"
        top="56px"
        left="50%"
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
          align="center"
          justify="center"
          flexShrink={0}
        >
          <Crosshair size={13} color="var(--chakra-colors-gold)" />
        </Flex>
        <Text fontSize="11.5px" color="textMain" whiteSpace="nowrap">
          录制坐标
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
          {cursor
            ? `地图 ${mapPoint?.x ?? '—'},${mapPoint?.y ?? '—'} · 客户 ${clientPoint?.x ?? '—'},${clientPoint?.y ?? '—'}`
            : '—'}
        </MonoText>
      </Flex>
    </Box>
  );
}
