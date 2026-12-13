import { Box, chakra, Flex, Text } from '@chakra-ui/react';
import { CircleAlert, CircleCheck, Info, TriangleAlert, X } from 'lucide-react';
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
import type { ToastTone } from '../../app/types';

export type { ToastTone };

interface ToastItem {
  id: number;
  title: string;
  description: string;
  tone: ToastTone;
  action?: string;
  onAction?: () => void;
}

export interface ToastOptions {
  tone?: ToastTone;
  description?: string;
  action?: string;
  onAction?: () => void;
}

interface ToastApi {
  pushToast: (message: string, options?: ToastOptions) => void;
}

const ToastContext = createContext<ToastApi | null>(null);

const toneMeta: Record<
  ToastTone,
  { color: string; wash: string; label: string; icon: typeof CircleCheck }
> = {
  jade: {
    color: 'jade',
    wash: 'jadeWash',
    label: '成功',
    icon: CircleCheck,
  },
  red: {
    color: 'red',
    wash: 'redWash',
    label: '失败',
    icon: CircleAlert,
  },
  amber: {
    color: 'amber',
    wash: 'amberWash',
    label: '警告',
    icon: TriangleAlert,
  },
  blue: {
    color: 'blue',
    wash: 'blueWash',
    label: '提示',
    icon: Info,
  },
};

export function ToastCard({
  title,
  description,
  tone = 'jade',
  action,
  onAction,
  onClose,
  width = '460px',
}: {
  title: string;
  description?: string;
  tone?: ToastTone;
  action?: string;
  onAction?: () => void;
  onClose?: () => void;
  width?: string;
}) {
  const meta = toneMeta[tone];
  const Icon = meta.icon;
  return (
    <Flex
      role="status"
      data-tone={tone}
      align="stretch"
      width={width}
      maxW="calc(100vw - 44px)"
      minH="54px"
      bg="panel"
      borderWidth="1px"
      borderColor="line"
      boxShadow="0 18px 48px rgba(0,0,0,0.5)"
      overflow="hidden"
      pointerEvents="auto"
    >
      <Box width="3px" bg={meta.color} flexShrink={0} />
      <Flex align="center" gap="12px" flex="1" minW="0" px="14px" py="10px">
        <Flex
          role="img"
          aria-label={meta.label}
          boxSize="26px"
          borderRadius="full"
          borderWidth="1px"
          borderColor={meta.color}
          bg={meta.wash}
          align="center"
          justify="center"
          flexShrink={0}
        >
          <Icon size={13} color={`var(--chakra-colors-${meta.color})`} />
        </Flex>
        <Box flex="1" minW="0">
          <Text fontSize="12px" color="textMain" lineHeight="1.45">
            {title}
          </Text>
          {description ? (
            <Text fontSize="9.5px" color="textFaint" mt="2px" lineHeight="1.5">
              {description}
            </Text>
          ) : null}
        </Box>
        {action ? (
          <chakra.button
            type="button"
            flexShrink={0}
            px="6px"
            py="3px"
            bg="transparent"
            border="none"
            fontSize="10px"
            color={meta.color}
            cursor="pointer"
            whiteSpace="nowrap"
            _hover={{ textDecoration: 'underline' }}
            onClick={onAction}
          >
            {action}
          </chakra.button>
        ) : null}
        <chakra.button
          type="button"
          aria-label="关闭通知"
          flexShrink={0}
          display="flex"
          alignItems="center"
          justifyContent="center"
          boxSize="20px"
          bg="transparent"
          border="none"
          p="0"
          color="textFaint"
          cursor="pointer"
          _hover={{ color: 'textMain' }}
          onClick={onClose}
        >
          <X size={12} />
        </chakra.button>
      </Flex>
    </Flex>
  );
}

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const nextId = useRef(0);

  const dismiss = useCallback((id: number) => {
    setToasts((items) => items.filter((item) => item.id !== id));
  }, []);

  const pushToast = useCallback((message: string, options?: ToastOptions) => {
    const id = ++nextId.current;
    setToasts((items) => [
      ...items,
      {
        id,
        title: message,
        description: options?.description ?? '刚刚 · 自动保存',
        tone: options?.tone ?? 'jade',
        action: options?.action,
        onAction: options?.onAction,
      },
    ]);
  }, []);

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
        maxW="calc(100vw - 44px)"
        pointerEvents="none"
      >
        {toasts.map((toast) => (
          <ToastCard
            key={toast.id}
            title={toast.title}
            description={toast.description}
            tone={toast.tone}
            action={toast.action}
            onAction={toast.onAction}
            onClose={() => dismiss(toast.id)}
          />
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
