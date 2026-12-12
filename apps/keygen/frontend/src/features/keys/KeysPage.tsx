import { Box, Flex, Text } from '@chakra-ui/react';
import { useApp } from '../../app/AppContext';
import { keyMatchesFilter, keyMatchesSearch } from '../../app/appState';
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
  return soldAt.length > 10 ? soldAt.slice(5) : soldAt;
}

export function KeysPage() {
  const { state, dispatch } = useApp();
  const filtered = state.keys.filter((key) => {
    const customer = state.customers.find((item) => item.id === key.customerId);
    return (
      keyMatchesFilter(key, state.keyFilter) &&
      keyMatchesSearch(key, customer?.name ?? '', state.search)
    );
  });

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
    <Flex direction="column" gap="20px" height="full">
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
            placeholder="搜索密钥 / 机器码 / 客户"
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
        <Text
          fontFamily="mono"
          fontSize="8.5px"
          color="textFaint"
          whiteSpace="nowrap"
        >
          按生成时间倒序
        </Text>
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
          <Box role="table" minW="1060px">
            <Flex
              role="row"
              gap="12px"
              px="18px"
              py="9px"
              borderBottomWidth="1px"
              borderColor="lineSoft"
            >
              {[
                ['密钥', '190px'],
                ['套餐', '100px'],
                ['绑定机器码', '150px'],
                ['客户', '120px'],
                ['售出时间', '110px'],
                ['到期', '100px'],
                ['窗口', '60px'],
                ['状态', '74px'],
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
                  gap="12px"
                  px="18px"
                  py="10px"
                  borderBottomWidth="1px"
                  borderColor="lineSoft"
                  align="center"
                  _hover={{ bg: 'panelHi' }}
                >
                  <Flex
                    role="cell"
                    width="190px"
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
                  <Flex role="cell" width="100px" flexShrink={0}>
                    <Text fontSize="10px" color="textSub" truncate>
                      {key.plan}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="150px" flexShrink={0}>
                    <Text
                      fontFamily="mono"
                      fontSize="9px"
                      color="textFaint"
                      truncate
                    >
                      {shortMachine(key.machine)}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="120px" flexShrink={0}>
                    <Text fontSize="10px" color="textSub" truncate>
                      {customer?.name ?? '—'}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="110px" flexShrink={0}>
                    <Text fontFamily="mono" fontSize="8.5px" color="textFaint">
                      {soldLabel(key.soldAt)}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="100px" flexShrink={0}>
                    <Text fontFamily="mono" fontSize="8.5px" color="textSub">
                      {key.expires}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="60px" flexShrink={0}>
                    <Text fontFamily="mono" fontSize="9px" color="textSub">
                      {key.windows}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="74px" flexShrink={0}>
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
          <Text fontFamily="mono" fontSize="8.5px" color="textFaint">
            共 {state.stats.totalKeys} 枚 · 当前筛选 {filtered.length} 枚 · 已选
            0
          </Text>
          <Flex gap="6px" align="center">
            {['‹', '1', '2', '3', '…', '13', '›'].map((page, index) => (
              <Flex
                as="button"
                key={`${page}-${index}`}
                boxSize="22px"
                align="center"
                justify="center"
                borderWidth="1px"
                borderColor={page === '1' ? 'line' : 'transparent'}
                color={page === '1' ? 'gold' : 'textFaint'}
                fontFamily="mono"
                fontSize="9px"
                _hover={{ borderColor: 'line', color: 'textSub' }}
                aria-label={`第 ${page} 页`}
              >
                {page}
              </Flex>
            ))}
          </Flex>
        </Flex>
      </Panel>
    </Flex>
  );
}
