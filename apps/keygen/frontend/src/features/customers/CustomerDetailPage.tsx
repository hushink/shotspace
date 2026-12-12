import { Box, Flex, Text } from '@chakra-ui/react';
import { useApp } from '../../app/AppContext';
import { copyText } from '../../app/clipboard';
import {
  downloadText,
  keysToCsv,
  storeFilename,
} from '../../app/storeTransfer';
import { icons } from '../../components/ui/Icons';
import {
  KButton,
  PageHeader,
  Panel,
  SectionHeader,
  StatGrid,
  statusColor,
  Tag,
} from '../../components/ui/Primitives';

function shortMachine(machine: string) {
  if (!machine) return '—';
  return `${machine.slice(0, 4)}-…-${machine.slice(-4)}`;
}

export function CustomerDetailPage() {
  const { state, dispatch } = useApp();
  const customer =
    state.customers.find((item) => item.id === state.selectedCustomerId) ??
    state.customers[0];

  if (!customer) {
    return (
      <Flex align="center" justify="center" height="full">
        <Text color="textFaint">客户不存在</Text>
      </Flex>
    );
  }

  const keys = state.keys.filter((key) => key.customerId === customer.id);
  const expired = Math.max(0, customer.purchasedCount - customer.activeCount);
  const contactValue = `${customer.contactType} ${customer.contact}`;

  const exportCustomerKeys = () => {
    const exported = downloadText(
      storeFilename('csv'),
      keysToCsv(keys, state.customers),
      'text/csv;charset=utf-8',
    );
    dispatch({
      type: 'SHOW_TOAST',
      message: exported
        ? `已导出 ${customer.name} 的密钥 CSV`
        : '当前环境不支持文件下载',
      tone: exported ? 'jade' : 'red',
    });
  };
  const profile: [string, string][] = [
    ['联系方式', contactValue],
    ['备用联系方式', customer.backup || '—'],
    ['性别 / 年龄', `${customer.gender} · ${customer.age || '—'}`],
    ['游戏账号', customer.gameAccount],
    ['区服', customer.server || '—'],
    ['角色名', customer.role || '—'],
    ['地区 / 时区', customer.region || '—'],
    ['客户编号', customer.code],
    ['首次购买', customer.firstPurchase],
    ['最近售出', customer.lastSold],
  ];

  return (
    <Flex direction="column" gap="18px" height="full">
      <PageHeader
        compact
        eyebrow="客户管理 / 客户详情"
        title={customer.name}
        description={`${contactValue} · ${customer.gender} · ${customer.age || '—'} · ${
          customer.server
        } ${customer.role} · ${customer.code} · ${customer.status}`}
        actions={
          <>
            <KButton
              variant="secondary"
              onClick={() => dispatch({ type: 'START_EDIT_CUSTOMER' })}
            >
              <icons.pencil size={12} />
              编辑客户
            </KButton>
            <KButton
              variant="primary"
              onClick={() =>
                dispatch({ type: 'GENERATE_FOR_CUSTOMER', id: customer.id })
              }
            >
              <icons.key size={12} />
              新增密钥
            </KButton>
          </>
        }
      />

      <StatGrid
        items={[
          {
            label: '已购密钥',
            value: customer.purchasedCount,
            hint: '枚 · 本客户',
          },
          {
            label: '在售中',
            value: customer.activeCount,
            hint: '未到期',
            tone: 'gold',
          },
          {
            label: '已过期',
            value: expired,
            hint: '需重新签发',
          },
          {
            label: '最近售出',
            value: customer.lastSold.slice(5, 10),
            hint: customer.lastSold.slice(11),
            tone: 'gold',
          },
        ]}
      />

      <Flex
        gap="18px"
        flex="1"
        minH="0"
        direction={{ base: 'column', xl: 'row' }}
      >
        <Panel
          flex="1"
          display="flex"
          flexDirection="column"
          overflow="hidden"
          minH="420px"
        >
          <SectionHeader title="客户密钥" subtitle={`KEYS · ${keys.length} 枚`}>
            <KButton
              variant="secondary"
              size="sm"
              borderWidth="0"
              px="4px"
              color="gold"
              onClick={exportCustomerKeys}
            >
              导出 CSV
            </KButton>
          </SectionHeader>

          <Box overflowX="auto" flex="1">
            <Box role="table" minW="780px">
              <Flex
                role="row"
                gap="12px"
                px="18px"
                py="8px"
                borderBottomWidth="1px"
                borderColor="lineSoft"
              >
                {[
                  ['密钥', '1'],
                  ['套餐', '130px'],
                  ['绑定机器码', '150px'],
                  ['到期', '110px'],
                  ['状态', '80px'],
                  ['操作', '150px'],
                ].map(([label, width]) => (
                  <Flex
                    key={label}
                    role="columnheader"
                    width={width === '1' ? undefined : width}
                    flex={width === '1' ? '1' : undefined}
                    flexShrink={width === '1' ? 1 : 0}
                  >
                    <Text fontSize="9.5px" color="textFaint">
                      {label}
                    </Text>
                  </Flex>
                ))}
              </Flex>

              {keys.map((key) => (
                <Flex
                  key={key.id}
                  role="row"
                  gap="12px"
                  px="18px"
                  py="10px"
                  borderBottomWidth="1px"
                  borderColor="lineSoft"
                  align="center"
                  _hover={{ bg: 'panelHi' }}
                >
                  <Flex role="cell" flex="1" minW="0">
                    <Box
                      as="button"
                      fontFamily="mono"
                      fontSize="11px"
                      color="textMain"
                      textAlign="left"
                      _hover={{ color: 'gold' }}
                      onClick={() => dispatch({ type: 'OPEN_KEY', id: key.id })}
                    >
                      {key.serial}
                    </Box>
                  </Flex>
                  <Flex role="cell" width="130px" flexShrink={0}>
                    <Text fontSize="10px" color="textSub" truncate>
                      {key.plan}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="150px" flexShrink={0}>
                    <Text fontSize="10px" color="textSub">
                      {shortMachine(key.machine)}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="110px" flexShrink={0}>
                    <Text fontFamily="mono" fontSize="9px" color="textSub">
                      {key.expires}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="80px" flexShrink={0}>
                    <Text
                      fontFamily="mono"
                      fontSize="9px"
                      color={statusColor(key.status)}
                    >
                      {key.status === '在售中' ? '在售' : key.status}
                    </Text>
                  </Flex>
                  <Flex
                    role="cell"
                    width="150px"
                    flexShrink={0}
                    gap="10px"
                    justify="flex-end"
                  >
                    <Box
                      as="button"
                      fontSize="9.5px"
                      color="gold"
                      _hover={{ color: 'textMain' }}
                      onClick={() => dispatch({ type: 'OPEN_KEY', id: key.id })}
                    >
                      查看
                    </Box>
                    <Box
                      as="button"
                      fontSize="9.5px"
                      color="gold"
                      _hover={{ color: 'textMain' }}
                      onClick={() => {
                        dispatch({
                          type: 'SHOW_TOAST',
                          message: '密钥已复制',
                          tone: 'jade',
                        });
                        void copyText(key.serial);
                      }}
                    >
                      复制
                    </Box>
                    <Box
                      as="button"
                      fontSize="9.5px"
                      color="red"
                      _hover={{ color: 'textMain' }}
                      onClick={() =>
                        dispatch({ type: 'REQUEST_DELETE_KEY', id: key.id })
                      }
                    >
                      删除
                    </Box>
                  </Flex>
                </Flex>
              ))}

              {keys.length === 0 ? (
                <Flex align="center" justify="center" py="54px">
                  <Text fontFamily="mono" fontSize="10px" color="textFaint">
                    该客户暂无已购密钥
                  </Text>
                </Flex>
              ) : null}
            </Box>
          </Box>

          <Box flex="1" />

          <Flex
            align="center"
            justify="space-between"
            gap="12px"
            px="18px"
            py="11px"
            borderTopWidth="1px"
            borderColor="lineSoft"
            flexWrap="wrap"
          >
            <Text fontSize="9.5px" color="textFaint">
              共 {keys.length} 枚 · 最近售出 {customer.lastSold} ·
              点击行进入密钥详情
            </Text>
            <KButton
              variant="secondary"
              size="sm"
              borderWidth="0"
              px="4px"
              color="gold"
              onClick={() =>
                dispatch({ type: 'GENERATE_FOR_CUSTOMER', id: customer.id })
              }
            >
              新增密钥 →
            </KButton>
          </Flex>
        </Panel>

        <Panel
          width={{ base: 'full', xl: '380px' }}
          flexShrink={0}
          display="flex"
          flexDirection="column"
        >
          <SectionHeader title="客户资料" subtitle="PROFILE">
            <KButton
              variant="secondary"
              size="sm"
              borderWidth="0"
              px="4px"
              color="gold"
              onClick={() => dispatch({ type: 'START_EDIT_CUSTOMER' })}
            >
              编辑
            </KButton>
          </SectionHeader>

          <Flex direction="column" gap="9px" px="16px" py="14px">
            {profile.map(([label, value]) => (
              <Flex key={label} justify="space-between" gap="14px" minW="0">
                <Text fontSize="9.5px" color="textFaint" flexShrink={0}>
                  {label}
                </Text>
                <Text
                  fontFamily="mono"
                  fontSize="9px"
                  color="textSub"
                  textAlign="right"
                  wordBreak="break-all"
                >
                  {value}
                </Text>
              </Flex>
            ))}
            <Box mt="4px">
              <Text fontSize="9.5px" color="textFaint" mb="6px">
                备注
              </Text>
              <Text fontSize="9.5px" color="textSub" lineHeight="1.7">
                {customer.note || '—'}
              </Text>
            </Box>
            <Flex gap="6px" flexWrap="wrap" mt="4px">
              {customer.tags.map((tag) => (
                <Tag key={tag} tone="faint">
                  {tag}
                </Tag>
              ))}
            </Flex>
          </Flex>

          <Box flex="1" />

          <Flex
            align="flex-start"
            gap="8px"
            px="16px"
            py="9px"
            borderTopWidth="1px"
            borderColor="lineSoft"
            color="textFaint"
          >
            <Box color="goldDim" flexShrink={0} mt="1px">
              <icons.info size={12} />
            </Box>
            <Text fontSize="9px" lineHeight="1.6">
              客户与密钥的对应关系只保存在本地密钥库，导出的 CSV
              可作为交付凭证。
            </Text>
          </Flex>
        </Panel>
      </Flex>
    </Flex>
  );
}
