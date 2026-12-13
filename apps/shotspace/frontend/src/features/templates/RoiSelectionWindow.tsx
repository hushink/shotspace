import { Box } from '@chakra-ui/react';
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

function corners(rect: RoiRect) {
  return [
    { left: -4, top: -4 },
    { left: rect.width - 3, top: -4 },
    { left: -4, top: rect.height - 3 },
    { left: rect.width - 3, top: rect.height - 3 },
  ];
}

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

  const beginSelection = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const point = { x: event.clientX, y: event.clientY };
    setStart(point);
    setCursor(point);
    event.currentTarget.setPointerCapture?.(event.pointerId);
  };

  const moveSelection = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!start) return;
    setCursor({ x: event.clientX, y: event.clientY });
  };

  const endSelection = (event: ReactPointerEvent<HTMLDivElement>) => {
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

      {selection ? (
        <Box
          position="absolute"
          left={`${selection.x}px`}
          top={`${selection.y}px`}
          width={`${selection.width}px`}
          height={`${selection.height}px`}
          borderWidth="1px"
          borderColor="gold"
          bg="#C8A46912"
          pointerEvents="none"
        >
          {corners(selection).map((corner) => (
            <Box
              key={`${corner.left}-${corner.top}`}
              position="absolute"
              left={`${corner.left}px`}
              top={`${corner.top}px`}
              boxSize="7px"
              bg="gold"
            />
          ))}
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
