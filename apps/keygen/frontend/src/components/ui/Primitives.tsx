import {
  Box,
  chakra,
  Flex,
  Grid,
  type HTMLChakraProps,
  Text,
} from '@chakra-ui/react';
import type { ComponentProps, ReactNode } from 'react';
import { useEffect } from 'react';
import { useApp } from '../../app/AppContext';
import { icons } from './Icons';

const ButtonBase = chakra('button');
const LabelBase = chakra('label');
const InputBase = chakra('input');
const TextareaBase = chakra('textarea');

export type KButtonVariant =
  'primary' | 'secondary' | 'danger' | 'dangerGhost' | 'goldGhost';

export type KButtonProps = ComponentProps<typeof ButtonBase> & {
  variant?: KButtonVariant;
  size?: 'sm' | 'md';
};

const buttonStyles: Record<KButtonVariant, HTMLChakraProps<'button'>> = {
  primary: {
    bg: 'gold',
    color: '#16110A',
    _hover: { bg: '#D5B376' },
    _active: { bg: 'goldDim' },
  },
  secondary: {
    borderWidth: '1px',
    borderColor: 'line',
    color: 'textSub',
    bg: 'transparent',
    _hover: { borderColor: 'goldDim', color: 'textMain', bg: 'panelHi' },
  },
  danger: {
    bg: 'red',
    color: '#F6EAE2',
    _hover: { bg: '#D56A53' },
  },
  dangerGhost: {
    borderWidth: '1px',
    borderColor: 'line',
    color: 'red',
    bg: 'transparent',
    _hover: { borderColor: 'red', bg: 'redWash' },
  },
  goldGhost: {
    borderWidth: '1px',
    borderColor: 'goldDim',
    color: 'gold',
    bg: 'transparent',
    _hover: { bg: 'goldWash', borderColor: 'gold' },
  },
};

export function KButton({
  variant = 'secondary',
  size = 'md',
  children,
  ...props
}: KButtonProps) {
  return (
    <ButtonBase
      type="button"
      display="inline-flex"
      alignItems="center"
      justifyContent="center"
      gap="7px"
      borderRadius="1px"
      flexShrink={0}
      cursor="pointer"
      fontSize={size === 'sm' ? '11px' : '12.5px'}
      px={size === 'sm' ? '10px' : '16px'}
      py={size === 'sm' ? '5px' : '9px'}
      lineHeight="1.35"
      whiteSpace="nowrap"
      transition="background 120ms ease, border-color 120ms ease, color 120ms ease"
      _focusVisible={{ outline: '1px solid', outlineColor: 'gold' }}
      _disabled={{ opacity: 0.45, cursor: 'not-allowed' }}
      {...buttonStyles[variant]}
      {...props}
    >
      {children}
    </ButtonBase>
  );
}

export function Panel({
  children,
  ...props
}: HTMLChakraProps<'div'> & { children?: ReactNode }) {
  return (
    <Box bg="panel" borderWidth="1px" borderColor="line" minW="0" {...props}>
      {children}
    </Box>
  );
}

export interface SectionHeaderProps {
  title: string;
  subtitle?: string;
  children?: ReactNode;
  py?: string;
  px?: string;
}

export function SectionHeader({
  title,
  subtitle,
  children,
  py = '11px',
  px = '18px',
}: SectionHeaderProps) {
  return (
    <Flex
      align="center"
      gap="9px"
      px={px}
      py={py}
      borderBottomWidth="1px"
      borderColor="lineSoft"
      flexShrink={0}
      minW="0"
    >
      <Box width="2px" height="12px" bg="gold" flexShrink={0} />
      <Text fontSize="13px" color="textMain" whiteSpace="nowrap">
        {title}
      </Text>
      {subtitle ? (
        <Text
          fontFamily="mono"
          fontSize="10px"
          color="textFaint"
          letterSpacing="0.06em"
          truncate
        >
          {subtitle}
        </Text>
      ) : null}
      <Box flex="1" />
      {children}
    </Flex>
  );
}

export function PageHeader({
  eyebrow,
  title,
  description,
  actions,
  compact = false,
}: {
  eyebrow: string;
  title: string;
  description: string;
  actions?: ReactNode;
  compact?: boolean;
}) {
  return (
    <Flex
      width="full"
      justify="space-between"
      align="end"
      gap="20px"
      flexWrap="wrap"
      flexShrink={0}
    >
      <Box minW="0">
        <Text
          fontFamily="mono"
          fontSize="10px"
          color="gold"
          letterSpacing="0.2em"
        >
          {eyebrow}
        </Text>
        <Text
          as="h1"
          mt="9px"
          fontFamily="heading"
          fontSize={compact ? '26px' : '30px'}
          fontWeight="600"
          letterSpacing="1px"
          lineHeight="1.25"
          color="textMain"
          wordBreak="break-all"
        >
          {title}
        </Text>
        <Text mt="7px" fontSize="13px" color="textSub" lineHeight="1.5">
          {description}
        </Text>
      </Box>
      {actions ? (
        <Flex gap="9px" align="center" flexWrap="wrap">
          {actions}
        </Flex>
      ) : null}
    </Flex>
  );
}

