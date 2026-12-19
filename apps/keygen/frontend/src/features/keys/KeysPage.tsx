import { Box, chakra, Flex, Text } from '@chakra-ui/react';
import { useState } from 'react';
import { useApp } from '../../app/AppContext';
import {
  type KeySortOrder,
  keyMatchesFilter,
  keyMatchesSearch,
  sortKeys,
} from '../../app/appState';
import { copyText } from '../../app/clipboard';
import {
  downloadText,
  keysToCsv,
  storeFilename,
} from '../../app/storeTransfer';
import type { KeyFilter } from '../../app/types';
import { ImportStoreButton } from '../../components/layout/ImportStoreButton';
import { icons } from '../../components/ui/Icons';
import {
  KButton,
  PageHeader,
  Panel,
  statusColor,
  TextInput,
} from '../../components/ui/Primitives';

const filters: {
  key: KeyFilter;
  label: string;
  stat: 'all' | 'active' | 'expiring' | 'expired';
}[] = [
  { key: 'all', label: '全部', stat: 'all' },
  { key: 'active', label: '在售中', stat: 'active' },
  { key: 'expiring', label: '即将到期', stat: 'expiring' },
  { key: 'expired', label: '已过期', stat: 'expired' },
];

function shortMachine(machine: string) {
  if (!machine) return '—';
  return `${machine.slice(0, 4)}-…-${machine.slice(-4)}`;
}

function soldLabel(soldAt: string) {
  return soldAt.length > 10 ? soldAt.slice(5, 16) : soldAt;
}

