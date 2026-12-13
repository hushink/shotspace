import { isTauriWindow } from './windowControls';

export const ROI_OVERLAY_LABEL = 'roi-overlay';
export const ROI_RESULT_EVENT = 'roi-selection-result';
export const COORDINATE_OVERLAY_LABEL = 'coordinate-overlay';
export const COORDINATE_RESULT_EVENT = 'coordinate-selection-result';
export const COLOR_PICK_OVERLAY_LABEL = 'color-pick-overlay';
export const COLOR_PICK_RESULT_EVENT = 'color-pick-result';

export interface ColorPickResult {
  color?: string | null;
  error?: string;
}

export interface RoiRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface RoiOverlayRequest {
  itemId: string;
  label: string;
  template: string;
  method: string;
  roi: string;
}

export interface RoiSelectionResult {
  itemId: string;
  rect: RoiRect | null;
}

export interface CoordinateOverlayRequest {
  label: string;
  template: string;
  instanceInfo?: string;
  anchor?: { x: number; y: number } | null;
  clientWidth?: number;
  clientHeight?: number;
}

export interface CoordinateSelectionResult {
  point: { x: number; y: number } | null;
  /** 客户区 0..1 比例坐标；用于换算地图格，避免窗口尺寸/DPI 影响。 */
  ratio: { x: number; y: number } | null;
}

export function isRoiOverlayWindow() {
  if (typeof window === 'undefined') return false;
  return new URLSearchParams(window.location.search).get('roi') === '1';
}

export function isCoordinateOverlayWindow() {
  if (typeof window === 'undefined') return false;
  return new URLSearchParams(window.location.search).get('coordinate') === '1';
}

export function isColorPickOverlayWindow() {
  if (typeof window === 'undefined') return false;
  return new URLSearchParams(window.location.search).get('colorPick') === '1';
}

export function readRoiOverlayRequest(): RoiOverlayRequest {
  const params = new URLSearchParams(
    typeof window === 'undefined' ? '' : window.location.search,
  );
  return {
    itemId: params.get('itemId') ?? '',
    label: params.get('label') ?? '',
    template: params.get('template') ?? '',
    method: params.get('method') ?? 'OCR',
    roi: params.get('currentRoi') ?? '',
  };
}

export function readCoordinateOverlayRequest(): CoordinateOverlayRequest {
  const params = new URLSearchParams(
    typeof window === 'undefined' ? '' : window.location.search,
  );
  const numberParam = (key: string) => {
    const raw = params.get(key);
    if (raw === null || raw === '') return undefined;
    const value = Number(raw);
    return Number.isFinite(value) ? value : undefined;
  };
  const anchorX = numberParam('anchorX');
  const anchorY = numberParam('anchorY');
  return {
    label: params.get('label') ?? '',
    template: params.get('template') ?? '',
    instanceInfo: params.get('instanceInfo') ?? '',
    anchor:
      anchorX !== undefined && anchorY !== undefined
        ? { x: anchorX, y: anchorY }
        : undefined,
    clientWidth: numberParam('clientWidth'),
    clientHeight: numberParam('clientHeight'),
  };
}

export function normalizeRect(
  start: { x: number; y: number },
  end: { x: number; y: number },
): RoiRect {
  const x = Math.min(start.x, end.x);
  const y = Math.min(start.y, end.y);
  return {
    x: Math.round(x),
    y: Math.round(y),
    width: Math.round(Math.abs(end.x - start.x)),
    height: Math.round(Math.abs(end.y - start.y)),
  };
}

export const ROI_BASE_WIDTH = 1024;
export const ROI_BASE_HEIGHT = 768;

const CLASSIC_ANCHOR_X = 485;
const CLASSIC_ANCHOR_Y = 270;
const CLASSIC_TILE_WIDTH = 48;
const CLASSIC_TILE_HEIGHT = 32;

