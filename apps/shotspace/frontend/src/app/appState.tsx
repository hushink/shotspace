import { createStore, type Store, useStore } from '@tanstack/react-store';
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useState,
} from 'react';
import { runtimeSetMasterSwitch } from './runtimeApi';
import type { Scenario } from './types';

interface AppStateSnapshot {
  activated: boolean;
  serviceRunning: boolean;
  scenario: Scenario;
}

interface AppStateValue extends AppStateSnapshot {
  activate: () => void;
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
      serviceRunning: true,
      scenario: initialScenario,
    }),
  );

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

  const activate = useCallback(() => {
    store.setState((current) => ({ ...current, activated: true }));
  }, [store]);
  const toggleService = useCallback(() => {
    let next = false;
    store.setState((current) => {
      next = !current.serviceRunning;
      return { ...current, serviceRunning: next };
    });
    void runtimeSetMasterSwitch(next);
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
