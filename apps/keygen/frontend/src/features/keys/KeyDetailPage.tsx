import { Box, Flex, Grid, Text } from '@chakra-ui/react';
import { useApp } from '../../app/AppContext';
import { formatDate } from '../../app/appState';
import { copyWithToast } from '../../app/clipboard';
import { icons } from '../../components/ui/Icons';
import {
  KButton,
  PageHeader,
  Panel,
  SectionHeader,
  statusColor,
} from '../../components/ui/Primitives';

function shiftDate(date: string, days: number): string {
  const base = new Date(`${date.slice(0, 10)}T00:00:00`);
  if (Number.isNaN(base.getTime())) return date;
  base.setDate(base.getDate() + days);
  return formatDate(base);
}

function signedStart(serial: string): string | null {
  if (!serial.startsWith('SS2.')) return null;
  try {
    const encoded = serial.split('.')[1];
    const claims = JSON.parse(atob(encoded.replace(/-/g, '+').replace(/_/g, '/')));
    const value = claims.starts_at ?? claims.starts_on;
    return typeof value === 'string' ? value.replace('T', ' ') : null;
  } catch {
    return null;
  }
}

function Detail({ label, value }: { label: string; value: string }) {
  return (
    <Box minW="0">
      <Text fontSize="12px" color="textFaint">{label}</Text>
      <Text mt="5px" fontSize="14px" color="textMain" wordBreak="break-all">
        {value || '—'}
      </Text>
    </Box>
  );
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
  const start = signedStart(key.serial) ?? shiftDate(key.expires, 1 - key.days);

  return (
    <Flex direction="column" gap="14px" width="full" maxW="860px" mx="auto">
      <PageHeader
        compact
        eyebrow="密钥管理 / 详情"
        title="密钥详情"
        description={`签发给 ${customer?.name ?? '未知客户'} · ${key.plan}`}
        actions={
          <>
            <KButton
              variant="secondary"
              onClick={() => dispatch({ type: 'NAVIGATE', route: 'keys' })}
            >
              返回列表
            </KButton>
            <KButton
              variant="primary"
              onClick={() => void copyWithToast(key.serial, dispatch)}
            >
              <icons.copy size={13} />
              复制密钥
            </KButton>
          </>
        }
      />

      <Panel borderColor="goldDim">
        <SectionHeader title="授权信息" subtitle="LICENSE">
          <Text fontSize="12px" color={statusColor(key.status)}>
            {key.status}
          </Text>
        </SectionHeader>
        <Box px="20px" py="14px" borderBottomWidth="1px" borderColor="lineSoft">
          <Text fontSize="12px" color="textFaint">激活码</Text>
          <Text mt="5px" fontFamily="mono" fontSize="12px" color="gold" wordBreak="break-all">
            {key.serial}
          </Text>
        </Box>
        <Grid
          templateColumns={{ base: 'repeat(2, minmax(0, 1fr))', md: 'repeat(3, minmax(0, 1fr))' }}
          gap="18px 24px"
          px="20px"
          py="18px"
        >
          <Detail label="客户" value={customer?.name ?? '—'} />
          <Detail label="开始时间" value={start} />
          <Detail label="截止时间" value={key.expires.replace('T', ' ')} />
          <Detail label="授权天数" value={`${key.days} 天`} />
          <Detail label="签发时间" value={key.soldAt} />
          <Detail label="绑定方式" value="一机一码" />
        </Grid>
        <Box borderTopWidth="1px" borderColor="lineSoft" px="20px" py="16px">
          <Detail label="绑定机器码" value={key.machine} />
        </Box>
        {key.note ? (
          <Box borderTopWidth="1px" borderColor="lineSoft" px="20px" py="16px">
            <Detail label="备注" value={key.note} />
          </Box>
        ) : null}
      </Panel>
    </Flex>
  );
}