function clampRatio(value: number) {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

/** 客户区比例 + 人物坐标锚点 → 地图格坐标；与后端 classic 布局换算一致。 */
export function mapPointFromRatio(
  player: { x: number; y: number },
  xRatio: number,
  yRatio: number,
): { x: number; y: number } {
  const internalX = Math.round(clampRatio(xRatio) * ROI_BASE_WIDTH);
  const internalY = Math.round(clampRatio(yRatio) * ROI_BASE_HEIGHT);
  const mapX = Math.round(
    player.x +
      (internalX - (CLASSIC_ANCHOR_X + CLASSIC_TILE_WIDTH)) /
        CLASSIC_TILE_WIDTH,
  );
  const mapY = Math.round(
    player.y +
      (internalY - (CLASSIC_ANCHOR_Y + CLASSIC_TILE_HEIGHT)) /
        CLASSIC_TILE_HEIGHT,
  );
  return { x: Math.max(0, mapX), y: Math.max(0, mapY) };
}

/** 把叠层内的像素选区换算到 1024×768 基准坐标（ROI 的存储坐标系）。 */
export function toBaseRoi(
  rect: RoiRect,
  viewportWidth: number,
  viewportHeight: number,
): RoiRect {
  if (viewportWidth <= 0 || viewportHeight <= 0) return rect;
  const scaleX = ROI_BASE_WIDTH / viewportWidth;
  const scaleY = ROI_BASE_HEIGHT / viewportHeight;
  const x = Math.min(
    ROI_BASE_WIDTH - 1,
    Math.max(0, Math.round(rect.x * scaleX)),
  );
  const y = Math.min(
    ROI_BASE_HEIGHT - 1,
    Math.max(0, Math.round(rect.y * scaleY)),
  );
  return {
    x,
    y,
    width: Math.min(
      ROI_BASE_WIDTH - x,
      Math.max(1, Math.round(rect.width * scaleX)),
    ),
    height: Math.min(
      ROI_BASE_HEIGHT - y,
      Math.max(1, Math.round(rect.height * scaleY)),
    ),
  };
}

export function buildRoiOverlayUrl(request: RoiOverlayRequest): string {
  const params = new URLSearchParams({
    roi: '1',
    itemId: request.itemId,
    label: request.label,
    template: request.template,
    method: request.method,
    currentRoi: request.roi,
  });
  return `index.html?${params.toString()}`;
}

export function buildCoordinateOverlayUrl(
  request: CoordinateOverlayRequest,
): string {
  const params = new URLSearchParams({
    coordinate: '1',
    label: request.label,
    template: request.template,
  });
  if (request.instanceInfo) params.set('instanceInfo', request.instanceInfo);
  if (request.anchor) {
    params.set('anchorX', String(request.anchor.x));
    params.set('anchorY', String(request.anchor.y));
  }
  if (request.clientWidth) {
    params.set('clientWidth', String(request.clientWidth));
  }
  if (request.clientHeight) {
    params.set('clientHeight', String(request.clientHeight));
  }
  return `index.html?${params.toString()}`;
}

export interface OverlayBounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

async function openGameOverlay(
  label: string,
  title: string,
  url: string,
  bounds?: OverlayBounds,
): Promise<boolean> {
  if (!isTauriWindow()) return false;

  try {
    const [{ WebviewWindow }, windowApi] = await Promise.all([
      import('@tauri-apps/api/webviewWindow'),
      import('@tauri-apps/api/window'),
    ]);
    const existing = await WebviewWindow.getByLabel(label);
    if (existing) await existing.close();

    const overlay = new WebviewWindow(label, {
      url,
      title,
      transparent: true,
      decorations: false,
      alwaysOnTop: true,
      skipTaskbar: true,
      resizable: false,
      visible: false,
      shadow: false,
      focus: true,
      backgroundColor: [0, 0, 0, 0],
    });

    await new Promise<void>((resolve, reject) => {
      void overlay.once('tauri://created', () => resolve());
      void overlay.once('tauri://error', (event) => reject(event.payload));
    });

    await overlay.setIgnoreCursorEvents(false);
    await overlay.setFocusable(true);

    if (bounds) {
      await overlay.setPosition(
        new windowApi.PhysicalPosition(bounds.x, bounds.y),
      );
      await overlay.setSize(
        new windowApi.PhysicalSize(bounds.width, bounds.height),
      );
    } else {
      const monitor =
        (await windowApi.currentMonitor()) ??
        (await windowApi.primaryMonitor());
      if (monitor) {
        await overlay.setPosition(
          new windowApi.PhysicalPosition(
            monitor.position.x,
            monitor.position.y,
          ),
        );
        await overlay.setSize(
          new windowApi.PhysicalSize(monitor.size.width, monitor.size.height),
        );
      }
    }

    await overlay.show();
    await overlay.setFocus();
    return true;
  } catch {
    return false;
  }
}

export function openRoiOverlay(
  request: RoiOverlayRequest,
  bounds?: OverlayBounds,
): Promise<boolean> {
  return openGameOverlay(
    ROI_OVERLAY_LABEL,
    '圈选识别区域',
    buildRoiOverlayUrl(request),
    bounds,
  );
}

export function openCoordinateOverlay(
  request: CoordinateOverlayRequest,
  bounds?: OverlayBounds,
): Promise<boolean> {
  return openGameOverlay(
    COORDINATE_OVERLAY_LABEL,
    '录制坐标',
    buildCoordinateOverlayUrl(request),
    bounds,
  );
}

/** 打开覆盖所有显示器的透明取色叠层（EyeDropper 不可用时的降级方案）。 */
export async function openColorPickOverlay(): Promise<boolean> {
  if (!isTauriWindow()) return false;
  let bounds: OverlayBounds | undefined;
  try {
    const windowApi = await import('@tauri-apps/api/window');
    const monitors = await windowApi.availableMonitors();
    if (monitors.length > 0) {
      const left = Math.min(...monitors.map((monitor) => monitor.position.x));
      const top = Math.min(...monitors.map((monitor) => monitor.position.y));
      const right = Math.max(
        ...monitors.map((monitor) => monitor.position.x + monitor.size.width),
      );
      const bottom = Math.max(
        ...monitors.map((monitor) => monitor.position.y + monitor.size.height),
      );
      bounds = { x: left, y: top, width: right - left, height: bottom - top };
    }
  } catch {
    // 取不到显示器信息时退回当前/主显示器。
  }
  return openGameOverlay(
    COLOR_PICK_OVERLAY_LABEL,
    '屏幕取色',
    'index.html?colorPick=1',
    bounds,
  );
}
