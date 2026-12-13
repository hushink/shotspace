import { Flex, Text } from '@chakra-ui/react';

export function Brand({ variant = 'top' }: { variant?: 'top' | 'license' }) {
  const license = variant === 'license';
  const stamp = license ? '40px' : '34px';
  return (
    <Flex gap={license ? '14px' : '13px'} align="center" flexShrink={0}>
      <Flex
        boxSize={stamp}
        borderWidth="1px"
        borderColor="goldDim"
        align="center"
        justify="center"
        flexShrink={0}
      >
        <Text
          fontFamily="heading"
          fontSize={license ? '21px' : '18px'}
          fontWeight="600"
          color="gold"
          lineHeight="1"
        >
          传
        </Text>
      </Flex>
      <Flex direction="column" gap={license ? '3px' : '0'}>
        <Text
          fontFamily="heading"
          fontSize={license ? '15px' : '17px'}
          fontWeight="normal"
          letterSpacing="2px"
          color="textMain"
          lineHeight={license ? '22px' : '24px'}
          whiteSpace="nowrap"
        >
          传奇助手
        </Text>
        {license ? (
          <Text
            fontFamily="mono"
            fontSize="8.5px"
            letterSpacing="2px"
            color="textFaint"
            lineHeight="11px"
            whiteSpace="nowrap"
          >
            LEGEND ASSIST
          </Text>
        ) : null}
      </Flex>
    </Flex>
  );
}
