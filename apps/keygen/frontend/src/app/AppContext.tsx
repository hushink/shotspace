import {
  createContext,
  type Dispatch,
  type ReactNode,
  useContext,
  useEffect,
  useReducer,
  useRef,
} from 'react';
import {
  type AppAction,
  type AppState,
  appReducer,
  initialState,
} from './appState';
import { isDesktop, loadStore, saveStore } from './backend';

interface AppContextValue {
  state: AppState;
  dispatch: Dispatch<AppAction>;
}

const AppContext = createContext<AppContextValue | null>(null);

export function AppProvider({
  children,
  initialState: providedState,
}: {
  children: ReactNode;
  initialState?: AppState;
}) {
  const desktop = isDesktop();
  const [state, dispatch] = useReducer(
    appReducer,
    providedState ??
      (desktop
        ? {
            ...initialState,
            generation: {
              ...initialState.generation,
              start: '',
              end: '',
              machine: '',
              customerId: '',
              note: '',
            },
            lastGenerated: null,
          }
        : initialState),
  );
  const hydrated = useRef(!desktop);

  useEffect(() => {
    if (!desktop) return;
    let active = true;

    loadStore()
      .then((snapshot) => {
        if (!active || !snapshot) return;
        dispatch({ type: 'HYDRATE', snapshot });
        hydrated.current = true;
      })
      .catch((error) => {
        if (!active) return;
        dispatch({
          type: 'SHOW_TOAST',
          message: `密钥库读取失败：${String(error)}`,
          tone: 'red',
        });
      });

    return () => {
      active = false;
    };
  }, [desktop]);

  useEffect(() => {
    if (!desktop || !hydrated.current) return;

    const timer = window.setTimeout(() => {
      saveStore({
        customers: state.customers,
        keys: state.keys,
      }).catch((error) => {
        dispatch({
          type: 'SHOW_TOAST',
          message: `密钥库保存失败：${String(error)}`,
          tone: 'red',
        });
      });
    }, 200);

    return () => window.clearTimeout(timer);
  }, [desktop, state.customers, state.keys]);

  return (
    <AppContext.Provider value={{ state, dispatch }}>
      {children}
    </AppContext.Provider>
  );
}

export function useApp(): AppContextValue {
  const value = useContext(AppContext);
  if (!value) {
    throw new Error('useApp must be used inside AppProvider');
  }
  return value;
}