export type StatTone = 'main' | 'gold' | 'jade' | 'amber' | 'red';

const statColors: Record<StatTone, string> = {
  main: 'textMain',
  gold: 'gold',
  jade: 'jade',
  amber: 'amber',
  red: 'red',
};

export interface StatItem {
  label: string;
  value: ReactNode;
  hint?: string;
  tone?: StatTone;
}

export function StatGrid({ items }: { items: StatItem[] }) {
  return (
    <Grid
      width="full"
      templateColumns={{
        base: 'repeat(2, minmax(0, 1fr))',
        md: `repeat(${items.length}, minmax(0, 1fr))`,
      }}
      gap="1px"
      bg="line"
      flexShrink={0}
    >
      {items.map((item) => (
        <Flex
          key={item.label}
          direction="column"
          gap="6px"
          px="18px"
          py="14px"
          minH="92px"
          bg="panel"
          minW="0"
        >
          <Text
            fontSize="10px"
            color="textFaint"
            letterSpacing="0.06em"
            truncate
          >
            {item.label}
          </Text>
          <Flex align="end" gap="8px" minW="0">
            <Text
              fontFamily="heading"
              fontSize="24px"
              fontWeight="500"
              lineHeight="1.1"
              color={statColors[item.tone ?? 'main']}
            >
              {item.value}
            </Text>
            {item.hint ? (
              <Text
                fontSize="9px"
                color="textFaint"
                pb="3px"
                whiteSpace="nowrap"
              >
                {item.hint}
              </Text>
            ) : null}
          </Flex>
        </Flex>
      ))}
    </Grid>
  );
}

export function TextInput({ ...props }: ComponentProps<typeof InputBase>) {
  return (
    <InputBase
      height="38px"
      width="full"
      bg="ink"
      borderWidth="1px"
      borderColor="line"
      borderRadius="1px"
      px="11px"
      fontSize="13px"
      color="textMain"
      _placeholder={{ color: 'textFaint' }}
      _hover={{ borderColor: 'goldDim' }}
      _focus={{
        outline: 'none',
        borderColor: 'gold',
      }}
      {...props}
    />
  );
}

export function TextArea({ ...props }: ComponentProps<typeof TextareaBase>) {
  return (
    <TextareaBase
      width="full"
      minH="68px"
      resize="vertical"
      bg="ink"
      borderWidth="1px"
      borderColor="line"
      borderRadius="1px"
      px="11px"
      py="9px"
      fontSize="12px"
      lineHeight="1.6"
      color="textMain"
      _placeholder={{ color: 'textFaint' }}
      _hover={{ borderColor: 'goldDim' }}
      _focus={{ outline: 'none', borderColor: 'gold' }}
      {...props}
    />
  );
}

export function Field({
  id,
  label,
  hint,
  children,
  flex,
}: {
  id: string;
  label: string;
  hint?: string;
  children: ReactNode;
  flex?: string | number;
}) {
  return (
    <Box flex={flex} minW="0">
      <Flex align="center" justify="space-between" gap="8px" mb="7px">
        <LabelBase
          htmlFor={id}
          fontSize="12px"
          color="textFaint"
          whiteSpace="nowrap"
        >
          {label}
        </LabelBase>
        {hint ? (
          <Text
            fontFamily="mono"
            fontSize="10px"
            color="textFaint"
            textAlign="right"
            truncate
          >
            {hint}
          </Text>
        ) : null}
      </Flex>
      {children}
    </Box>
  );
}

export function Segmented<T extends string>({
  options,
  value,
  onChange,
  ariaLabel,
}: {
  options: readonly T[];
  value: T;
  onChange: (value: T) => void;
  ariaLabel?: string;
}) {
  return (
    <Flex
      gap="1px"
      bg="line"
      borderWidth="1px"
      borderColor="line"
      role="group"
      aria-label={ariaLabel}
    >
      {options.map((option) => {
        const active = option === value;
        return (
          <Box
            as="button"
            key={option}
            flex="1"
            px="8px"
            py="6px"
            fontSize="10px"
            textAlign="center"
            bg={active ? 'goldWash' : 'panel'}
            color={active ? 'gold' : 'textSub'}
            borderWidth="1px"
            borderColor={active ? 'goldDim' : 'transparent'}
            _hover={{ color: active ? 'gold' : 'textMain' }}
            onClick={() => onChange(option)}
          >
            {option}
          </Box>
        );
      })}
    </Flex>
  );
}

