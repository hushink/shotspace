import { Box, Flex, Text } from '@chakra-ui/react';
import { Copy, KeyRound } from 'lucide-react';
import type { LicenseStatus } from '../../app/licenseApi';
import {
  KButton,
  PageHeader,
  Panel,
  SectionHeader,
} from '../../components/ui/Primitives';
import { useMachineCodeCopy } from '../license/useMachineCodeCopy';

const planNames: Record<NonNullable<LicenseStatus['plan']>, string> = {
  trial: '体验版',
  basic: '基础版',
  pro: '专业版',
  superadmin: '超级管理员',
};

function Detail({ label, value }: { label: string; value: string }) {
  return (
    <Box bg="panel" p="12px 16px" minW="0">
      <Text fontSize="11px" color="textFaint">
        {label}
      </Text>
      <Text mt="5px" fontSize="14px" color="textMain" wordBreak="break-all">
        {value}
      </Text>
    </Box>
  );
}

export function RealAuthorizationPage({
  status,
  onChangeKey,
}: {
  status: LicenseStatus | null;
  onChangeKey: () => void;
}) {
  const isActive = status?.mode === 'active';
  const plan = status?.plan ? planNames[status.plan] : '未授权';
  const machine = status?.machineCode ?? '无法读取设备标识';
  const { copyMachineCode, copyLabel } = useMachineCodeCopy();

  return (
    <Flex
      direction="column"
      width="full"
      minH="full"
      p={{ base: '16px', lg: '20px 28px' }}
      gap="16px"
    >
      <PageHeader
        path="设置 / 授权 · LICENSE"
        title="授权与设备"
        subtitle="本地验证签名、设备与有效期"
        actions={
          <KButton
            variant="primary"
            fontSize="16px"
            fontWeight="bold"
            px="18px"
            disabled={!status?.machineCode}
            onClick={() => void copyMachineCode(status?.machineCode ?? '')}
          >
            <Copy size={16} />
            {copyLabel}
          </KButton>
        }
      />

      <Flex
        bg={isActive ? 'goldWash' : 'amberWash'}
        borderWidth="1px"
        borderColor={isActive ? 'goldDim' : 'amber'}
        px="20px"
        py="16px"
        align="center"
        gap="16px"
        flexWrap="wrap"
      >
        <Box minW="180px" flex="1">
          <Text color={isActive ? 'gold' : 'amber'} fontSize="12px">
            当前授权
          </Text>
          <Text
            color="textMain"
            fontFamily="heading"
            fontSize="24px"
            fontWeight="600"
          >
            {isActive
              ? `${plan} · 已激活`
              : status?.mode === 'grace'
                ? `${plan} · 只读宽限期`
                : '未激活'}
          </Text>
        </Box>
        <Detail label="截止时间" value={status?.expiresAt?.replace('T', ' ') ?? status?.expiresOn ?? '—'} />
        <Detail
          label="剩余天数"
          value={`${Math.max(0, status?.daysLeft ?? 0)} 天`}
        />
        <KButton variant="secondary" onClick={onChangeKey}>
          <KeyRound size={14} />
          更换授权码
        </KButton>
      </Flex>

      <Flex gap="16px" direction={{ base: 'column', md: 'row' }} minW="0">
        <Panel flex="1">
          <SectionHeader title="授权信息" meta="LICENSE DETAILS" />
          <Box
            display="grid"
            gridTemplateColumns={{
              base: '1fr',
              lg: 'repeat(2, minmax(0, 1fr))',
            }}
            gap="1px"
            bg="lineSoft"
            m="1px"
          >
            <Detail label="授权套餐" value={plan} />
            <Detail label="使用设备" value="仅限当前设备" />
            <Detail label="本机机器码" value={machine} />
            <Detail label="验签方式" value="Ed25519 公钥 · 离线验证" />
          </Box>
        </Panel>

        <Panel width={{ base: 'full', md: '280px' }} flexShrink={0}>
          <SectionHeader title="授权说明" meta="NOTES" />
          <Flex direction="column" gap="12px" p="16px">
            <Text fontSize="12px" color="textSub" lineHeight="1.6">
              普通授权码与机器码绑定；换设备时需要重新签发。
            </Text>
            <Text fontSize="12px" color="textSub" lineHeight="1.6">
              到期后有 7 天只读宽限期，方案数据会保留。
            </Text>
            <Text fontSize="12px" color="textSub" lineHeight="1.6">
              更换授权码后立即在本机验证，无需联网。
            </Text>
          </Flex>
        </Panel>
      </Flex>
    </Flex>
  );
}
