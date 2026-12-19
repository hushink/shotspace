import { Box, chakra, Flex, Text } from '@chakra-ui/react';
import {
  type ReactNode,
  type PointerEvent as ReactPointerEvent,
  useEffect,
  useState,
} from 'react';
import { useApp } from '../../app/AppContext';
import type { Route } from '../../app/types';
import { runWindowAction } from '../../app/windowControls';
import { icons } from '../ui/Icons';

const NavButton = chakra('button');

const navItems: { label: string; route: Route; section: string }[] = [
  { label: '概览', route: 'overview', section: 'overview' },
  { label: '生成密钥', route: 'generate', section: 'generate' },
  { label: '密钥管理', route: 'keys', section: 'keys' },
  { label: '客户管理', route: 'customers', section: 'customers' },
];

function activeSection(route: Route): string {
  if (route === 'keyDetail') return 'keys';
  if (route.startsWith('customer')) return 'customers';
  return route;
}

function Clock() {
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  return (
    <Text fontFamily="mono" fontSize="11px" color="textSub">
      {now.toLocaleTimeString('zh-CN', { hour12: false })}
    </Text>
  );
}

function WindowButton({
  label,
  onClick,
  children,
}: {
  label: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <chakra.button
      aria-label={label}
      boxSize="26px"
      display="flex"
      alignItems="center"
      justifyContent="center"
      color="textFaint"
      borderRadius="1px"
      _hover={{ color: 'textMain', bg: 'panelHi' }}
      onClick={onClick}
    >
      {children}
    </chakra.button>
  );
}

export function TopBar() {
  const { state, dispatch } = useApp();
  const section = activeSection(state.route);

  const handlePointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if ((event.target as HTMLElement).closest('button, input, textarea'))
      return;
    void runWindowAction('drag');
  };

  return (
    <Flex
      as="header"
      height="64px"
      px={{ base: '14px', md: '20px' }}
      gap={{ base: '12px', md: '18px' }}
      align="center"
      borderBottomWidth="1px"
      borderColor="lineSoft"
      bg="ink"
      flexShrink={0}
      userSelect="none"
      onPointerDown={handlePointerDown}
    >
      <Flex gap="10px" align="center" flexShrink={0}>
        <Flex
          boxSize="34px"
          borderWidth="1px"
          borderColor="goldDim"
          align="center"
          justify="center"
        >
          <Text
            fontFamily="heading"
            fontSize="21px"
            fontWeight="600"
            color="gold"
          >
            钥
          </Text>
        </Flex>
        <Flex direction="column" gap="3px">
          <Text
            fontFamily="heading"
            fontSize="15px"
            fontWeight="600"
            letterSpacing="2px"
            color="textMain"
          >
            密钥中心
          </Text>
          <Text
            fontFamily="mono"
            fontSize="8.5px"
            letterSpacing="2px"
            color="textFaint"
          >
            LEGEND KEYGEN
          </Text>
        </Flex>
      </Flex>

      <Box width="1px" height="22px" bg="line" flexShrink={0} />

      <Flex
        as="nav"
        aria-label="主导航"
        gap={{ base: '10px', md: '18px' }}
        align="center"
        flexShrink={0}
        minW="0"
      >
        {navItems.map((item) => {
          const active = section === item.section;
          return (
            <NavButton
              key={item.route}
              display="flex"
              flexDirection="column"
              gap="7px"
              alignItems="center"
              flexShrink={0}
              cursor="pointer"
              onClick={() => dispatch({ type: 'NAVIGATE', route: item.route })}
            >
              <Text
                fontSize="14px"
                color={active ? 'gold' : 'textSub'}
                _hover={{ color: active ? 'gold' : 'textMain' }}
                whiteSpace="nowrap"
              >
                {item.label}
              </Text>
              <Box
                width={active ? '18px' : '0'}
                height="2px"
                bg={active ? 'gold' : 'transparent'}
              />
            </NavButton>
          );
        })}
      </Flex>

      <Box flex="1" minW="0" />

      <Flex
        gap="8px"
        align="center"
        display={{ base: 'none', xl: 'flex' }}
        flexShrink={0}
      >
        <Box boxSize="5px" borderRadius="full" bg="jade" />
        <Text fontFamily="mono" fontSize="9.5px" color="textSub">
          本地签发 · 无需联网
        </Text>
      </Flex>

      <Box
        width="1px"
        height="18px"
        bg="line"
        display={{ base: 'none', xl: 'block' }}
        flexShrink={0}
      />

      <Box display={{ base: 'none', lg: 'block' }}>
        <Clock />
      </Box>

      <Flex gap="4px" align="center" flexShrink={0}>
        <WindowButton
          label="最小化"
          onClick={() => void runWindowAction('minimize')}
        >
          <icons.minus size={12} />
        </WindowButton>
        <WindowButton
          label="最大化"
          onClick={() => void runWindowAction('toggle-maximize')}
        >
          <icons.square size={12} />
        </WindowButton>
        <WindowButton
          label="关闭窗口"
          onClick={() => void runWindowAction('close')}
        >
          <icons.x size={12} />
        </WindowButton>
      </Flex>
    </Flex>
  );
}
