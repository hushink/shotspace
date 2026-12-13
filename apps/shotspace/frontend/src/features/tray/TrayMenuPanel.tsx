import { Box, chakra, Flex, Text } from '@chakra-ui/react';
import type { TrayMenuAction, TrayMenuState } from '../../app/tray';

const rows: { action: TrayMenuAction; label: string; height: number }[] = [
  { action: 'open', label: '打开工作台', height: 35 },
  { action: 'start', label: '全部开始', height: 33 },
  { action: 'pause', label: '全部暂停', height: 33 },
  { action: 'stop', label: '停止全部', height: 33 },
  { action: 'license', label: '授权管理', height: 30 },
  { action: 'about', label: '关于', height: 30 },
  { action: 'quit', label: '退出传奇助手', height: 38 },
];

const actionGroups: TrayMenuAction[][] = [
  ['open', 'start', 'pause', 'stop'],
  ['license', 'about'],
  ['quit'],
];

function isEnabled(action: TrayMenuAction, activated: boolean) {
  if (activated) return true;
  return action === 'license' || action === 'about' || action === 'quit';
}

function rowColor(action: TrayMenuAction, activated: boolean) {
  if (!isEnabled(action, activated)) return 'textFaint';
  if (action === 'open') return 'gold';
  if (action === 'stop' || action === 'quit') return 'red';
  if (action === 'license' && !activated) return 'gold';
  return 'textSub';
}

export function TrayMenuPanel({
  state,
  onAction,
}: {
  state: TrayMenuState;
  onAction: (action: TrayMenuAction) => void;
}) {
  const counts = `${state.running} 运行 · ${state.waiting} 待运行 · ${state.error} 异常`;
  return (
    <Flex
      role="menu"
      aria-label="系统托盘菜单"
      direction="column"
      width="320px"
      height="302px"
      bg="panel"
      borderWidth="1px"
      borderColor="line"
      flexShrink={0}
      overflow="hidden"
      userSelect="none"
    >
      <Flex
        height="66px"
        px="18px"
        gap="10px"
        align="center"
        borderBottomWidth="1px"
        borderColor="lineSoft"
        flexShrink={0}
      >
        <Flex
          boxSize="30px"
          borderWidth="1px"
          borderColor="goldDim"
          bg="ink"
          align="center"
          justify="center"
          flexShrink={0}
        >
          <Text
            fontFamily="heading"
            fontSize="15px"
            fontWeight="600"
            color="gold"
          >
            传
          </Text>
        </Flex>
        <Box minW="0" flex="1">
          <Text fontSize="12px" color="textMain" lineHeight="17px">
            传奇助手
          </Text>
          <Text fontSize="9px" color="textFaint" lineHeight="12px" mt="3px">
            v{state.version} · {state.activated ? counts : '未激活'}
          </Text>
        </Box>
        {!state.activated ? (
          <Flex
            height="18px"
            px="6px"
            align="center"
            borderWidth="1px"
            borderColor="goldDim"
            flexShrink={0}
          >
            <Text fontSize="8.5px" color="textFaint">
              未激活
            </Text>
          </Flex>
        ) : null}
      </Flex>

      {actionGroups.map((group, groupIndex) => (
        <Box key={group.join('-')} flexShrink={0}>
          {group.map((action) => {
            const row = rows.find((item) => item.action === action);
            if (!row) return null;
            const enabled = isEnabled(action, state.activated);
            return (
              <chakra.button
                key={action}
                type="button"
                role="menuitem"
                aria-label={row.label}
                aria-disabled={!enabled}
                disabled={!enabled}
                display="flex"
                alignItems="center"
                width="full"
                height={`${row.height}px`}
                px="18px"
                textAlign="left"
                bg="transparent"
                border="none"
                cursor={enabled ? 'pointer' : 'default'}
                opacity={enabled ? 1 : 0.55}
                _hover={enabled ? { bg: 'panelHi' } : undefined}
                onClick={() => {
                  if (enabled) onAction(action);
                }}
              >
                <Text
                  fontSize="11.5px"
                  color={rowColor(action, state.activated)}
                >
                  {row.label}
                </Text>
              </chakra.button>
            );
          })}
          {groupIndex < actionGroups.length - 1 ? (
            <Box height="1px" bg="line" flexShrink={0} />
          ) : null}
        </Box>
      ))}
    </Flex>
  );
}
