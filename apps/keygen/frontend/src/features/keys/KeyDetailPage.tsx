import { Box, Flex, Grid, Text } from '@chakra-ui/react';
import { useApp } from '../../app/AppContext';
import { formatDate } from '../../app/appState';
import { copyText } from '../../app/clipboard';
import { icons } from '../../components/ui/Icons';
import {
  KButton,
  PageHeader,
  Panel,
  SectionHeader,
  Tag,
} from '../../components/ui/Primitives';

function shiftDate(date: string, days: number): string {
  const base = new Date(`${date}T00:00:00`);
  if (Number.isNaN(base.getTime())) return date;
  base.setDate(base.getDate() + days);
  return formatDate(base);
}

export function KeyDetailPage() {
  const { state, dispatch } = useApp();
  const key =
    state.keys.find((item) => item.id === state.selectedKeyId) ?? state.keys[0];

  if (!key) {
    return (
      <Flex align="center" justify="center" height="full">
        <Text color="textFaint">密钥不存在</Text>
      </Flex>
    );
  }

  const customer = state.customers.find((item) => item.id === key.customerId);
  const customerKeys = state.keys.filter(
    (item) => item.customerId === key.customerId,
  );

  const metadata = [
    ['套餐', `${key.plan} · ${key.windows} 窗口`],
    ['生效', shiftDate(key.expires, 1 - key.days)],
    ['到期', key.expires],
    ['剩余天数', `${key.days} 天`],
    ['绑定机器码', key.machine || '—'],
    ['售出时间', key.soldAt],
    ['客户', `${customer?.name ?? '—'} · 复购 ${customerKeys.length} 枚`],
    ['备注', key.note || '—'],
  ];

  return (
    <Flex direction="column" gap="20px" height="full">
      <PageHeader
        compact
        eyebrow="密钥管理 / KEY DETAIL"
        title={key.serial}
        description={`已售出 · 参数已锁定 · ${key.plan} · ${key.days} 天 · 本地验签`}
        actions={
          <KButton
            variant="secondary"
            onClick={() => {
              dispatch({
                type: 'SHOW_TOAST',
                message: '密钥已复制',
                tone: 'jade',
              });
              void copyText(key.serial);
            }}
          >
            <icons.copy size={12} />
            复制密钥
          </KButton>
        }
      />

      <Flex
        gap="18px"
        flex="1"
        minH="0"
        direction={{ base: 'column', xl: 'row' }}
        overflowY={{ base: 'auto', xl: 'visible' }}
      >
        <Panel
          flex="1"
          borderColor="goldDim"
          display="flex"
          flexDirection="column"
          minH="0"
          overflowY="auto"
        >
          <SectionHeader title="序列号 · SERIAL KEY" py="12px" px="24px">
            <Flex gap="7px" align="center">
              <Box boxSize="5px" borderRadius="full" bg="jade" />
              <Text fontFamily="mono" fontSize="8.5px" color="jade">
                已售出
              </Text>
            </Flex>
          </SectionHeader>

          <Flex direction="column" gap="24px" p="26px" flex="1">
            <Text
              fontFamily="mono"
              fontSize={{ base: '24px', lg: '40px' }}
              lineHeight="1.3"
              color="textMain"
              letterSpacing="0.04em"
              wordBreak="break-all"
            >
              {key.serial}
            </Text>

            <Grid
              templateColumns={{
                base: 'repeat(2, minmax(0, 1fr))',
                lg: 'repeat(4, minmax(0, 1fr))',
              }}
              gap="18px 20px"
            >
              {metadata.map(([label, value], index) => (
                <Box key={label} minW="0">
                  <Text fontSize="10px" color="textFaint">
                    {label}
                  </Text>
                  <Text
                    mt="9px"
                    fontFamily="mono"
                    fontSize={
                      index === 0 || index === 5 || index === 6
                        ? '14px'
                        : '15px'
                    }
                    color={
                      label === '到期'
                        ? 'jade'
                        : label === '备注'
                          ? 'textFaint'
                          : label === '绑定机器码'
                            ? 'textSub'
                            : 'textMain'
                    }
                    wordBreak="break-all"
                  >
                    {value}
                  </Text>
                </Box>
              ))}
            </Grid>

            <Box borderTopWidth="1px" borderColor="lineSoft" />

            <Box>
              <Flex align="center" justify="space-between" gap="12px">
                <Text fontSize="12px" color="textMain">
                  签验信息
                </Text>
                <Text fontFamily="mono" fontSize="9px" color="gold">
                  OFFLINE VERIFY
                </Text>
              </Flex>
              <Flex direction="column" gap="10px" mt="14px">
                {[
                  ['签名方式', 'HMAC-SHA256 · 本机私钥'],
                  ['序列号格式', '4 组 4 位 · 共 16 字符'],
                  ['生效范围', '1 码 1 机 · 客户端离线校验'],
                ].map(([name, value]) => (
                  <Flex key={name} justify="space-between" gap="16px">
                    <Text fontSize="10.5px" color="textFaint">
                      {name}
                    </Text>
                    <Text
                      fontFamily="mono"
                      fontSize="10px"
                      color="textSub"
                      textAlign="right"
                    >
                      {value}
                    </Text>
                  </Flex>
                ))}
              </Flex>
              <Flex
                align="center"
                gap="10px"
                mt="16px"
                px="14px"
                py="9px"
                bg="ink"
                borderWidth="1px"
                borderColor="lineSoft"
              >
                <Box color="goldDim" flexShrink={0}>
                  <icons.shield size={13} />
                </Box>
                <Text fontSize="10px" color="textFaint">
                  序列号在本地用私钥签名，客户端用内置公钥离线验签，全程不联网。
                </Text>
              </Flex>
            </Box>
          </Flex>
        </Panel>

        <Flex
          direction="column"
          gap="16px"
          width={{ base: 'full', xl: '440px' }}
          flexShrink={0}
          minH="0"
        >
          <Panel flex="1" display="flex" flexDirection="column" minH="280px">
            <SectionHeader title="生命周期" subtitle="TIMELINE" />
            <Flex direction="column" px="24px" py="18px" gap="0" flex="1">
              {[
                {
                  title: '签发 · 售出',
                  time: key.soldAt,
                  text: `本机私钥签名 · 交付${customer?.name ?? '客户'} · ${
                    key.machine
                      ? `${key.machine.slice(0, 4)}-…-${key.machine.slice(-4)}`
                      : '未绑定'
                  }`,
                  color: 'textFaint',
                },
                {
                  title: '到期提醒',
                  time: `${shiftDate(key.expires, -7)} 09:00`,
                  text: '提前 7 天提醒签发新码',
                  color: 'textFaint',
                },
                {
                  title: '到期',
                  time: `${key.expires} 21:04`,
                  text: '客户端进入 7 天只读宽限期',
                  color: 'amber',
                },
              ].map((event, index, events) => (
                <Flex
                  key={event.title}
                  gap="12px"
                  pb={index === events.length - 1 ? '0' : '20px'}
                >
                  <Flex
                    direction="column"
                    align="center"
                    flexShrink={0}
                    pt="3px"
                  >
                    <Box
                      boxSize="7px"
                      borderRadius="full"
                      borderWidth="1px"
                      borderColor={
                        event.color === 'amber' ? 'amber' : 'textFaint'
                      }
                      bg={index === 2 ? 'amber' : 'transparent'}
                    />
                    {index < events.length - 1 ? (
                      <Box
                        width="1px"
                        flex="1"
                        minH="30px"
                        bg="line"
                        mt="5px"
                      />
                    ) : null}
                  </Flex>
                  <Box flex="1" minW="0">
                    <Flex align="center" justify="space-between" gap="10px">
                      <Text fontSize="10.5px" color={event.color}>
                        {event.title}
                      </Text>
                      <Text
                        fontFamily="mono"
                        fontSize="8.5px"
                        color="textFaint"
                      >
                        {event.time}
                      </Text>
                    </Flex>
                    <Text mt="5px" fontSize="9.5px" color="textFaint">
                      {event.text}
                    </Text>
                  </Box>
                </Flex>
              ))}
            </Flex>
          </Panel>

          <Panel display="flex" flexDirection="column">
            <SectionHeader title="离线规则" subtitle="OFFLINE" />
            <Flex direction="column" gap="10px" px="18px" py="14px">
              {[
                '售出后套餐、生效区间、天数与机器码绑定全部锁定',
                '客户端离线验签，主端无法回传是否已激活',
                '到期后客户端拒绝验签，只能重新签发新码',
              ].map((rule) => (
                <Flex key={rule} gap="9px" align="flex-start">
                  <Box
                    mt="5px"
                    boxSize="4px"
                    borderRadius="full"
                    bg="goldDim"
                    flexShrink={0}
                  />
                  <Text fontSize="9.5px" color="textFaint" lineHeight="1.6">
                    {rule}
                  </Text>
                </Flex>
              ))}
              <Tag tone="faint">主端只维护签发、售出与到期状态</Tag>
            </Flex>
          </Panel>
        </Flex>
      </Flex>
    </Flex>
  );
}
