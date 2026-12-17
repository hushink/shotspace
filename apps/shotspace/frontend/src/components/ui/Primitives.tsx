import {
  Box,
  chakra,
  Flex,
  type HTMLChakraProps,
  Input,
  Text,
} from '@chakra-ui/react';
import { type ComponentProps, type ReactNode, useEffect } from 'react';
import type { InstanceStatus } from '../../app/types';

const ButtonBase = chakra('button');
const SelectBase = chakra('select');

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

export function GoldRule({ height = '12px' }: { height?: string }) {
  return <Box width="2px" height={height} bg="gold" flexShrink={0} />;
}

export function Dot({
  tone = 'gold',
  size = '5px',
}: {
  tone?: 'gold' | 'jade' | 'amber' | 'red' | 'faint';
  size?: string;
}) {
  const color = tone === 'faint' ? 'textFaint' : tone;
  return <Box boxSize={size} borderRadius="full" bg={color} flexShrink={0} />;
}

export function Eyebrow({
  children,
  ...props
}: HTMLChakraProps<'div'> & { children?: ReactNode }) {
  return (
    <Text
      as="div"
      fontFamily="body"
      fontSize="10px"
      letterSpacing="1.8px"
      color="gold"
      lineHeight="14px"
      {...props}
    >
      {children}
    </Text>
  );
}

export function SectionHeader({
  title,
  meta,
  action,
  compact = false,
}: {
  title: string;
  meta?: string;
  action?: ReactNode;
  compact?: boolean;
}) {
  return (
    <Flex
      align="center"
      gap="10px"
      px={compact ? '11px' : '16px'}
      minH={compact ? '37px' : '39px'}
      minW="0"
    >
      <GoldRule height={compact ? '11px' : '12px'} />
      <Text
        fontSize={compact ? '11.5px' : '12px'}
        color="textMain"
        whiteSpace="nowrap"
        lineHeight="17px"
      >
        {title}
      </Text>
      {meta ? (
        <Text fontSize="9px" color="textFaint" whiteSpace="nowrap" truncate>
          {meta}
        </Text>
      ) : null}
      <Box flex="1" />
      {action}
    </Flex>
  );
}

export type TagTone = 'neutral' | 'gold' | 'jade' | 'amber' | 'red' | 'dark';

const tagTones: Record<TagTone, HTMLChakraProps<'span'>> = {
  neutral: { bg: 'transparent', borderColor: 'lineSoft', color: 'textSub' },
  gold: { bg: 'goldWash', borderColor: 'goldDim', color: 'gold' },
  jade: { bg: 'jadeWash', borderColor: 'jade', color: 'jade' },
  amber: { bg: 'amberWash', borderColor: 'amber', color: 'amber' },
  red: { bg: 'redWash', borderColor: 'red', color: 'red' },
  dark: { bg: 'ink', borderColor: 'line', color: 'textSub' },
};

export function Tag({
  children,
  tone = 'neutral',
  ...props
}: {
  children: ReactNode;
  tone?: TagTone;
} & HTMLChakraProps<'span'>) {
  return (
    <Box
      as="span"
      display="inline-flex"
      alignItems="center"
      borderWidth="1px"
      borderRadius="1px"
      px="7px"
      py="2px"
      fontFamily="body"
      fontSize="8.5px"
      lineHeight="1.35"
      whiteSpace="nowrap"
      flexShrink={0}
      {...tagTones[tone]}
      {...props}
    >
      {children}
    </Box>
  );
}

const statusTone: Record<InstanceStatus, string> = {
  running: 'jade',
  waiting: 'amber',
  abnormal: 'red',
};

export function StatusDot({
  status,
  size = '5px',
}: {
  status: InstanceStatus;
  size?: string;
}) {
  return <Box boxSize={size} borderRadius="full" bg={statusTone[status]} />;
}

export type KButtonVariant =
  'primary' | 'secondary' | 'ghost' | 'danger' | 'goldGhost';
export type KButtonSize = 'xs' | 'sm' | 'md' | 'lg' | 'xl' | 'hero';

