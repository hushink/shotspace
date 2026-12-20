import { Box, Flex, Text } from '@chakra-ui/react';
import { useApp } from '../../app/AppContext';
import { sortKeys } from '../../app/appState';
import { exportStore, isDesktop } from '../../app/backend';
import {
  downloadText,
  keysToCsv,
  serializeStoreSnapshot,
  storeFilename,
} from '../../app/storeTransfer';
import { ImportStoreButton } from '../../components/layout/ImportStoreButton';
import { icons } from '../../components/ui/Icons';
import {
  KButton,
  PageHeader,
  Panel,
  SectionHeader,
  StatGrid,
  statusColor,
} from '../../components/ui/Primitives';

function soldLabel(soldAt: string) {
  return soldAt.length > 10 ? soldAt.slice(5, 16) : soldAt;
}

export function OverviewPage() {
  const { state, dispatch } = useApp();
  const recent = sortKeys(state.keys, 'sold-new').slice(0, 6);

  const exportKeys = () => {
    const exported = downloadText(
      storeFilename('csv'),
      keysToCsv(state.keys, state.customers),
      'text/csv;charset=utf-8',
    );
    dispatch({
      type: 'SHOW_TOAST',
      message: exported ? '已导出密钥 CSV' : '当前环境不支持文件下载',
      tone: exported ? 'jade' : 'red',
    });
  };

  const backupStore = async () => {
    try {
      const json =
        (isDesktop() ? await exportStore() : null) ??
        serializeStoreSnapshot({
          customers: state.customers,
          keys: state.keys,
          stats: state.stats,
        });
      const exported = downloadText(
        storeFilename('json'),
        json,
        'application/json;charset=utf-8',
      );
      dispatch({
        type: 'SHOW_TOAST',
        message: exported ? '密钥库备份已导出' : '当前环境不支持文件下载',
        tone: exported ? 'jade' : 'red',
      });
    } catch (error) {
      dispatch({
        type: 'SHOW_TOAST',
        message: `备份失败：${String(error)}`,
        tone: 'red',
      });
    }
  };

  return (
    <Flex direction="column" gap="14px" minH="full">
      <PageHeader
        eyebrow="密钥中心 / OVERVIEW"
        title="概览"
        description="设置生效开始与结束日期，绑定客户与机器码后签发并锁定"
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

      <StatGrid
        items={[
          {
            label: '已签发',
            value: state.stats.totalKeys,
            hint: '本机密钥库',
          },
          {
            label: '客户',
            value: state.stats.totalCustomers,
            hint: '已交付',
            tone: 'gold',
          },
          {
            label: '在售中',
            value: state.stats.activeKeys,
            hint: '未到期',
            tone: 'jade',
          },
          {
            label: '7 天内到期',
            value: state.stats.expiringKeys,
            hint: '提醒签发新码',
            tone: 'amber',
          },
        ]}
      />

      <Panel flex="1" display="flex" flexDirection="column" overflow="hidden">
        <SectionHeader
          title="最近签发"
          subtitle={`RECENT · ${state.stats.totalKeys} 枚`}
        >
          <KButton
            variant="secondary"
            size="sm"
            borderWidth="0"
            color="gold"
            px="4px"
            onClick={() => dispatch({ type: 'NAVIGATE', route: 'keys' })}
          >
            查看全部 →
          </KButton>
        </SectionHeader>

        <Box overflowX="auto">
          <Box role="table" minW="900px">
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
                ['绑定机器码', '170px'],
                ['客户', '100px'],
                ['到期', '110px'],
                ['状态', '90px'],
                ['生成时间', '100px'],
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

            {recent.map((key) => {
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
                  <Flex role="cell" flex="1" minW="0" align="center">
                    <Box
                      as="button"
                      maxW="full"
                      overflow="hidden"
                      textOverflow="ellipsis"
                      whiteSpace="nowrap"
                      title={key.serial}
                      fontFamily="mono"
                      fontSize="9.5px"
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
                      {key.plan} {key.days} 天
                    </Text>
                  </Flex>
                  <Flex role="cell" width="170px" flexShrink={0}>
                    <Text
                      fontFamily="mono"
                      fontSize="9px"
                      color="textFaint"
                      truncate
                    >
                      {key.machine
                        ? `${key.machine.slice(0, 4)}-…-${key.machine.slice(-4)}`
                        : '—'}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="100px" flexShrink={0}>
                    <Text fontSize="10.5px" color="textSub" truncate>
                      {customer?.name ?? '—'}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="110px" flexShrink={0}>
                    <Text fontFamily="mono" fontSize="9px" color="textSub">
                      {key.expires.slice(0, 10)}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="90px" flexShrink={0}>
                    <Text fontSize="10px" color={statusColor(key.status)}>
                      {key.status}
                    </Text>
                  </Flex>
                  <Flex role="cell" width="100px" flexShrink={0}>
                    <Text fontFamily="mono" fontSize="8.5px" color="textFaint">
                      {soldLabel(key.soldAt)}
                    </Text>
                  </Flex>
                </Flex>
              );
            })}
          </Box>
        </Box>

        <Box flex="1" />

        <Flex
          align="center"
          justify="space-between"
          gap="12px"
          px="18px"
          py="9px"
          borderTopWidth="1px"
          borderColor="lineSoft"
        >
          <Text fontFamily="mono" fontSize="8.5px" color="textFaint">
            密钥库本地存储 · 导出需二次确认
          </Text>
          <Flex gap="14px" align="center">
            <KButton
              variant="secondary"
              size="sm"
              borderWidth="0"
              px="4px"
              color="textSub"
              onClick={() => void backupStore()}
            >
              备份密钥库
            </KButton>
            <KButton
              variant="secondary"
              size="sm"
              borderWidth="0"
              px="4px"
              color="gold"
              onClick={exportKeys}
            >
              导出 CSV
            </KButton>
          </Flex>
        </Flex>
      </Panel>
    </Flex>
  );
}
