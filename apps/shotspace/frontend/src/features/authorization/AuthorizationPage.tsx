import { Box, Flex, Text } from '@chakra-ui/react';
import { Copy, KeyRound } from 'lucide-react';
import { MACHINE_CODE } from '../../app/mockData';
import { useToast } from '../../components/ui/Toast';
import { useMachineCodeCopy } from '../license/useMachineCodeCopy';
import {
  KButton,
  MonoText,
  PageHeader,
  Panel,
  SectionHeader,
} from '../../components/ui/Primitives';

const records: { time: string; text: string; tone: 'jade' | 'sub' | 'red' }[] =
  [
    { time: '21:04:33', text: 'activate ok · 本地验签', tone: 'jade' },
    { time: '09:04:31', text: 'activate ok · 本地验签', tone: 'sub' },
    { time: '11-20 21:04', text: 'replace · 新序列号 · 365d', tone: 'sub' },
    { time: '11-20 20:58', text: 'activate ok（首激活）', tone: 'sub' },
    {
      time: '11-20 20:41',
      text: 'activate fail · 机器码与序列号不匹配',
      tone: 'red',
    },
    { time: '11-19 21:02', text: 'activate ok · 序列号校验通过', tone: 'sub' },
    { time: '11-19 20:58', text: 'install · 运行库 7 / 7', tone: 'jade' },
    { time: '11-19 20:52', text: 'verify fail · 序列号已过期', tone: 'red' },
    { time: '11-18 09:12', text: 'activate ok（首激活）', tone: 'jade' },
    {
      time: '11-18 09:05',
      text: 'key input · LA4F-9C2D-7E1B-30AA',
      tone: 'sub',
    },
    { time: '11-17 22:40', text: 'verify ok · 内置公钥', tone: 'jade' },
    {
      time: '11-17 22:38',
      text: 'activate fail · 序列号校验失败',
      tone: 'red',
    },
    {
      time: '11-17 22:31',
      text: 'machine code · 4F2A-91C7-BD30-8E55',
      tone: 'sub',
    },
    { time: '11-17 22:30', text: 'app start · v1.4.0', tone: 'sub' },
  ];

function InfoCell({ label, value }: { label: string; value: string }) {
  return (
    <Box bg="panel" p="10px 14px" minW="0">
      <Text fontSize="9.5px" color="textFaint" lineHeight="14px">
        {label}
      </Text>
      <Text
        fontSize="10px"
        color="textMain"
        mt="4px"
        lineHeight="15px"
        truncate
        fontFamily={
          label === '本机机器码' || label === '激活时间' ? 'mono' : 'body'
        }
      >
        {value}
      </Text>
    </Box>
  );
}

