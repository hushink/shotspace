import { isTauriWindow } from './windowControls';

export const ROI_OVERLAY_LABEL = 'roi-overlay';
export const ROI_RESULT_EVENT = 'roi-selection-result';
export const COORDINATE_OVERLAY_LABEL = 'coordinate-overlay';
export const COORDINATE_RESULT_EVENT = 'coordinate-selection-result';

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
}

export interface CoordinateSelectionResult {
  point: { x: number; y: number } | null;
}

export function isRoiOverlayWindow() {
  if (typeof window === 'undefined') return false;
  return new URLSearchParams(window.location.search).get('roi') === '1';
}

export function isCoordinateOverlayWindow() {
  if (typeof window === 'undefined') return false;
  return new URLSearchParams(window.location.search).get('coordinate') === '1';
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
  return {
    label: params.get('label') ?? '',
    template: params.get('template') ?? '',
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
): Promise<boolean> {
  return openGameOverlay(
    COORDINATE_OVERLAY_LABEL,
    '录制坐标',
    buildCoordinateOverlayUrl(request),
  );
}