export function Tag({
  children,
  tone = 'gold',
}: {
  children: ReactNode;
  tone?: 'gold' | 'faint' | 'jade' | 'amber' | 'red';
}) {
  const color =
    tone === 'gold'
      ? 'gold'
      : tone === 'jade'
        ? 'jade'
        : tone === 'amber'
          ? 'amber'
          : tone === 'red'
            ? 'red'
            : 'textFaint';
  return (
    <Flex
      px="8px"
      py="3px"
      borderWidth="1px"
      borderColor="line"
      color={color}
      fontSize="9px"
      fontFamily={tone === 'faint' ? 'body' : 'mono'}
      lineHeight="1.4"
      whiteSpace="nowrap"
    >
      {children}
    </Flex>
  );
}

export function statusColor(status: string): string {
  if (status === '在售中' || status === '在售') return 'jade';
  if (status === '即将到期') return 'amber';
  if (status === '已过期') return 'red';
  return 'textFaint';
}

export function Modal({
  title,
  tone = 'default',
  onClose,
  children,
  footer,
  width = '437px',
}: {
  title: string;
  tone?: 'default' | 'danger';
  onClose: () => void;
  children: ReactNode;
  footer: ReactNode;
  width?: string;
}) {
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    document.addEventListener('keydown', handleKeyDown);
    return () => document.removeEventListener('keydown', handleKeyDown);
  }, [onClose]);

  return (
    <Flex
      position="fixed"
      inset="0"
      zIndex="100"
      bg="rgba(0, 0, 0, 0.66)"
      align="center"
      justify="center"
      p="24px"
      onClick={onClose}
    >
      <Panel
        role="dialog"
        aria-modal="true"
        aria-label={title}
        width={width}
        maxW="calc(100vw - 32px)"
        borderColor={tone === 'danger' ? 'red' : 'line'}
        onClick={(event) => event.stopPropagation()}
      >
        <Flex
          align="center"
          gap="10px"
          px="18px"
          py="15px"
          borderBottomWidth="1px"
          borderColor="lineSoft"
        >
          <Flex
            boxSize="28px"
            align="center"
            justify="center"
            bg={tone === 'danger' ? 'redWash' : 'goldWash'}
            color={tone === 'danger' ? 'red' : 'gold'}
            flexShrink={0}
          >
            <icons.trash size={13} />
          </Flex>
          <Text as="h2" fontSize="13px" color="textMain">
            {title}
          </Text>
          <Box flex="1" />
          <Box
            as="button"
            aria-label="关闭弹窗"
            color="textFaint"
            _hover={{ color: 'textMain' }}
            onClick={onClose}
          >
            <icons.x size={13} />
          </Box>
        </Flex>
        <Box px="18px" py="16px">
          {children}
        </Box>
        <Flex
          align="center"
          justify="flex-end"
          gap="8px"
          px="18px"
          py="12px"
          borderTopWidth="1px"
          borderColor="lineSoft"
          bg="inkRaise"
        >
          {footer}
        </Flex>
      </Panel>
    </Flex>
  );
}

export function ToastStack() {
  const { state, dispatch } = useApp();
  const toast = state.toast;

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(
      () => dispatch({ type: 'DISMISS_TOAST' }),
      3800,
    );
    return () => window.clearTimeout(timer);
  }, [toast, dispatch]);

  if (!toast) return null;

  return (
    <Flex
      position="fixed"
      right="24px"
      bottom="24px"
      zIndex="120"
      role="status"
      align="center"
      gap="10px"
      px="16px"
      py="11px"
      bg="inkRaise"
      borderWidth="1px"
      borderColor={
        toast.tone === 'red'
          ? 'red'
          : toast.tone === 'jade'
            ? 'goldDim'
            : 'line'
      }
      boxShadow="0 18px 48px rgba(0,0,0,0.5)"
      maxW="420px"
    >
      <Box
        boxSize="5px"
        borderRadius="full"
        bg={toast.tone === 'red' ? 'red' : 'jade'}
        flexShrink={0}
      />
      <Text fontSize="14px" fontWeight="bold" color="textMain">
        {toast.message}
      </Text>
    </Flex>
  );
}

export function IconText({
  name,
  size = 12,
  color = 'textFaint',
}: {
  name: keyof typeof icons;
  size?: number;
  color?: string;
}) {
  const Component = icons[name];
  return <Component size={size} color={`var(--chakra-colors-${color})`} />;
}