export function AuthorizationPage({
  onChangeKey,
}: {
  onChangeKey: () => void;
}) {
  const { copyMachineCode, copyLabel } = useMachineCodeCopy();
  const { pushToast } = useToast();
  const copyLicense = async () => {
    try {
      await navigator.clipboard.writeText('LA4F-9C2D-7E1B-30AA');
      pushToast('已复制', { description: '授权码已写入剪贴板' });
    } catch {
      pushToast('复制失败，请手动复制授权码', { tone: 'red' });
    }
  };

  return (
    <Flex
      flex="1"
      minW="0"
      minH="0"
      direction="column"
      p={{ base: '16px', lg: '30px 40px' }}
      gap={{ base: '16px', lg: '20px' }}
    >
      <PageHeader
        path="设置 / 授权 · LICENSE"
        title="授权与设备"
        subtitle="设备绑定 · 仅限本机使用 · 本地验签，无需联网"
        actions={
          <KButton
            variant="primary"
            size="lg"
            fontSize="16px"
            fontWeight="bold"
            px="20px"
            onClick={() => void copyMachineCode(MACHINE_CODE)}
          >
            <Copy size={12} />
            {copyLabel}
          </KButton>
        }
      />

      <Flex direction="column" gap="14px" flex="1" minH="0">
        <Flex
          height={{ base: 'auto', lg: '87px' }}
          px="18px"
          py="16px"
          gap="22px"
          bg="goldWash"
          borderWidth="1px"
          borderColor="goldDim"
          align="center"
          flexShrink={0}
          flexWrap={{ base: 'wrap', lg: 'nowrap' }}
        >
          <Flex direction="column" gap="4px" minW="152px">
            <Text fontSize="12.5px" color="gold">
              PRO · 365 天 · 5 个窗口
            </Text>
            <MonoText fontSize="11px" color="goldDim" letterSpacing="0.5px">
              LA4F-9C2D-7E1B-30AA
            </MonoText>
            <Text fontSize="9.5px" color="textFaint">
              本机全部实例 · 改动即时生效
            </Text>
          </Flex>
          <Box flex="1" />
          {[
            ['到期', '2026-11-20', 'mono'],
            ['剩余', '365 天', 'body'],
            ['最近校验', '21:04:33', 'mono'],
          ].map(([label, value, family]) => (
            <Flex key={label} direction="column" gap="3px" align="flex-end">
              <Text fontSize="9.5px" color="goldDim">
                {label}
              </Text>
              <Text
                fontSize="11px"
                color="gold"
                fontFamily={family === 'mono' ? 'mono' : 'body'}
              >
                {value}
              </Text>
            </Flex>
          ))}
          <KButton
            variant="secondary"
            size="md"
            borderColor="goldDim"
            color="gold"
            onClick={onChangeKey}
          >
            <KeyRound size={12} />
            更换密钥
          </KButton>
          <KButton
            variant="secondary"
            size="md"
            borderColor="goldDim"
            color="gold"
            onClick={() => void copyLicense()}
          >
            <Copy size={12} />
            复制密钥
          </KButton>
        </Flex>

        <Flex
          direction={{ base: 'column', lg: 'row' }}
          gap="16px"
          flex="1"
          minH="0"
          align="flex-start"
          minW="0"
        >
          <Flex
            direction="column"
            gap="12px"
            width={{ base: '100%', lg: '1008px' }}
            flexShrink={0}
            minW="0"
          >
            <Panel
              height={{ base: 'auto', lg: '120px' }}
              flexShrink={0}
              overflow="hidden"
            >
              <SectionHeader
                title="授权信息"
                action={
                  <MonoText fontSize="9px" color="textFaint">
                    VALID
                  </MonoText>
                }
              />
              <Flex
                mx="16px"
                height={{ base: 'auto', lg: '79px' }}
                borderWidth="1px"
                borderColor="lineSoft"
                bg="lineSoft"
                gap="1px"
                flexWrap={{ base: 'wrap', lg: 'nowrap' }}
              >
                {[
                  [
                    ['套餐', 'PRO · 365 天'],
                    ['激活方式', '离线序列号 · 本地验签'],
                  ],
                  [
                    ['激活时间', '2025-11-20 21:04'],
                    ['到期策略', '到期转只读，宽限 7 天'],
                  ],
                  [
                    ['本机机器码', MACHINE_CODE],
                    ['验签方式', '内置公钥 · 离线'],
                  ],
                ].map((column) => (
                  <Flex
                    key={column[0][0]}
                    flex="1"
                    gap="1px"
                    minW={{ base: '240px', lg: '0' }}
                  >
                    {column.map(([label, value]) => (
                      <Box key={label} flex="1">
                        <InfoCell label={label} value={value} />
                      </Box>
                    ))}
                  </Flex>
                ))}
              </Flex>
            </Panel>

            <Panel height="477px" flexShrink={0} overflow="hidden">
              <SectionHeader
                title="激活记录"
                action={
                  <MonoText fontSize="9px" color="textFaint">
                    14 条
                  </MonoText>
                }
              />
              <Flex
                direction="column"
                gap="9px"
                px="16px"
                py="10px"
                overflowY="auto"
                height="431px"
              >
                {records.map((record) => (
                  <Flex
                    key={`${record.time}-${record.text}`}
                    gap="14px"
                    minH="21px"
                  >
                    <MonoText
                      width="66px"
                      flexShrink={0}
                      fontSize="9.5px"
                      color="textFaint"
                      lineHeight="15px"
                    >
                      {record.time}
                    </MonoText>
                    <Text
                      fontSize="10.5px"
                      color={
                        record.tone === 'jade'
                          ? 'jade'
                          : record.tone === 'red'
                            ? 'red'
                            : 'textSub'
                      }
                      lineHeight="15px"
                    >
                      {record.text}
                    </Text>
                  </Flex>
                ))}
              </Flex>
            </Panel>
          </Flex>

          <Flex direction="column" gap="12px" flex="1" minW="0">
            <Panel height="242px" flexShrink={0}>
              <SectionHeader
                title="激活策略"
                action={
                  <MonoText fontSize="9px" color="textFaint">
                    ACTIVATION
                  </MonoText>
                }
              />
              <Flex direction="column" gap="7px" p="10px">
                {[
                  ['激活方式', '输入序列号 · 本地验签'],
                  ['有效期', '7 天（体验） / 365 天'],
                  ['换机', '需新序列号'],
                  ['到期策略', '只读宽限 7 天'],
                  ['窗口配额', '5 个（已用 1）'],
                ].map(([label, value]) => (
                  <Flex key={label} direction="column" gap="3px">
                    <Text fontSize="9.5px" color="textFaint">
                      {label}
                    </Text>
                    <Text fontSize="10px" color="textSub">
                      {value}
                    </Text>
                  </Flex>
                ))}
              </Flex>
            </Panel>

            <Panel height="129px" flexShrink={0}>
              <SectionHeader
                title="设备绑定"
                action={
                  <MonoText fontSize="9px" color="textFaint">
                    DEVICE
                  </MonoText>
                }
              />
              <Flex direction="column" gap="7px" p="10px">
                <Flex align="flex-end" justify="space-between">
                  <Text
                    fontFamily="heading"
                    fontSize="26px"
                    color="gold"
                    lineHeight="1"
                  >
                    1 台设备
                  </Text>
                  <Text fontSize="9.5px" color="textFaint">
                    已绑定本机
                  </Text>
                </Flex>
                <Text fontSize="9.5px" color="textFaint">
                  迁移到其他设备后，需要为新设备重新签发授权码。
                </Text>
              </Flex>
            </Panel>

            <Panel height="214px" flexShrink={0}>
              <SectionHeader
                title="说明"
                action={
                  <MonoText fontSize="9px" color="textFaint">
                    NOTES
                  </MonoText>
                }
              />
              <Flex direction="column" gap="5px" px="16px" py="11px">
                {[
                  '序列号与机器码绑定，换机需重新签发。',
                  '序列号一次激活，离线使用无时间限制。',
                  '到期前 7 天提醒；不可续期，需换发新序列号。',
                  '授权失效后工作台转只读，方案与配置保留。',
                  '游戏参数在顶栏「方案」中调整，本页只管密钥。',
                  '离线验签无需联网；机器码可复制后交给客服换发。',
                ].map((note) => (
                  <Flex key={note} align="flex-start" gap="7px">
                    <Text fontSize="9.5px" color="goldDim" fontFamily="mono">
                      ·
                    </Text>
                    <Text fontSize="9.5px" color="textFaint" lineHeight="1.55">
                      {note}
                    </Text>
                  </Flex>
                ))}
              </Flex>
            </Panel>
          </Flex>
        </Flex>
      </Flex>
    </Flex>
  );
}
