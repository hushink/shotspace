import { createStore, type Store, useStore } from '@tanstack/react-store';
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useState,
} from 'react';
import {
  activateLicense,
  type LicenseStatus,
  readLicenseStatus,
} from './licenseApi';
import { runtimeSetMasterSwitch } from './runtimeApi';
import type { Scenario } from './types';
import { isTauriWindow } from './windowControls';

interface AppStateSnapshot {
  activated: boolean;
  authorizationReady: boolean;
  licenseStatus: LicenseStatus | null;
  serviceRunning: boolean;
  scenario: Scenario;
}

interface AppStateValue extends AppStateSnapshot {
  activate: (serial?: string) => Promise<LicenseStatus | null>;
  toggleService: () => void;
  setServiceRunning: (running: boolean) => void;
  setScenario: (scenario: Scenario) => void;
}

const AppStateStoreContext = createContext<Store<AppStateSnapshot> | null>(
  null,
);

export function AppStateProvider({
  children,
  initialActivated = false,
  initialScenario = 'app',
}: {
  children: ReactNode;
  initialActivated?: boolean;
  initialScenario?: Scenario;
}) {
  const [store] = useState(() =>
    createStore<AppStateSnapshot>({
      activated: initialActivated,
      authorizationReady: !isTauriWindow(),
      licenseStatus: null,
      serviceRunning: false,
      scenario: initialScenario,
    }),
  );

  useEffect(() => {
    if (!isTauriWindow()) return;
    const refresh = () =>
      void readLicenseStatus()
        .then((licenseStatus) =>
          store.setState((current) => ({
            ...current,
            licenseStatus,
            activated: licenseStatus.mode === 'active',
            authorizationReady: true,
          })),
        )
        .catch(() =>
          store.setState((current) => ({
            ...current,
            authorizationReady: true,
          })),
        );
    refresh();
    const timer = window.setInterval(refresh, 30_000);
    return () => window.clearInterval(timer);
  }, [store]);

  return (
    <AppStateStoreContext.Provider value={store}>
      {children}
    </AppStateStoreContext.Provider>
  );
}

export function useAppState(): AppStateValue {
  const store = useContext(AppStateStoreContext);
  if (!store) {
    throw new Error('useAppState 必须在 AppStateProvider 内使用');
  }
  const state = useStore(store);

  const activate = useCallback(
    async (serial?: string) => {
      if (!isTauriWindow()) {
        store.setState((current) => ({ ...current, activated: true }));
        return null;
      }
      if (!serial) throw new Error('请输入授权码');
      const licenseStatus = await activateLicense(serial);
      store.setState((current) => ({
        ...current,
        licenseStatus,
        activated: licenseStatus.mode === 'active',
      }));
      return licenseStatus;
    },
    [store],
  );
  const toggleService = useCallback(() => {
    const next = !store.state.serviceRunning;
    void runtimeSetMasterSwitch(next).then((result) => {
      if (result || !isTauriWindow()) {
        store.setState((current) => ({ ...current, serviceRunning: next }));
      }
    });
  }, [store]);
  const setServiceRunning = useCallback(
    (running: boolean) => {
      store.setState((current) => ({ ...current, serviceRunning: running }));
    },
    [store],
  );
  const setScenario = useCallback(
    (scenario: Scenario) => {
      store.setState((current) => ({ ...current, scenario }));
    },
    [store],
  );

  return {
    ...state,
    activate,
    toggleService,
    setServiceRunning,
    setScenario,
  };
}
