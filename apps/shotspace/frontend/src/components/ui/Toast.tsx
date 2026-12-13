import { Box, Flex, Text } from '@chakra-ui/react';
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';

export type ToastTone = 'jade' | 'red' | 'amber';

interface ToastItem {
  id: number;
  message: string;
  time: string;
  tone: ToastTone;
  action?: string;
}

interface ToastApi {
  pushToast: (
    message: string,
    options?: { tone?: ToastTone; action?: string },
  ) => void;
}

const ToastContext = createContext<ToastApi | null>(null);

const toneColor: Record<ToastTone, string> = {
  jade: 'jade',
  red: 'red',
  amber: 'amber',
};

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const nextId = useRef(0);

  const pushToast = useCallback(
    (message: string, options?: { tone?: ToastTone; action?: string }) => {
      const id = ++nextId.current;
      setToasts((items) => [
        ...items,
        {
          id,
          message,
          time: '刚刚 · 自动保存',
          tone: options?.tone ?? 'jade',
          action: options?.action,
        },
      ]);
    },
    [],
  );

  useEffect(() => {
    if (!toasts.length) return;
    const timers = toasts.map((toast) =>
      window.setTimeout(() => {
        setToasts((items) => items.filter((item) => item.id !== toast.id));
      }, 4200),
    );
    return () => {
      for (const timer of timers) {
        window.clearTimeout(timer);
      }
    };
  }, [toasts]);

  const api = useMemo(() => ({ pushToast }), [pushToast]);

  return (
    <ToastContext.Provider value={api}>
      {children}
      <Flex
        position="fixed"
        right="22px"
        bottom="22px"
        zIndex="120"
        direction="column"
        gap="8px"
        maxW="430px"
        pointerEvents="none"
      >
        {toasts.map((toast) => (
          <Flex
            key={toast.id}
            role="status"
            align="flex-start"
            gap="10px"
            px="14px"
            py="10px"
            bg="inkRaise"
            borderWidth="1px"
            borderColor={toneColor[toast.tone]}
            boxShadow="0 18px 48px rgba(0,0,0,0.5)"
            pointerEvents="auto"
          >
            <Box
              boxSize="5px"
              mt="5px"
              borderRadius="full"
              bg={toneColor[toast.tone]}
              flexShrink={0}
            />
            <Box minW="0">
              <Text fontSize="10px" color="textMain" lineHeight="1.6">
                {toast.message}
              </Text>
              <Flex align="center" gap="10px" mt="3px">
                <Text fontSize="8.5px" color="textFaint">
                  {toast.time}
                </Text>
                {toast.action ? (
                  <Text
                    fontSize="8.5px"
                    color="gold"
                    cursor="pointer"
                    whiteSpace="nowrap"
                  >
                    {toast.action}
                  </Text>
                ) : null}
              </Flex>
            </Box>
          </Flex>
        ))}
      </Flex>
    </ToastContext.Provider>
  );
}

export function useToast(): ToastApi {
  const context = useContext(ToastContext);
  if (!context) {
    throw new Error('useToast 必须在 ToastProvider 内使用');
  }
  return context;
}
