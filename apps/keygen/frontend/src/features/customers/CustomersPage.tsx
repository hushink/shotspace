import { Box, Flex, Grid, Text } from '@chakra-ui/react';
import { useApp } from '../../app/AppContext';
import {
  customersToCsv,
  downloadText,
  storeFilename,
} from '../../app/storeTransfer';
import type { Customer } from '../../app/types';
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

function contactLabel(customer: Customer) {
  return `${customer.contactType} ${customer.contact}`;
}

function CustomerDetailPanel({ customer }: { customer: Customer }) {
  const { state, dispatch } = useApp();
  const keys = state.keys.filter((key) => key.customerId === customer.id);

  return (
    <Panel
      data-testid="customer-detail-panel"
      width="360px"
      flexShrink={0}
      display="flex"
      flexDirection="column"
      minH="0"
    >
      <SectionHeader title="客户详情" subtitle="DETAIL">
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

      <Flex direction="column" gap="12px" px="18px" py="16px">
        <Box>
          <Text
            as="h2"
            fontFamily="heading"
            fontSize="22px"
            fontWeight="600"
            color="textMain"
          >
            {customer.name}
          </Text>
          <Text
            mt="8px"
            fontFamily="mono"
            fontSize="9.5px"
            color="textSub"
            wordBreak="break-all"
          >
            {contactLabel(customer)}
          </Text>
          <Text
            mt="4px"
            fontFamily="mono"
            fontSize="9px"
            color="textFaint"
            wordBreak="break-all"
          >
            备注：{customer.note}
          </Text>
        </Box>
        <Flex gap="6px" flexWrap="wrap">
          {customer.tags.map((tag) => (
            <Tag key={tag}>{tag}</Tag>
          ))}
          <Tag tone="faint">首次 {customer.firstPurchase.slice(0, 10)}</Tag>
        </Flex>
      </Flex>

      <Grid templateColumns="repeat(2, minmax(0, 1fr))" gap="1px" bg="line">
        {[
          ['已购密钥', `${customer.purchasedCount} 枚`],
          ['在售中', `${customer.activeCount} 枚`],
          [
            '已过期',
            `${Math.max(0, customer.purchasedCount - customer.activeCount)} 枚`,
          ],
          ['最近售出', customer.lastSold.slice(5)],
        ].map(([label, value]) => (
          <Flex
            key={label}
            direction="column"
            gap="6px"
            px="14px"
            py="11px"
            bg="panel"
          >
            <Text fontSize="9.5px" color="textFaint">
              {label}
            </Text>
            <Text fontFamily="mono" fontSize="12px" color="textSub">
              {value}
            </Text>
          </Flex>
        ))}
      </Grid>

      <Box px="18px" py="12px" flex="1" minH="0">
        <Flex align="center" justify="space-between" gap="10px">
          <Text fontSize="10.5px" color="textMain">
            已购密钥
          </Text>
          <Text fontFamily="mono" fontSize="9px" color="gold">
            {keys.length} 枚
          </Text>
        </Flex>
        <Flex direction="column" mt="10px">
          {keys.map((key) => (
            <Box
              as="button"
              key={key.id}
              py="9px"
              borderBottomWidth="1px"
              borderColor="lineSoft"
              textAlign="left"
              _hover={{ bg: 'panelHi' }}
              onClick={() => dispatch({ type: 'OPEN_KEY', id: key.id })}
            >
              <Flex align="center" gap="8px">
                <Text
                  fontFamily="mono"
                  fontSize="9.5px"
                  color="textMain"
                  truncate
                >
                  {key.serial}
                </Text>
                <Box flex="1" />
                <Text
                  fontFamily="mono"
                  fontSize="9px"
                  color={statusColor(key.status)}
                >
                  {key.status === '在售中' ? '在售' : key.status}
                </Text>
              </Flex>
              <Text mt="4px" fontSize="9px" color="textFaint">
                {key.plan}
              </Text>
            </Box>
          ))}
          {keys.length === 0 ? (
            <Text py="16px" fontSize="9.5px" color="textFaint">
              暂无已购密钥
            </Text>
          ) : null}
        </Flex>
      </Box>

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
          客户与密钥的对应关系只保存在本地密钥库，导出的 CSV 可作为交付凭证。
        </Text>
      </Flex>
    </Panel>
  );
}

