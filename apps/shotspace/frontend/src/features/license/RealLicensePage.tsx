import { Box, Flex, Input, Text, Textarea } from '@chakra-ui/react';
import { Copy, FileUp, KeyRound, Lock } from 'lucide-react';
import { useRef, useState } from 'react';
import type { LicenseStatus } from '../../app/licenseApi';
import { Brand } from '../../components/layout/Brand';
import { KButton, MonoText } from '../../components/ui/Primitives';
import { LicenseTitleBar } from './LicensePage';
import { useMachineCodeCopy } from './useMachineCodeCopy';

const planNames: Record<NonNullable<LicenseStatus['plan']>, string> = {
  trial: '体验版',
  basic: '基础版',
  pro: '专业版',
  superadmin: '超级管理员',
};

export function RealLicensePage({
  status,
  onActivate,
  onBack,
}: {
  status: LicenseStatus | null;
  onActivate: (serial: string) => Promise<void>;
  onBack?: () => void;
}) {
  const [serial, setSerial] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const grace = status?.mode === 'grace';
  const { copyMachineCode, copyLabel } = useMachineCodeCopy();

  const submit = async (value: string) => {
    if (!value.trim()) {
      setError('请输入授权码或导入 .lic 文件');
      return;
    }
    setBusy(true);
    setError('');
    try {
      await onActivate(value.trim());
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Flex
      width="full"
      height="full"
      minH="0"
      overflow="hidden"
      bg="ink"
      direction="column"
    >
      <LicenseTitleBar
        caption={`传奇助手 · 授权 / ${grace ? '只读宽限期' : '需要激活'}`}
      />
      <Flex
        borderWidth="1px"
        borderColor="#8B724340"
        mx={{ base: '16px', md: '28px' }}
        mb="16px"
        flex="1"
        minH="0"
        direction="column"
      >
        <Flex
          align="center"
          justify="space-between"
          p={{ base: '12px 16px', md: '16px 24px' }}
          gap="12px"
        >
          <Brand variant="license" />
          <Flex
            px="12px"
            py="6px"
            bg="redWash"
            borderWidth="1px"
            borderColor="#5A2A22"
            align="center"
            gap="8px"
          >
            <Box boxSize="5px" borderRadius="full" bg="red" />
            <Text fontSize="11px" color="red">
              {grace ? '只读模式' : '窗口已锁定'}
            </Text>
          </Flex>
        </Flex>

        <Flex
          flex="1"
          minH="0"
          overflowY="auto"
          align="center"
          direction="column"
          px="20px"
          py="8px"
        >
          <Flex
            width="full"
            maxW="600px"
            direction="column"
            align="center"
            gap="8px"
            my="auto"
          >
            <Flex
              boxSize="42px"
              bg="redWash"
              borderWidth="1px"
              borderColor="#5A2A22"
              align="center"
              justify="center"
            >
              <Lock size={22} color="var(--chakra-colors-red)" />
            </Flex>
            <Text fontSize="11px" color="red" letterSpacing="3px">
              LICENSE · 本地验签激活
            </Text>
            <Text
              as="h1"
              fontFamily="heading"
              fontSize={{ base: '26px', md: '32px' }}
              fontWeight="600"
              color="textMain"
              textAlign="center"
            >
              {grace ? '授权已到期' : '需要激活才能使用'}
            </Text>
            <Text
              fontSize="13px"
              color="textSub"
              textAlign="center"
              lineHeight="1.6"
            >
              {grace
                ? '请更换授权码。宽限期内可查看配置，本地数据会保留。'
                : '输入授权中心签发的授权码，本机验签后解锁工作台、方案设置与窗口控制。'}
            </Text>

            <Box
              width="full"
              bg="panel"
              borderWidth="1px"
              borderColor="line"
              p="14px 18px"
            >
              <Flex
                align="center"
                justify="space-between"
                gap="12px"
                flexWrap="wrap"
              >
                <Text fontSize="12px" color="textFaint" letterSpacing="1px">
                  本机机器码
                </Text>
                <KButton
                  variant="primary"
                  fontSize="16px"
                  fontWeight="bold"
                  px="16px"
                  disabled={!status?.machineCode}
                  onClick={() =>
                    void copyMachineCode(status?.machineCode ?? '')
                  }
                >
                  <Copy size={16} />
                  {copyLabel}
                </KButton>
              </Flex>
              <MonoText
                display="block"
                mt="9px"
                fontSize={{ base: '13px', md: '17px' }}
                color="textMain"
                wordBreak="break-all"
              >
                {status?.machineCode ?? '无法读取设备标识'}
              </MonoText>
            </Box>

            <Box width="full">
              <Flex justify="space-between" align="center" mb="8px">
                <Text fontSize="13px" color="textSub">
                  授权码
                </Text>
                <KButton
                  variant="ghost"
                  size="sm"
                  onClick={() =>
                    void navigator.clipboard
                      .readText()
                      .then((text) => setSerial(text.trim()))
                      .catch((reason) => setError(String(reason)))
                  }
                >
                  粘贴
                </KButton>
              </Flex>
              <Flex
                bg="panel"
                borderWidth="1px"
                borderColor="goldDim"
                p="12px"
                gap="10px"
                align="flex-start"
              >
                <KeyRound size={16} color="var(--chakra-colors-gold-dim)" />
                <Textarea
                  aria-label="授权码"
                  value={serial}
                  onChange={(event) => {
                    setSerial(event.target.value);
                    setError('');
                  }}
                  placeholder="粘贴 SS2 开头的授权码，或导入 .lic 文件"
                  rows={2}
                  maxLength={1024}
                  fontFamily="mono"
                  fontSize="13px"
                  color="textMain"
                  bg="transparent"
                  border="none"
                  resize="vertical"
                  p="0"
                  _focus={{ outline: 'none', boxShadow: 'none' }}
                />
              </Flex>
              <Text
                color="textFaint"
                fontSize="10px"
                textAlign="right"
                mt="4px"
              >
                {serial.length} / 1024
              </Text>
            </Box>

            {error && (
              <Text
                role="alert"
                color="red"
                fontSize="12px"
                alignSelf="flex-start"
              >
                {error}
              </Text>
            )}
            <KButton
              variant="primary"
              size="hero"
              width="full"
              disabled={busy}
              onClick={() => void submit(serial)}
            >
              <KeyRound size={16} />
              {busy ? '正在验证…' : grace ? '更换并激活' : '激活并进入工作台'}
            </KButton>
            <Flex gap="12px" align="center" flexWrap="wrap" justify="center">
              <KButton
                variant="ghost"
                size="sm"
                onClick={() => fileInput.current?.click()}
              >
                <FileUp size={14} />
                导入 .lic 文件
              </KButton>
              {onBack && (
                <KButton variant="ghost" size="sm" onClick={onBack}>
                  返回工作台
                </KButton>
              )}
            </Flex>
          </Flex>
        </Flex>

        <Flex
          borderTopWidth="1px"
          borderColor="lineSoft"
          px="20px"
          py="10px"
          gap="20px"
          flexWrap="wrap"
          flexShrink={0}
        >
          <Text fontSize="11px" color="textFaint">
            授权状态{' '}
            <Text as="span" color="textSub">
              {grace ? '只读宽限期' : '未激活'}
            </Text>
          </Text>
          <Text fontSize="11px" color="textFaint">
            套餐{' '}
            <Text as="span" color="textSub">
              {status?.plan ? planNames[status.plan] : '—'}
            </Text>
          </Text>
          <Text fontSize="11px" color="textFaint">
            设备{' '}
            <Text as="span" color="textSub">
              本机
            </Text>
          </Text>
          <Text fontSize="11px" color="textFaint">
            有效期{' '}
            <Text as="span" color="textSub">
              {status?.expiresAt?.replace('T', ' ') ?? status?.expiresOn ?? '—'}
            </Text>
          </Text>
        </Flex>
      </Flex>
      <Input
        ref={fileInput}
        type="file"
        accept=".lic,text/plain"
        display="none"
        onChange={(event) => {
          const file = event.target.files?.[0];
          if (file)
            void file
              .text()
              .then((value) => {
                setSerial(value.trim());
                void submit(value);
              })
              .catch((reason) => setError(String(reason)));
          event.target.value = '';
        }}
      />
    </Flex>
  );
}
