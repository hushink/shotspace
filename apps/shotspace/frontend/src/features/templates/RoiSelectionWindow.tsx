import { Box, Flex, Text } from '@chakra-ui/react';
import { MousePointer2 } from 'lucide-react';
import {
  type PointerEvent as ReactPointerEvent,
  useEffect,
  useRef,
  useState,
} from 'react';
import {
  normalizeRect,
  ROI_RESULT_EVENT,
  type RoiOverlayRequest,
  type RoiRect,
  type RoiSelectionResult,
  toBaseRoi,
} from '../../app/roiOverlay';
import { isTauriWindow } from '../../app/windowControls';
import { MonoText } from '../../components/ui/Primitives';

type Point = { x: number; y: number };

const HANDLE_SIZE = 9;

export function RoiSelectionWindow({
  request,
}: {
  request: RoiOverlayRequest;
}) {
  const [start, setStart] = useState<Point | null>(null);
  const [cursor, setCursor] = useState<Point | null>(null);
  const done = useRef(false);
  const finishRef = useRef<(value: RoiRect | null) => Promise<void>>(
    async () => undefined,
  );

  const live = start && cursor ? normalizeRect(start, cursor) : null;
  const selection = live && live.width > 0 && live.height > 0 ? live : null;
  const baseSelection = selection
    ? toBaseRoi(selection, window.innerWidth, window.innerHeight)
    : null;
  const config = [request.template, request.method]
    .filter((part) => part.length > 0)
    .join(' · ');

  const finish = async (value: RoiRect | null) => {
    if (done.current) return;
    done.current = true;
    try {
      const { emitTo } = await import('@tauri-apps/api/event');
      const payload: RoiSelectionResult = {
        itemId: request.itemId,
        rect: value
          ? toBaseRoi(value, window.innerWidth, window.innerHeight)
          : null,
      };
      await emitTo('main', ROI_RESULT_EVENT, payload);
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

  const beginSelection = (event: ReactPointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    if (event.button !== 0) return;
    const point = { x: event.clientX, y: event.clientY };
    setStart(point);
    setCursor(point);
    event.currentTarget.setPointerCapture?.(event.pointerId);
  };

  const moveSelection = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!start) return;
    event.preventDefault();
    setCursor({ x: event.clientX, y: event.clientY });
  };

  const endSelection = (event: ReactPointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    if (!start) return;
    const next = normalizeRect(start, {
      x: event.clientX,
      y: event.clientY,
    });
    setStart(null);
    setCursor(null);
    if (next.width >= 2 && next.height >= 2) void finish(next);
  };

  return (
    <Box
      position="fixed"
      inset="0"
      bg="#07090859"
      cursor="crosshair"
      userSelect="none"
      overflow="hidden"
      role="application"
      aria-label="实例窗口圈选"
      data-testid="roi-overlay"
      onPointerDown={beginSelection}
      onPointerMove={moveSelection}
      onPointerUp={endSelection}
      onContextMenu={(event) => {
        event.preventDefault();
        void finish(null);
      }}
    >
      {start && cursor ? (
        <>
          <Box
            position="absolute"
            left={`${cursor.x}px`}
            top="0"
            width="1px"
            height="100%"
            bg="goldDim"
            opacity="0.6"
          />
          <Box
            position="absolute"
            left="0"
            top={`${cursor.y}px`}
            width="100%"
            height="1px"
            bg="goldDim"
            opacity="0.6"
          />
        </>
      ) : null}

      <Flex
        data-testid="roi-status"
        position="absolute"
        top="74px"
        left="50%"
        transform="translateX(-50%)"
        width="440px"
        maxW="calc(100vw - 32px)"
        height="34px"
        px="12px"
        gap="10px"
        align="center"
        bg="panel"
        borderWidth="1px"
        borderColor="goldDim"
        borderRadius="2px"
        pointerEvents="none"
      >
        <Box boxSize="5px" bg="gold" borderRadius="3px" flexShrink={0} />
        <Text
          fontSize="11px"
          color="textMain"
          whiteSpace="nowrap"
          flexShrink={0}
        >
          录制中 · {request.label}
        </Text>
        {config ? (
          <>
            <Box width="1px" height="12px" bg="line" flexShrink={0} />
            <Text
              fontFamily="mono"
              fontSize="9px"
              color="textFaint"
              whiteSpace="nowrap"
            >
              {config}
            </Text>
          </>
        ) : null}
        <Box flex="1" />
        <MousePointer2
          size={11}
          color="var(--chakra-colors-gold-dim)"
          style={{ flexShrink: 0 }}
        />
        <Text fontSize="9.5px" color="textSub" whiteSpace="nowrap">
          按住左键拖动 · 松开即完成
        </Text>
      </Flex>

      {selection ? (
        <Box
          data-testid="roi-selection"
          position="absolute"
          left={`${selection.x}px`}
          top={`${selection.y}px`}
          width={`${selection.width}px`}
          height={`${selection.height}px`}
          pointerEvents="none"
        >
          <svg
            aria-hidden="true"
            width={selection.width}
            height={selection.height}
            viewBox={`0 0 ${selection.width} ${selection.height}`}
            style={{
              position: 'absolute',
              inset: 0,
              overflow: 'visible',
            }}
          >
            <rect
              data-role="border"
              x="0"
              y="0"
              width={selection.width}
              height={selection.height}
              fill="none"
              stroke="var(--chakra-colors-gold)"
              strokeWidth="4"
              strokeDasharray="8 5"
            />
            {[
              [0, 0],
              [selection.width, 0],
              [0, selection.height],
              [selection.width, selection.height],
            ].map(([x, y]) => (
              <rect
                key={`${x}-${y}`}
                data-role="handle"
                x={x - HANDLE_SIZE / 2}
                y={y - HANDLE_SIZE / 2}
                width={HANDLE_SIZE}
                height={HANDLE_SIZE}
                fill="var(--chakra-colors-gold)"
              />
            ))}
          </svg>
          <MonoText
            position="absolute"
            right="-70px"
            bottom="-18px"
            fontSize="9.5px"
            color="gold"
            whiteSpace="nowrap"
          >
            {baseSelection?.width} × {baseSelection?.height}
          </MonoText>
        </Box>
      ) : null}
    </Box>
  );
}