export function CustomersPage() {
  const { state, dispatch } = useApp();
  const selected =
    state.customers.find((item) => item.id === state.selectedCustomerId) ??
    state.customers[0];

  const exportCustomers = () => {
    const exported = downloadText(
      storeFilename('csv'),
      customersToCsv(state.customers),
      'text/csv;charset=utf-8',
    );
    dispatch({
      type: 'SHOW_TOAST',
      message: exported ? '已导出客户清单 CSV' : '当前环境不支持文件下载',
      tone: exported ? 'jade' : 'red',
    });
  };

  return (
    <Flex direction="column" gap="18px" height="full">
      <PageHeader
        eyebrow="客户管理 / CUSTOMERS"
        title="客户管理"
        description={`${state.stats.totalCustomers} 位客户 · 按客户追溯已购序列号、售出时间与到期状态`}
        actions={
          <>
            <KButton variant="secondary" onClick={exportCustomers}>
              <icons.download size={12} />
              导出客户
            </KButton>
            <KButton
              variant="primary"
              onClick={() => dispatch({ type: 'START_NEW_CUSTOMER' })}
            >
              <icons.userPlus size={12} />
              新建客户
            </KButton>
          </>
        }
      />

      <StatGrid
        items={[
          {
            label: '客户数',
            value: state.stats.totalCustomers,
            hint: '独立客户',
          },
          {
            label: '本月新增',
            value: state.stats.newCustomers,
            hint: '首次购买',
            tone: 'gold',
          },
          {
            label: '复购客户',
            value: state.stats.repeatCustomers,
            hint: '≥ 2 枚',
          },
          {
            label: '临界到期',
            value: state.stats.expiringCustomers,
            hint: '7 天内到期',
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
          minH="460px"
        >
          <SectionHeader
            title="客户列表"
            subtitle={`CUSTOMERS · ${state.stats.totalCustomers}`}
          >
            <KButton
              variant="secondary"
              size="sm"
              borderWidth="0"
              px="4px"
              color="gold"
              onClick={exportCustomers}
            >
              导出 CSV
            </KButton>
          </SectionHeader>

          <Box overflowX="auto" flex="1" data-testid="customer-table">
            <Box role="table" minW="880px">
              <Flex
                role="row"
                gap="12px"
                px="18px"
                py="8px"
                borderBottomWidth="1px"
                borderColor="lineSoft"
              >
                {[
                  ['客户', '1'],
                  ['联系方式', '150px'],
                  ['已购', '70px'],
                  ['在售', '70px'],
                  ['最近售出', '120px'],
                  ['状态', '90px'],
                  ['操作', '180px'],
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

              {state.customers.map((customer) => {
                const selectedRow = customer.id === selected?.id;
                return (
                  <Flex
                    key={customer.id}
                    role="row"
                    gap="12px"
                    px="18px"
                    py="10px"
                    borderBottomWidth="1px"
                    borderColor="lineSoft"
                    align="center"
                    bg={selectedRow ? 'goldWash' : 'transparent'}
                    _hover={{ bg: 'panelHi' }}
                  >
                    <Flex role="cell" flex="1" minW="0">
                      <Box
                        as="button"
                        textAlign="left"
                        fontSize="11px"
                        color="textMain"
                        _hover={{ color: 'gold' }}
                        aria-label={`查看客户 ${customer.name}`}
                        onClick={() =>
                          dispatch({
                            type: 'SELECT_CUSTOMER',
                            id: customer.id,
                          })
                        }
                      >
                        {customer.name}
                      </Box>
                    </Flex>
                    <Flex role="cell" width="150px" flexShrink={0}>
                      <Text
                        fontFamily="mono"
                        fontSize="9.5px"
                        color="textSub"
                        truncate
                      >
                        {contactLabel(customer)}
                      </Text>
                    </Flex>
                    <Flex role="cell" width="70px" flexShrink={0}>
                      <Text fontSize="10px" color="textSub">
                        {customer.purchasedCount} 枚
                      </Text>
                    </Flex>
                    <Flex role="cell" width="70px" flexShrink={0}>
                      <Text fontSize="10px" color="textSub">
                        {customer.activeCount} 枚
                      </Text>
                    </Flex>
                    <Flex role="cell" width="120px" flexShrink={0}>
                      <Text fontFamily="mono" fontSize="8.5px" color="textSub">
                        {customer.lastSold.slice(5)}
                      </Text>
                    </Flex>
                    <Flex role="cell" width="90px" flexShrink={0}>
                      <Text
                        fontFamily="mono"
                        fontSize="9px"
                        color={statusColor(customer.status)}
                      >
                        {customer.status}
                      </Text>
                    </Flex>
                    <Flex
                      role="cell"
                      width="180px"
                      flexShrink={0}
                      gap="10px"
                      justify="flex-end"
                    >
                      <Box
                        as="button"
                        fontSize="9.5px"
                        color="gold"
                        _hover={{ color: 'textMain' }}
                        onClick={() =>
                          dispatch({ type: 'VIEW_CUSTOMER', id: customer.id })
                        }
                      >
                        查看密钥
                      </Box>
                      <Box
                        as="button"
                        fontSize="9.5px"
                        color="textSub"
                        _hover={{ color: 'textMain' }}
                        onClick={() =>
                          dispatch({
                            type: 'GENERATE_FOR_CUSTOMER',
                            id: customer.id,
                          })
                        }
                      >
                        新增密钥
                      </Box>
                    </Flex>
                  </Flex>
                );
              })}
            </Box>
          </Box>

          <Flex
            align="center"
            justify="space-between"
            gap="12px"
            px="18px"
            py="11px"
            borderTopWidth="1px"
            borderColor="lineSoft"
          >
            <Text fontSize="9.5px" color="textFaint">
              共 {state.stats.totalCustomers} 位客户 · 当前显示{' '}
              {state.customers.length} 位
            </Text>
            <KButton
              variant="secondary"
              size="sm"
              borderWidth="0"
              px="4px"
              color="gold"
              onClick={exportCustomers}
            >
              导出客户清单
            </KButton>
          </Flex>
        </Panel>

        {selected ? <CustomerDetailPanel customer={selected} /> : null}
      </Flex>
    </Flex>
  );
}
