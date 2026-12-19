import { ChakraProvider } from '@chakra-ui/react';
import {
  notifyManager,
  QueryClient,
  QueryClientProvider,
} from '@tanstack/react-query';
import { RouterProvider } from '@tanstack/react-router';
import { useEffect, useMemo, useState } from 'react';
import { AppStateProvider } from './app/appState';
import {
  isColorPickOverlayWindow,
  isCoordinateOverlayWindow,
  isRoiOverlayWindow,
  readCoordinateOverlayRequest,
  readRoiOverlayRequest,
} from './app/roiOverlay';
import { createAppRouter } from './app/router';
import { scenarioOptions, scenarioPath } from './app/scenarios';
import { isTrayMenuWindow } from './app/tray';
import type { Scenario } from './app/types';
import { isTauriWindow } from './app/windowControls';
import { ToastProvider } from './components/ui/Toast';
import { ColorPickWindow } from './features/templates/ColorPickWindow';
import { CoordinateRecordingWindow } from './features/templates/CoordinateRecordingWindow';
import { RoiSelectionWindow } from './features/templates/RoiSelectionWindow';
import { TrayMenuWindow } from './features/tray/TrayMenuWindow';
import { system } from './theme/theme';

notifyManager.setScheduler((callback) => queueMicrotask(callback));

function readInitialScenario(): Scenario {
  if (typeof window === 'undefined') return 'app';
  const value = new URLSearchParams(window.location.search).get('scenario');
  return (
    scenarioOptions.find((option) => option.value === value)?.value ?? 'app'
  );
}

function MainApp() {
  useEffect(() => {
    if (!isTauriWindow()) return;
    void (async () => {
      const { getCurrentWindow, LogicalSize } = await import(
        '@tauri-apps/api/window'
      );
      const current = getCurrentWindow();
      const width = Math.min(
        1000,
        Math.max(320, Math.floor(window.screen.availWidth) - 24),
      );
      const height = Math.min(
        720,
        Math.max(320, Math.floor(window.screen.availHeight) - 24),
      );
      await current.setSize(new LogicalSize(width, height));
      await current.unminimize();
      await current.show();
      await current.setFocus();
    })().catch(() => undefined);
  }, []);
  const initialScenario = readInitialScenario();
  const initialActivated =
    !isTauriWindow() &&
    (new URLSearchParams(
      typeof window === 'undefined' ? '' : window.location.search,
    ).get('activated') === '1' ||
      (initialScenario !== 'app' && !initialScenario.startsWith('license')));
  const router = useMemo(
    () => createAppRouter(scenarioPath(initialScenario, initialActivated)),
    [initialScenario, initialActivated],
  );
  const [queryClient] = useState(
    () =>
      new QueryClient({
        defaultOptions: {
          queries: {
            staleTime: Number.POSITIVE_INFINITY,
            refetchOnWindowFocus: false,
            retry: false,
          },
        },
      }),
  );

  return (
    <AppStateProvider
      initialActivated={initialActivated}
      initialScenario={initialScenario}
    >
      <ChakraProvider value={system}>
        <QueryClientProvider client={queryClient}>
          <ToastProvider>
            <RouterProvider router={router} />
          </ToastProvider>
        </QueryClientProvider>
      </ChakraProvider>
    </AppStateProvider>
  );
}

const App = () => {
  if (isTrayMenuWindow()) {
    return (
      <ChakraProvider value={system}>
        <TrayMenuWindow />
      </ChakraProvider>
    );
  }
  if (isRoiOverlayWindow()) {
    return (
      <ChakraProvider value={system}>
        <RoiSelectionWindow request={readRoiOverlayRequest()} />
      </ChakraProvider>
    );
  }
  if (isCoordinateOverlayWindow()) {
    return (
      <ChakraProvider value={system}>
        <CoordinateRecordingWindow request={readCoordinateOverlayRequest()} />
      </ChakraProvider>
    );
  }
  if (isColorPickOverlayWindow()) {
    return (
      <ChakraProvider value={system}>
        <ColorPickWindow />
      </ChakraProvider>
    );
  }
  return <MainApp />;
};

export default App;
