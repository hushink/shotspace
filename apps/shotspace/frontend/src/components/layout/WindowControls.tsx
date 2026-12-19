import { chakra, Flex } from '@chakra-ui/react';
import { Maximize2, Minus, X } from 'lucide-react';
import type { ReactNode } from 'react';
import { runWindowAction, type WindowAction } from '../../app/windowControls';

function WindowButton({
  label,
  action,
  children,
}: {
  label: string;
  action: WindowAction;
  children: ReactNode;
}) {
  return (
    <chakra.button
      type="button"
      aria-label={label}
      boxSize="26px"
      display="flex"
      alignItems="center"
      justifyContent="center"
      color="textFaint"
      borderRadius="1px"
      _hover={{ color: 'textMain', bg: 'panelHi' }}
      onClick={() => void runWindowAction(action)}
    >
      {children}
    </chakra.button>
  );
}

export function WindowControls() {
  return (
    <Flex gap="4px" align="center" flexShrink={0}>
      <WindowButton label="最小化" action="minimize">
        <Minus size={12} />
      </WindowButton>
      <WindowButton label="最大化或还原" action="toggle-maximize">
        <Maximize2 size={11} />
      </WindowButton>
      <WindowButton label="关闭窗口" action="close">
        <X size={12} />
      </WindowButton>
    </Flex>
  );
}
