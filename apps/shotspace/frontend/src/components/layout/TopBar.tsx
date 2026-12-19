import { Box, chakra, Flex, Text } from '@chakra-ui/react';
import { Download } from 'lucide-react';
import {
  type PointerEvent as ReactPointerEvent,
  useEffect,
  useState,
} from 'react';
import type { Scenario, View } from '../../app/types';
import { runWindowAction } from '../../app/windowControls';
import { Brand } from './Brand';
import { WindowControls } from './WindowControls';

const NavButton = chakra('button');

const navItems: { label: string; view: View }[] = [
  { label: '工作台', view: 'workbench' },
  { label: '进图方案', view: 'plans' },
  { label: '地图模板', view: 'templates' },
  { label: '授权', view: 'authorization' },
];

function Clock() {
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  return (
    <Text
      fontFamily="mono"
      fontSize="11.5px"
      color="textSub"
      flexShrink={0}
      width="56px"
      lineHeight="16px"
      whiteSpace="nowrap"
    >
      {now.toLocaleTimeString('zh-CN', { hour12: false })}
    </Text>
  );
}

export function TopBar({
  activeView,
  onNavigate,
  serviceRunning,
  onToggleService,
  onScenarioChange,
}: {
  activeView: View;
  onNavigate: (view: View) => void;
  serviceRunning: boolean;
  onToggleService: () => void;
  onScenarioChange: (scenario: Scenario) => void;
}) {
  const isControl = (target: EventTarget | null) =>
    (target as HTMLElement | null)?.closest('button, input, textarea') != null;

  const handlePointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (isControl(event.target)) return;
    void runWindowAction('drag');
  };

  return (
    <Flex
      as="header"
      height={{ base: '50px', lg: '78px' }}
      px={{ base: '12px', lg: '36px' }}
      gap={{ base: '8px', lg: '34px' }}
      align="center"
      bg="ink"
      borderBottomWidth="1px"
      borderColor="lineSoft"
      flexShrink={0}
      userSelect="none"
      position="relative"
      zIndex="10"
      onPointerDown={handlePointerDown}
    >
      <Brand />

      <Box width="1px" height="22px" bg="line" flexShrink={0} />

      <Flex
        as="nav"
        aria-label="主导航"
        gap={{ base: '10px', lg: '26px' }}
        align="center"
        flexShrink={0}
      >
        {navItems.map((item) => {
          const active = activeView === item.view;
          return (
            <NavButton
              key={item.view}
              type="button"
              display="flex"
              flexDirection="column"
              gap="7px"
              alignItems="center"
              flexShrink={0}
              height="29px"
              cursor="pointer"
              onClick={() => onNavigate(item.view)}
            >
              <Text
                fontSize={{ base: '14px', lg: '15.5px' }}
                lineHeight="20px"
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
        align="center"
        gap={{ base: '0', lg: '12px' }}
        flexShrink={0}
        width={{ base: '122px', lg: '247px' }}
        height="32px"
      >
        <Flex
          align="center"
          gap="6px"
          width="113px"
          flexShrink={0}
          display={{ base: 'none', lg: 'flex' }}
        >
          <Box
            boxSize="5px"
            borderRadius="full"
            bg={serviceRunning ? 'jade' : 'amber'}
          />
          <Text fontSize="11px" color="textSub" whiteSpace="nowrap">
            自动接管服务
          </Text>
          <Text
            data-testid="service-state"
            fontFamily="body"
            fontSize="10px"
            color={serviceRunning ? 'jade' : 'amber'}
            whiteSpace="nowrap"
          >
            {serviceRunning ? '运行中' : '待启用'}
          </Text>
        </Flex>
        <chakra.button
          type="button"
          role="switch"
          aria-label="自动接管服务"
          aria-checked={serviceRunning}
          title="自动接管服务（急停热键 Ctrl+Alt+F12）"
          onClick={onToggleService}
          display="flex"
          alignItems="center"
          justifyContent="space-between"
          width="122px"
          height="32px"
          px="9px"
          bg={serviceRunning ? 'jadeWash' : 'goldWash'}
          borderWidth="1px"
          borderColor={serviceRunning ? 'jade' : 'goldDim'}
          borderRadius="3px"
          cursor="pointer"
          flexShrink={0}
          _hover={{ borderColor: serviceRunning ? 'jade' : 'gold' }}
        >
          <Text
            fontSize="13px"
            fontWeight="600"
            color={serviceRunning ? 'jade' : 'gold'}
            whiteSpace="nowrap"
          >
            {serviceRunning ? '停止服务' : '启动服务'}
          </Text>
          <Flex
            align="center"
            justify={serviceRunning ? 'flex-end' : 'flex-start'}
            width="32px"
            height="18px"
            p="2px"
            bg={serviceRunning ? 'jade' : 'line'}
            borderRadius="full"
            flexShrink={0}
          >
            <Box
              boxSize="14px"
              borderRadius="full"
              bg={serviceRunning ? 'jadeWash' : 'textFaint'}
              transition="background 120ms ease"
            />
          </Flex>
        </chakra.button>
      </Flex>

      <chakra.button
        type="button"
        display="flex"
        alignItems="center"
        gap="6px"
        height="25px"
        width={{ base: '28px', lg: '111px' }}
        px={{ base: '0', lg: '10px' }}
        justifyContent="center"
        bg="goldWash"
        borderWidth="1px"
        borderColor="goldDim"
        borderRadius="2px"
        cursor="pointer"
        flexShrink={0}
        onClick={() => onScenarioChange('update')}
        aria-label="查看更新"
        title="查看更新"
      >
        <Download size={12} color="var(--chakra-colors-gold)" />
        <Text
          display={{ base: 'none', lg: 'block' }}
          fontSize="10.5px"
          color="gold"
          whiteSpace="nowrap"
        >
          可更新
        </Text>
        <Text
          display={{ base: 'none', lg: 'block' }}
          fontFamily="mono"
          fontSize="9.5px"
          color="goldDim"
        >
          v1.5.0
        </Text>
      </chakra.button>

      <Box
        width="1px"
        height="18px"
        bg="line"
        flexShrink={0}
        display={{ base: 'none', lg: 'block' }}
      />

      <Text
        fontFamily="mono"
        fontSize="10px"
        color="textFaint"
        flexShrink={0}
        width="62px"
        whiteSpace="nowrap"
        display={{ base: 'none', lg: 'block' }}
      >
        WIN10 X64
      </Text>

      <Box display={{ base: 'none', lg: 'block' }}>
        <Clock />
      </Box>

      <WindowControls />
    </Flex>
  );
}