const buttonVariants: Record<KButtonVariant, HTMLChakraProps<'button'>> = {
  primary: {
    bg: 'gold',
    color: '#16110A',
    borderWidth: '1px',
    borderColor: 'gold',
    _hover: { bg: '#D5B376', borderColor: '#D5B376' },
    _active: { bg: 'goldDim' },
  },
  secondary: {
    bg: 'transparent',
    color: 'textSub',
    borderWidth: '1px',
    borderColor: 'line',
    _hover: { borderColor: 'goldDim', color: 'textMain', bg: 'panelHi' },
  },
  ghost: {
    bg: 'transparent',
    color: 'textSub',
    borderWidth: '1px',
    borderColor: 'transparent',
    _hover: { color: 'textMain', bg: 'panelHi' },
  },
  goldGhost: {
    bg: 'transparent',
    color: 'gold',
    borderWidth: '1px',
    borderColor: 'goldDim',
    _hover: { bg: 'goldWash' },
  },
  danger: {
    bg: 'red',
    color: '#F6EAE2',
    borderWidth: '1px',
    borderColor: 'red',
    _hover: { bg: '#D56A53' },
  },
};

const buttonSizes: Record<
  KButtonSize,
  { fontSize: string; px: string; py: string; height?: string }
> = {
  xs: { fontSize: '9.5px', px: '8px', py: '3px', height: '22px' },
  sm: { fontSize: '10.5px', px: '12px', py: '5px', height: '27px' },
  md: { fontSize: '11px', px: '13px', py: '7px', height: '32px' },
  lg: { fontSize: '11.5px', px: '14px', py: '8px', height: '35px' },
  xl: { fontSize: '11.5px', px: '16px', py: '8px', height: '37px' },
  hero: { fontSize: '14px', px: '16px', py: '16px', height: '52px' },
};

export function KButton({
  variant = 'secondary',
  size = 'md',
  children,
  ...props
}: ComponentProps<typeof ButtonBase> & {
  variant?: KButtonVariant;
  size?: KButtonSize;
}) {
  const sizing = buttonSizes[size];
  return (
    <ButtonBase
      type="button"
      display="inline-flex"
      alignItems="center"
      justifyContent="center"
      gap="6px"
      borderRadius="1px"
      flexShrink={0}
      cursor="pointer"
      height={sizing.height}
      fontSize={sizing.fontSize}
      px={sizing.px}
      py={sizing.py}
      lineHeight="1.35"
      whiteSpace="nowrap"
      transition="background 120ms ease, border-color 120ms ease, color 120ms ease"
      _focusVisible={{ outline: '1px solid', outlineColor: 'gold' }}
      _disabled={{ opacity: 0.45, cursor: 'not-allowed' }}
      {...buttonVariants[variant]}
      {...props}
    >
      {children}
    </ButtonBase>
  );
}

export function MonoText({
  children,
  ...props
}: HTMLChakraProps<'span'> & { children?: ReactNode }) {
  return (
    <Text as="span" fontFamily="mono" {...props}>
      {children}
    </Text>
  );
}

export function StatPair({
  label,
  value,
  accent = false,
}: {
  label: string;
  value: string;
  accent?: boolean;
}) {
  return (
    <Box minW="0">
      <Text fontSize="9.5px" color="textFaint" lineHeight="14px" truncate>
        {label}
      </Text>
      <Text
        fontFamily={accent ? 'mono' : 'body'}
        fontSize="11px"
        color={accent ? 'gold' : 'textMain'}
        mt="3px"
        lineHeight="16px"
        truncate
      >
        {value}
      </Text>
    </Box>
  );
}

export function ProgressBar({
  value,
  max = 100,
  tone = 'gold',
  height = '3px',
}: {
  value: number;
  max?: number;
  tone?: 'gold' | 'jade' | 'amber' | 'red';
  height?: string;
}) {
  const percent = Math.max(0, Math.min(100, (value / Math.max(1, max)) * 100));
  return (
    <Box height={height} bg="line" width="full" overflow="hidden">
      <Box height="full" width={`${percent}%`} bg={tone} />
    </Box>
  );
}