export function KeysPage() {
  const { state, dispatch } = useApp();
  const [sortOrder, setSortOrder] = useState<KeySortOrder>('sold-new');
  const filtered = sortKeys(
    state.keys.filter((key) => {
      const customer = state.customers.find(
        (item) => item.id === key.customerId,
      );
      return (
        keyMatchesFilter(key, state.keyFilter) &&
        keyMatchesSearch(key, customer?.name ?? '', state.search)
      );
    }),
    sortOrder,
  );

  const filterCount = (filter: KeyFilter) => {
    if (filter === 'active') return state.stats.activeKeys;
    if (filter === 'expiring') return state.stats.expiringKeys;
    if (filter === 'expired') return state.stats.expiredKeys;
    return state.stats.totalKeys;
  };

  const handleCopy = (serial: string) => {
    dispatch({ type: 'SHOW_TOAST', message: '密钥已复制', tone: 'jade' });
    void copyText(serial);
  };

  const exportFiltered = () => {
    const exported = downloadText(
      storeFilename('csv'),
      keysToCsv(filtered, state.customers),
      'text/csv;charset=utf-8',
    );
    dispatch({
      type: 'SHOW_TOAST',
      message: exported ? '已导出当前筛选结果 CSV' : '当前环境不支持文件下载',
      tone: exported ? 'jade' : 'red',
    });
  };

  return (
    <Flex direction="column" gap="14px" minH="full">
      <PageHeader
        eyebrow="密钥管理 / KEYS"
        title="密钥管理"
        description={`${state.stats.totalKeys} 枚序列号 · 按到期状态筛选、复制、删除与查看客户`}
        actions={
          <>
            <ImportStoreButton />
            <KButton
              variant="primary"
              onClick={() => dispatch({ type: 'NAVIGATE', route: 'generate' })}
            >
              <icons.key size={12} />
              生成密钥
            </KButton>
          </>
        }
      />

      <Panel
        width="full"
        display="flex"
        alignItems="center"
        gap="12px"
        px="16px"
        py="12px"
        flexWrap="wrap"
        flexShrink={0}
      >
        <Box width={{ base: 'full', md: '300px' }} flexShrink={0}>
          <TextInput
            type="search"
            aria-label="搜索密钥"
            placeholder="搜索设备码 / 授权码 / 客户 / 日期"
            value={state.search}
            onChange={(event) =>
              dispatch({ type: 'SET_KEY_SEARCH', search: event.target.value })
            }
            pr="11px"
          />
        </Box>
        <Box
          width="1px"
          height="18px"
          bg="line"
          display={{ base: 'none', md: 'block' }}
        />
        <Flex gap="6px" align="center" flexWrap="wrap">
          {filters.map((filter) => {
            const active = state.keyFilter === filter.key;
            return (
              <Flex
                as="button"
                key={filter.key}
                align="center"
                gap="6px"
                px="11px"
                py="6px"
                borderWidth="1px"
                borderColor={active ? 'goldDim' : 'transparent'}
                bg={active ? 'goldWash' : 'transparent'}
                _hover={{ borderColor: 'goldDim' }}
                onClick={() =>
                  dispatch({ type: 'SET_KEY_FILTER', filter: filter.key })
                }
              >
                <Text
                  fontSize="10.5px"
                  color={active ? 'gold' : 'textSub'}
                  whiteSpace="nowrap"
                >
                  {filter.label}
                </Text>
                <Text
                  fontFamily="mono"
                  fontSize="8.5px"
                  color={active ? 'goldDim' : 'textFaint'}
                >
                  {filterCount(filter.key)}
                </Text>
              </Flex>
            );
          })}
        </Flex>
        <Box flex="1" minW="0" />
        <chakra.select
          aria-label="密钥排序"
          value={sortOrder}
          onChange={(event) => setSortOrder(event.target.value as KeySortOrder)}
          height="34px"
          px="10px"
          bg="ink"
          color="textMain"
          borderWidth="1px"
          borderColor="line"
          fontSize="12px"
        >
          <option value="sold-new">签发时间：最新在前</option>
          <option value="sold-old">签发时间：最早在前</option>
          <option value="expires-old">到期时间：最近在前</option>
          <option value="expires-new">到期时间：最远在前</option>
        </chakra.select>
        <KButton
          variant="secondary"
          size="sm"
          borderWidth="0"
          px="4px"
          color="gold"
          onClick={exportFiltered}
        >
          导出筛选结果
        </KButton>
      </Panel>

      <Panel flex="1" display="flex" flexDirection="column" overflow="hidden">
        <Box overflowX="auto" flex="1">
          <Box role="table" minW="940px">
            <Flex
              role="row"
              gap="8px"
              px="12px"
              py="9px"
              borderBottomWidth="1px"
              borderColor="lineSoft"
            >
              {[
                ['密钥', '160px'],
                ['套餐', '85px'],
                ['绑定机器码', '110px'],
                ['客户', '70px'],
                ['售出时间', '95px'],
                ['到期', '92px'],
                ['窗口', '40px'],
                ['状态', '52px'],
                ['操作', '1'],
              ].map(([label, width]) => (
                <Flex
                  key={label}
                  role="columnheader"
                  width={width === '1' ? undefined : width}
                  flex={width === '1' ? '1' : undefined}
                  flexShrink={width === '1' ? 1 : 0}
                >
                  <Text fontFamily="mono" fontSize="8.5px" color="textFaint">
                    {label}
                  </Text>
                </Flex>
              ))}
            </Flex>

            {filtered.map((key) => {
              const customer = state.customers.find(
                (item) => item.id === key.customerId,
              );
              return (
                <Flex
                  key={key.id}
                  role="row"
                  gap="8px"
                  px="12px"
                  py="10px"
                  borderBottomWidth="1px"
                  borderColor="lineSoft"
                  align="center"
                  _hover={{ bg: 'panelHi' }}
                >
                  <Flex
                    role="cell"
                    width="160px"
                    flexShrink={0}
                    align="center"
                    gap="8px"
                    minW="0"
                  >
                    <Box
                      boxSize="5px"
                      borderRadius="full"
                      bg={statusColor(key.status)}
                      flexShrink={0}
                    />
                    <Text
                      fontFamily="mono"
                      fontSize="9.5px"
                      color="textMain"
                      truncate
                    >
                      {key.serial}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="85px" flexShrink={0}>
                    <Text fontSize="10px" color="textSub" truncate>
                      {key.plan}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="110px" flexShrink={0}>
                    <Text
                      fontFamily="mono"
                      fontSize="9px"
                      color="textFaint"
                      truncate
                    >
                      {shortMachine(key.machine)}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="70px" flexShrink={0}>
                    <Text fontSize="10px" color="textSub" truncate>
                      {customer?.name ?? '—'}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="95px" flexShrink={0}>
                    <Text fontFamily="mono" fontSize="8.5px" color="textFaint">
                      {soldLabel(key.soldAt)}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="92px" flexShrink={0}>
                    <Text fontFamily="mono" fontSize="8.5px" color="textSub">
                      {key.expires}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="40px" flexShrink={0}>
                    <Text fontFamily="mono" fontSize="9px" color="textSub">
                      {key.windows}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="52px" flexShrink={0}>
                    <Text fontSize="9.5px" color={statusColor(key.status)}>
                      {key.status}
                    </Text>
                  </Flex>
                  <Flex
                    role="cell"
                    flex="1"
                    gap="10px"
                    justify="flex-end"
                    align="center"
                    minW="0"
                  >
                    <Box
                      as="button"
                      fontSize="9.5px"
                      color="textSub"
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
                      onClick={() => handleCopy(key.serial)}
                    >
                      复制
                    </Box>
                    <Text
                      fontSize="9.5px"
                      color="textFaint"
                      whiteSpace="nowrap"
                    >
                      已锁定
                    </Text>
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
              );
            })}

            {filtered.length === 0 ? (
              <Flex align="center" justify="center" py="60px">
                <Text fontFamily="mono" fontSize="10px" color="textFaint">
                  没有符合条件的密钥
                </Text>
              </Flex>
            ) : null}
          </Box>
        </Box>

        <Flex
          align="center"
          justify="space-between"
          gap="12px"
          px="18px"
          py="10px"
          borderTopWidth="1px"
          borderColor="lineSoft"
          flexWrap="wrap"
        >
          <Text fontSize="11px" color="textFaint">
            共 {state.stats.totalKeys} 枚 · 当前显示 {filtered.length} 枚
          </Text>
        </Flex>
      </Panel>
    </Flex>
  );
}
