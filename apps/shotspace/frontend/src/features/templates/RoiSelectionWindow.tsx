import { Box, Flex, Text } from '@chakra-ui/react';
import { Crosshair } from 'lucide-react';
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
import { KButton, MonoText, Tag } from '../../components/ui/Primitives';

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
  const [rect, setRect] = useState<RoiRect | null>(null);
  const done = useRef(false);
  const finishRef = useRef<(value: RoiRect | null) => Promise<void>>(
    async () => undefined,
  );

  const live = start && cursor ? normalizeRect(start, cursor) : rect;
  const shown = live ?? rect;
  const selection = shown && shown.width > 0 && shown.height > 0 ? shown : null;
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
      } else if (event.key === 'F2' && rect) {
        event.preventDefault();
        void finishRef.current(rect);
      }
    };
    window.addEventListener('keydown', handleKey);
    return () => window.removeEventListener('keydown', handleKey);
  }, [rect]);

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
    if ((event.target as HTMLElement).closest('[data-roi-toolbar]')) return;
    const point = { x: event.clientX, y: event.clientY };
    setStart(point);
    setCursor(point);
    setRect(null);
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
    if (next.width >= 2 && next.height >= 2) setRect(next);
    setStart(null);
    setCursor(null);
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

      <Flex
        data-roi-toolbar
        position="absolute"
        left="50%"
        bottom="16px"
        transform="translateX(-50%)"
        width="980px"
        maxW="calc(100vw - 48px)"
        height="54px"
        bg="panel"
        borderWidth="1px"
        borderColor="line"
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
          <Crosshair size={13} color="var(--chakra-colors-gold)" />
        </Flex>
        <Text fontSize="11.5px" color="textMain" whiteSpace="nowrap">
          录制必录项「{request.label}」
        </Text>
        <Text fontSize="9.5px" color="textFaint" whiteSpace="nowrap">
          {request.template}
        </Text>
        <Tag tone="gold">{request.method}</Tag>
        <Box flex="1" />
        <Text fontSize="9.5px" color="textFaint" whiteSpace="nowrap">
          任意方向拖动 · 均记左上基点
        </Text>
        <MonoText fontSize="9.5px" color="textSub" whiteSpace="nowrap">
          {baseSelection
            ? `X ${baseSelection.x} · Y ${baseSelection.y} · W ${baseSelection.width} · H ${baseSelection.height}`
            : request.roi}
        </MonoText>
        <Box width="1px" height="18px" bg="line" flexShrink={0} />
        <Text fontSize="9.5px" color="textFaint" whiteSpace="nowrap">
          F2 完成 · Esc 取消
        </Text>
        <KButton size="sm" onClick={() => void finish(null)}>
          取消
        </KButton>
        <KButton
          size="sm"
          variant="primary"
          disabled={!rect}
          onClick={() => void finish(rect)}
        >
          完成
        </KButton>
      </Flex>
    </Box>
  );
}