export function PageHeader({
  path,
  title,
  note,
  subtitle,
  actions,
  titleSize = '30px',
  titleLineHeight = '43px',
}: {
  path: string;
  title: string;
  note?: string;
  subtitle?: string;
  actions?: ReactNode;
  titleSize?: string;
  titleLineHeight?: string;
}) {
  return (
    <Flex
      width="full"
      minH={{ base: 'auto', lg: '92px' }}
      justify="space-between"
      align={{ base: 'center', lg: 'flex-end' }}
      gap={{ base: '6px 12px', lg: '18px' }}
      flexShrink={0}
      flexWrap={{ base: 'wrap', lg: 'nowrap' }}
    >
      <Box minW="0" flex={{ base: '1 1 auto', lg: 'initial' }}>
        <Eyebrow display={{ base: 'none', lg: 'block' }}>{path}</Eyebrow>
        <Flex
          align="flex-end"
          gap="12px"
          mt={{ base: '5px', lg: '9px' }}
          minW="0"
        >
          <Text
            as="h1"
            fontFamily="heading"
            fontSize={{ base: '20px', lg: titleSize }}
            fontWeight="600"
            color="textMain"
            letterSpacing="0.5px"
            lineHeight={{ base: '28px', lg: titleLineHeight }}
            whiteSpace="nowrap"
            truncate
          >
            {title}
          </Text>
          {note ? (
            <Text
              fontSize="10px"
              color="textFaint"
              pb={{ base: '2px', lg: '6px' }}
              whiteSpace="nowrap"
            >
              {note}
            </Text>
          ) : null}
        </Flex>
        {subtitle ? (
          <Text
            fontSize={{ base: '10px', lg: '12px' }}
            color="textSub"
            mt={{ base: '2px', lg: '9px' }}
            lineHeight="17px"
            truncate
          >
            {subtitle}
          </Text>
        ) : null}
      </Box>
      {actions ? (
        <Flex
          gap={{ base: '6px', lg: '9px' }}
          align="center"
          flexShrink={0}
          flexWrap="wrap"
          pb={{ base: '0', lg: '3px' }}
        >
          {actions}
        </Flex>
      ) : null}
    </Flex>
  );
}

export function Segmented<T extends string>({
  options,
  value,
  onChange,
  ariaLabel,
}: {
  options: readonly { value: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
  ariaLabel?: string;
}) {
  return (
    <Flex
      gap="0"
      bg="ink"
      borderWidth="1px"
      borderColor="line"
      p="2px"
      role="group"
      aria-label={ariaLabel}
    >
      {options.map((option) => {
        const active = option.value === value;
        return (
          <ButtonBase
            type="button"
            key={option.value}
            flex="1"
            px="10px"
            height="26px"
            fontSize="10px"
            textAlign="center"
            bg={active ? 'goldWash' : 'transparent'}
            color={active ? 'gold' : 'textFaint'}
            borderWidth="1px"
            borderColor={active ? 'goldDim' : 'transparent'}
            cursor="pointer"
            whiteSpace="nowrap"
            _hover={{ color: active ? 'gold' : 'textMain' }}
            onClick={() => onChange(option.value)}
          >
            {option.label}
          </ButtonBase>
        );
      })}
    </Flex>
  );
}

export function TextField({
  label,
  hint,
  ...props
}: ComponentProps<typeof Input> & { label: string; hint?: string }) {
  return (
    <Box minW="0">
      <Flex justify="space-between" align="center" gap="8px" mb="6px">
        <Text fontSize="10.5px" color="textFaint" whiteSpace="nowrap">
          {label}
        </Text>
        {hint ? (
          <MonoText fontSize="9px" color="textFaint" textAlign="right" truncate>
            {hint}
          </MonoText>
        ) : null}
      </Flex>
      <Input
        aria-label={label}
        height="38px"
        bg="ink"
        borderWidth="1px"
        borderColor="line"
        borderRadius="0"
        px="12px"
        fontFamily="body"
        fontSize="11.5px"
        color="textMain"
        _placeholder={{ color: 'textFaint' }}
        _hover={{ borderColor: 'goldDim' }}
        _focus={{ outline: 'none', borderColor: 'gold', boxShadow: 'none' }}
        {...props}
      />
    </Box>
  );
}

export function SelectField({
  label,
  options,
  ...props
}: ComponentProps<typeof SelectBase> & {
  label: string;
  options: readonly string[];
}) {
  return (
    <Box minW="0">
      <Text fontSize="10.5px" color="textFaint" mb="6px">
        {label}
      </Text>
      <SelectBase
        aria-label={label}
        height="38px"
        width="full"
        bg="ink"
        borderWidth="1px"
        borderColor="line"
        borderRadius="0"
        px="12px"
        fontFamily="body"
        fontSize="11.5px"
        color="textMain"
        _focus={{ outline: 'none', borderColor: 'gold' }}
        {...props}
      >
        {options.map((option) => (
          <option key={option} value={option}>
            {option}
          </option>
        ))}
      </SelectBase>
    </Box>
  );
}

export function Switch({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
}) {
  return (
    <chakra.button
      type="button"
      role="switch"
      aria-label={label}
      aria-checked={checked}
      onClick={() => onChange(!checked)}
      display="inline-flex"
      alignItems="center"
      justifyContent={checked ? 'flex-end' : 'flex-start'}
      width="30px"
      height="16px"
      p="2px"
      bg={checked ? 'gold' : 'line'}
      borderRadius="8px"
      cursor="pointer"
      flexShrink={0}
      transition="background 120ms ease"
    >
      <Box
        boxSize="12px"
        borderRadius="full"
        bg={checked ? '#16110A' : 'textFaint'}
        transition="background 120ms ease"
      />
    </chakra.button>
  );
}

export function SwitchRow({
  label,
  checked,
  onCheckedChange,
  hint,
}: {
  label: string;
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  hint?: string;
}) {
  return (
    <Flex justify="space-between" align="center" gap="14px">
      <Box minW="0">
        <Text fontSize="10.5px" color="textMain">
          {label}
        </Text>
        {hint ? (
          <Text fontSize="9px" color="textFaint" mt="2px">
            {hint}
          </Text>
        ) : null}
      </Box>
      <Switch checked={checked} onChange={onCheckedChange} label={label} />
    </Flex>
  );
}

export function Modal({
  title,
  eyebrow,
  tone = 'default',
  onClose,
  children,
  footer,
  width = '660px',
  bodyPadding = '16px 20px',
  showClose = true,
}: {
  title: string;
  eyebrow?: string;
  tone?: 'default' | 'danger';
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  width?: string;
  bodyPadding?: string;
  showClose?: boolean;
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
      bg="#070908B8"
      align="center"
      justify="center"
      p="20px"
      onClick={onClose}
    >
      <Panel
        role="dialog"
        aria-modal="true"
        aria-label={title}
        width={width}
        maxW="calc(100vw - 32px)"
        maxH="calc(100vh - 40px)"
        display="flex"
        flexDirection="column"
        borderColor={tone === 'danger' ? 'red' : 'line'}
        onClick={(event) => event.stopPropagation()}
      >
        <Flex
          align="center"
          gap="10px"
          height="50px"
          px="20px"
          borderBottomWidth="1px"
          borderColor="lineSoft"
          flexShrink={0}
        >
          <GoldRule height="14px" />
          <Text
            fontFamily="body"
            fontSize="13.5px"
            color={tone === 'danger' ? 'red' : 'textMain'}
            whiteSpace="nowrap"
          >
            {title}
          </Text>
          <Box flex="1" />
          {eyebrow ? (
            <MonoText fontSize="9px" color="textFaint" whiteSpace="nowrap">
              {eyebrow}
            </MonoText>
          ) : null}
          {showClose ? (
            <chakra.button
              type="button"
              aria-label="关闭弹窗"
              color="textFaint"
              fontSize="15px"
              lineHeight="1"
              _hover={{ color: 'textMain' }}
              onClick={onClose}
            >
              ×
            </chakra.button>
          ) : null}
        </Flex>
        <Box p={bodyPadding} overflowY="auto" flex="1">
          {children}
        </Box>
        {footer ? (
          <Flex
            align="center"
            justify="flex-end"
            gap="10px"
            px="20px"
            minH="61px"
            borderTopWidth="1px"
            borderColor="lineSoft"
            bg="inkRaise"
            flexShrink={0}
          >
            {footer}
          </Flex>
        ) : null}
      </Panel>
    </Flex>
  );
}
