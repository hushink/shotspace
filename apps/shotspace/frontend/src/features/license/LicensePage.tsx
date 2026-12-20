import { Box, chakra, Flex, Input, Text } from '@chakra-ui/react';
import {
  CheckCircle2,
  Clock3,
  FileUp,
  KeyRound,
  LoaderCircle,
  Lock,
  Maximize2,
  MessageCircle,
  Minus,
  ShieldCheck,
  X,
  XCircle,
} from 'lucide-react';
import { useState } from 'react';
import { MACHINE_CODE } from '../../app/mockData';
import type { LicenseMode } from '../../app/types';
import { runWindowAction } from '../../app/windowControls';
import { Brand } from '../../components/layout/Brand';
import { Dot, KButton, MonoText, Tag } from '../../components/ui/Primitives';
import { useMachineCodeCopy } from './useMachineCodeCopy';

const goldBorder = '#8B724340';
const redBorder = '#5A2A22';

export function LicenseTitleBar({ caption }: { caption: string }) {
  const controls = [
    ['最小化', 'minimize', <Minus key="minus" size={12} />],
    ['最大化或还原', 'toggle-maximize', <Maximize2 key="maximize" size={11} />],
    ['关闭窗口', 'close', <X key="x" size={12} />],
  ] as const;
  return (
    <Flex
      height="48px"
      px={{ base: '16px', lg: '28px' }}
      justify="space-between"
      align="center"
      flexShrink={0}
      userSelect="none"
      onPointerDown={(event) => {
        if ((event.target as HTMLElement).closest('button')) return;
        void runWindowAction('drag');
      }}
    >
      <Flex align="center" gap="10px">
        <Box
          width="12px"
          height="12px"
          display="grid"
          gridTemplateColumns="repeat(3, 2px)"
          gridAutoRows="2px"
          columnGap="3px"
          rowGap="2px"
          alignContent="center"
          justifyContent="center"
          flexShrink={0}
        >
          {[0, 1, 2, 3, 4, 5].map((dot) => (
            <Box key={dot} boxSize="2px" borderRadius="full" bg="goldDim" />
          ))}
        </Box>
        <Text
          fontSize="10px"
          color="textSub"
          letterSpacing="1.7px"
          whiteSpace="nowrap"
        >
          {caption}
        </Text>
      </Flex>
      <Flex align="center" gap="2px">
        {controls.map(([label, action, icon]) => (
          <chakra.button
            key={label}
            type="button"
            aria-label={label}
            display="flex"
            alignItems="center"
            justifyContent="center"
            boxSize="26px"
            borderRadius="2px"
            color="textFaint"
            cursor="pointer"
            _hover={{ color: 'textMain', bg: 'panelHi' }}
            onClick={() => void runWindowAction(action)}
          >
            {icon}
          </chakra.button>
        ))}
      </Flex>
    </Flex>
  );
}

function LicenseFrame({
  children,
  badge,
  badgeTone,
  caption,
  footer,
}: {
  children: React.ReactNode;
  badge: string;
  badgeTone: 'red' | 'amber' | 'jade' | 'gold';
  caption: string;
  footer: {
    status: string;
    plan: string;
    device: string;
    validity: string;
  };
}) {
  const badgeStyles = {
    red: { bg: 'redWash', borderColor: redBorder, color: 'red', dot: 'red' },
    amber: {
      bg: 'amberWash',
      borderColor: '#5A4222',
      color: 'amber',
      dot: 'amber',
    },
    jade: {
      bg: 'jadeWash',
      borderColor: '#2E4A3A',
      color: 'jade',
      dot: 'jade',
    },
    gold: {
      bg: 'goldWash',
      borderColor: 'goldDim',
      color: 'gold',
      dot: 'gold',
    },
  } as const;
  const tone = badgeStyles[badgeTone];

  return (
    <Flex
      width="100%"
      maxW="1440px"
      minH={{ base: '100%', lg: '960px' }}
      height={{ base: 'auto', lg: '960px' }}
      bg="ink"
      direction="column"
      flexShrink={0}
    >
      <LicenseTitleBar caption={caption} />
      <Box
        position="relative"
        width={{ base: 'calc(100% - 32px)', lg: 'calc(100% - 96px)' }}
        minH={{ base: 'calc(100vh - 64px)', lg: undefined }}
        height={{ base: 'auto', lg: '864px' }}
        mx={{ base: '16px', lg: '48px' }}
        flexShrink={0}
        borderWidth="1px"
        borderColor={goldBorder}
        display="flex"
        flexDirection="column"
        alignItems="center"
        py={{ base: '16px', lg: '0' }}
      >
        <Box
          position="absolute"
          left="40px"
          top="36px"
          display={{ base: 'none', lg: 'block' }}
        >
          <Brand variant="license" />
        </Box>

        <Flex
          position={{ base: 'static', lg: 'absolute' }}
          right={{ base: 'auto', lg: '69px' }}
          top={{ base: 'auto', lg: '40px' }}
          height="27px"
          px="12px"
          gap="8px"
          align="center"
          bg={tone.bg}
          borderWidth="1px"
          borderColor={tone.borderColor}
          borderRadius="1px"
          alignSelf={{ base: 'flex-end', lg: 'auto' }}
          mr={{ base: '16px', lg: '0' }}
        >
          <Dot tone={tone.dot} />
          <Text fontSize="10.5px" color={tone.color} letterSpacing="1px">
            {badge}
          </Text>
        </Flex>

        {children}

        <Flex
          position={{ base: 'static', lg: 'absolute' }}
          left="0"
          bottom="0"
          width="full"
          height={{ base: 'auto', lg: '45px' }}
          borderTopWidth="1px"
          borderColor="lineSoft"
          flexWrap={{ base: 'wrap', lg: 'nowrap' }}
          mt={{ base: 'auto', lg: '0' }}
        >
          {[
            ['授权状态', footer.status],
            ['套餐', footer.plan],
            ['设备', footer.device],
            ['有效期', footer.validity],
          ].map(([label, value], index) => (
            <Flex key={label} flex={{ base: '1 1 45%', lg: '1' }} minW="0">
              <Flex
                flex="1"
                align="center"
                px={{ base: '12px', lg: '40px' }}
                py={{ base: '8px', lg: '0' }}
                gap="10px"
                minW="0"
              >
                <Text fontSize="11px" color="textFaint" whiteSpace="nowrap">
                  {label}
                </Text>
                <Box flex="1" height="1px" minW="0" />
                <Text
                  fontSize="11.5px"
                  color="textSub"
                  whiteSpace="nowrap"
                  fontFamily={
                    label === '套餐' || label === '有效期' ? 'mono' : 'body'
                  }
                >
                  {value}
                </Text>
              </Flex>
              {index < 3 ? (
                <Box
                  width="1px"
                  height="45px"
                  bg="lineSoft"
                  flexShrink={0}
                  display={{ base: 'none', lg: 'block' }}
                />
              ) : null}
            </Flex>
          ))}
        </Flex>
      </Box>
    </Flex>
  );
}

function ActivationBadge({
  tone,
  icon,
}: {
  tone: 'red' | 'amber' | 'gold' | 'jade';
  icon: 'lock' | 'shield' | 'check' | 'x';
}) {
  const palette = {
    red: { bg: 'redWash', border: redBorder, color: 'red' },
    amber: { bg: 'amberWash', border: '#5A4222', color: 'amber' },
    gold: { bg: 'goldWash', border: 'goldDim', color: 'gold' },
    jade: { bg: 'jadeWash', border: '#2E4A3A', color: 'jade' },
  } as const;
  const p = palette[tone];
  return (
    <Flex
      boxSize={{ base: '42px', lg: '64px' }}
      bg={p.bg}
      borderWidth="1px"
      borderColor={p.border}
      align="center"
      justify="center"
      flexShrink={0}
    >
      {icon === 'lock' ? (
        <Lock size={26} color={`var(--chakra-colors-${p.color})`} />
      ) : null}
      {icon === 'shield' ? (
        <ShieldCheck size={26} color={`var(--chakra-colors-${p.color})`} />
      ) : null}
      {icon === 'check' ? (
        <CheckCircle2 size={26} color={`var(--chakra-colors-${p.color})`} />
      ) : null}
      {icon === 'x' ? (
        <XCircle size={26} color={`var(--chakra-colors-${p.color})`} />
      ) : null}
    </Flex>
  );
}

function MachineCodePanel() {
  const { copyMachineCode, copyLabel } = useMachineCodeCopy();
  return (
    <Box
      width="full"
      bg="panel"
      borderWidth="1px"
      borderColor="line"
      p={{ base: '10px 14px', lg: '16px 20px' }}
    >
      <Flex justify="space-between" align="center" gap="10px" height="17px">
        <Text
          fontSize="10.5px"
          color="textFaint"
          letterSpacing="1.4px"
          lineHeight="15px"
        >
          本机机器码
        </Text>
        <chakra.button
          type="button"
          fontSize="12px"
          color="gold"
          cursor="pointer"
          lineHeight="17px"
          onClick={() => void copyMachineCode(MACHINE_CODE)}
        >
          {copyLabel}
        </chakra.button>
      </Flex>
      <MonoText
        display="block"
        mt={{ base: '6px', lg: '10px' }}
        fontSize={{ base: '16px', lg: '20px' }}
        color="textMain"
        letterSpacing="2px"
        whiteSpace="nowrap"
        lineHeight="26px"
      >
        {MACHINE_CODE}
      </MonoText>
    </Box>
  );
}

function SerialField({
  label,
  value,
  onChange,
  placeholder,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
}) {
  return (
    <Box width="full">
      <Flex justify="space-between" align="center" gap="10px" height="18px">
        <Text fontSize="12.5px" color="textSub">
          {label}
        </Text>
        <chakra.button
          type="button"
          fontSize="12px"
          color="gold"
          cursor="pointer"
          onClick={() => {
            if (navigator.clipboard?.readText) {
              void navigator.clipboard
                .readText()
                .then((text) => onChange(text.trim()))
                .catch(() => undefined);
            }
          }}
        >
          粘贴
        </chakra.button>
      </Flex>
      <Flex
        mt={{ base: '6px', lg: '10px' }}
        height={{ base: '64px', lg: '94px' }}
        bg="panel"
        borderWidth="1px"
        borderColor="goldDim"
        direction="column"
        px={{ base: '12px', lg: '16px' }}
        py={{ base: '6px', lg: '12px' }}
        gap={{ base: '2px', lg: '6px' }}
        position="relative"
      >
        <Flex align="center" gap="10px" flex="1">
          <KeyRound size={14} color="var(--chakra-colors-gold-dim)" />
          <Input
            aria-label={label}
            value={value}
            maxLength={64}
            autoFocus
            placeholder={placeholder}
            flex="1"
            minW="0"
            height="24px"
            p="0"
            border="none"
            bg="transparent"
            fontFamily="mono"
            fontSize="14px"
            letterSpacing="1.4px"
            color="textMain"
            _placeholder={{ color: 'textFaint' }}
            _focus={{ outline: 'none', boxShadow: 'none' }}
            onChange={(event) => onChange(event.currentTarget.value)}
          />
        </Flex>
        <Flex align="center" gap="8px">
          <Text fontSize="9px" color="textFaint" lineHeight="1.4" flex="1">
            支持多行粘贴 · 自动清理空格与换行 · 最长 64 位
          </Text>
          <MonoText fontSize="9.5px" color="textFaint" whiteSpace="nowrap">
            {value.length} / 64
          </MonoText>
        </Flex>
      </Flex>
    </Box>
  );
}

function SecondaryLinks({
  contact = 'gold',
  onContact,
  onTrial,
  onImport,
}: {
  contact?: 'gold' | 'sub';
  onContact?: () => void;
  onTrial?: () => void;
  onImport?: () => void;
}) {
  return (
    <Flex
      align="center"
      justify="center"
      gap={{ base: '8px', lg: '14px' }}
      width="full"
      py="9px"
      flexWrap="wrap"
    >
      <Text fontSize="11px" color="textFaint" whiteSpace="nowrap">
        还没有序列号？
      </Text>
      <chakra.button
        type="button"
        display="flex"
        alignItems="center"
        gap="6px"
        cursor="pointer"
        onClick={onContact}
      >
        <MessageCircle size={12} color="var(--chakra-colors-gold)" />
        <Text fontSize="11.5px" color={contact === 'gold' ? 'gold' : 'textSub'}>
          联系客服购买
        </Text>
      </chakra.button>
      <Box width="1px" height="10px" bg="line" />
      <chakra.button
        type="button"
        display="flex"
        alignItems="center"
        gap="6px"
        cursor="pointer"
        onClick={onTrial}
      >
        <Clock3 size={12} color="var(--chakra-colors-text-sub)" />
        <Text fontSize="11.5px" color="textSub">
          体验 7 天（限一次）
        </Text>
      </chakra.button>
      <Box width="1px" height="10px" bg="line" />
      <chakra.button
        type="button"
        display="flex"
        alignItems="center"
        gap="6px"
        cursor="pointer"
        onClick={onImport}
      >
        <FileUp size={12} color="var(--chakra-colors-text-sub)" />
        <Text fontSize="11.5px" color="textSub">
          导入 .lic 文件
        </Text>
      </chakra.button>
    </Flex>
  );
}

function LicenseLock({ onActivate }: { onActivate: () => void }) {
  const [serial, setSerial] = useState('');
  const [error, setError] = useState<string | null>(null);

  const submit = () => {
    const value = serial.trim();
    if (!value) {
      setError('请输入序列号');
      return;
    }
    onActivate();
  };

  return (
    <LicenseFrame
      badge="窗口已锁定"
      badgeTone="red"
      caption="传奇助手 · 授权 / 需要激活"
      footer={{
        status: '未激活',
        plan: '—',
        device: '本机 · 未绑定',
        validity: '0 天',
      }}
    >
      <Flex
        position={{ base: 'static', lg: 'absolute' }}
        left={{ base: 'auto', lg: '400px' }}
        top={{ base: 'auto', lg: '128px' }}
        width={{ base: '100%', lg: '640px' }}
        maxW="640px"
        direction="column"
        align="center"
        gap={{ base: '8px', lg: '18px' }}
        px={{ base: '16px', lg: '0' }}
      >
        <ActivationBadge tone="red" icon="lock" />
        <Text
          fontSize="10.5px"
          color="red"
          letterSpacing="3px"
          lineHeight="15px"
        >
          LICENSE · 本地验签激活
        </Text>
        <Text
          as="h1"
          fontFamily="heading"
          fontSize={{ base: '26px', lg: '36px' }}
          fontWeight="600"
          color="textMain"
          letterSpacing="1.5px"
          lineHeight={{ base: '36px', lg: '52px' }}
        >
          需要激活才能使用
        </Text>
        <Text
          width={{ base: '100%', lg: '480px' }}
          fontSize="13.5px"
          color="textSub"
          lineHeight="24px"
          textAlign="center"
        >
          输入与这台机器绑定的序列号，本地验签后解锁工作台、方案设置与窗口控制。
        </Text>
        <MachineCodePanel />
        <SerialField
          label="序列号"
          value={serial}
          placeholder="粘贴序列号，或导入 .lic 文件"
          onChange={(value) => {
            setSerial(value);
            setError(null);
          }}
        />
        {error ? (
          <Text fontSize="10px" color="red" display="block" mt="-8px">
            {error}
          </Text>
        ) : null}
        <KButton
          variant="primary"
          size="hero"
          width="full"
          gap="9px"
          onClick={submit}
        >
          <KeyRound size={16} />
          激活并进入工作台
        </KButton>
        <Text fontSize="10px" color="textFaint" letterSpacing="0.4px">
          授权为必填步骤，不可跳过 · 本地验签约 1 秒
        </Text>
        <SecondaryLinks />
      </Flex>
    </LicenseFrame>
  );
}

function LicenseGrace({ onActivate }: { onActivate: () => void }) {
  const [serial, setSerial] = useState('');
  const [error, setError] = useState<string | null>(null);

  const submit = () => {
    if (!serial.trim()) {
      setError('请输入新序列号');
      return;
    }
    onActivate();
  };

  return (
    <LicenseFrame
      badge="只读模式"
      badgeTone="red"
      caption="传奇助手 · 授权 / 宽限期只读"
      footer={{
        status: '已过期',
        plan: 'PRO · 365 天',
        device: '本机 1 台',
        validity: '宽限 4 / 7 天',
      }}
    >
      <Flex
        position={{ base: 'static', lg: 'absolute' }}
        left={{ base: 'auto', lg: '400px' }}
        top={{ base: 'auto', lg: '142px' }}
        width={{ base: '100%', lg: '640px' }}
        maxW="640px"
        direction="column"
        align="center"
        gap={{ base: '8px', lg: '14px' }}
        px={{ base: '16px', lg: '0' }}
      >
        <ActivationBadge tone="red" icon="lock" />
        <Text fontSize="10.5px" color="amber" letterSpacing="3px">
          LICENSE · 宽限期第 4 天
        </Text>
        <Text
          as="h1"
          fontFamily="heading"
          fontSize={{ base: '26px', lg: '36px' }}
          fontWeight="600"
          color="textMain"
          letterSpacing="1.5px"
          lineHeight={{ base: '36px', lg: '52px' }}
        >
          授权已过期
        </Text>
        <Text
          width={{ base: '100%', lg: '480px' }}
          fontSize="13.5px"
          color="textSub"
          lineHeight="1.8"
          textAlign="center"
        >
          密钥已于 2025-11-20
          到期。宽限期内只能查看配置、日志与历史轮次，不能运行自动化任务。
        </Text>
        <MachineCodePanel />
        <SerialField
          label="新序列号"
          value={serial}
          placeholder="粘贴新的序列号"
          onChange={(value) => {
            setSerial(value);
            setError(null);
          }}
        />
        {error ? (
          <Text fontSize="10px" color="red" display="block" mt="-6px">
            {error}
          </Text>
        ) : null}
        <KButton
          variant="primary"
          size="hero"
          width="full"
          gap="9px"
          onClick={submit}
        >
          <KeyRound size={16} />
          更换并激活
        </KButton>
        <Text fontSize="10px" color="textFaint">
          宽限期结束后窗口完全锁定 · 本地数据全部保留
        </Text>
        <SecondaryLinks />
      </Flex>
    </LicenseFrame>
  );
}

type ChangePhase = 'input' | 'verifying' | 'success' | 'failure';

function ChangeStateCard({
  phase,
  onClose,
  onRetry,
}: {
  phase: ChangePhase;
  onClose: () => void;
  onRetry: () => void;
}) {
  const success = phase === 'success';
  const failure = phase === 'failure';
  return (
    <Flex
      position={{ base: 'static', lg: 'absolute' }}
      left={{ base: 'auto', lg: '390px' }}
      top={{ base: 'auto', lg: '230px' }}
      width={{ base: 'calc(100% - 32px)', lg: '660px' }}
      bg="panel"
      borderWidth="1px"
      borderColor={failure ? 'red' : 'line'}
      direction="column"
      role="dialog"
      aria-label={
        phase === 'verifying' ? '正在校验' : success ? '授权已恢复' : '更换失败'
      }
    >
      <Flex
        align="center"
        gap="10px"
        height="52px"
        px="20px"
        borderBottomWidth="1px"
        borderColor="lineSoft"
      >
        <Box
          width="2px"
          height="14px"
          bg={failure ? 'red' : success ? 'jade' : 'gold'}
        />
        <Text fontSize="13.5px" color="textMain">
          {phase === 'verifying'
            ? '正在校验'
            : success
              ? '授权已恢复'
              : '更换失败'}
        </Text>
        <Box flex="1" />
        <MonoText fontSize="9px" color="textFaint">
          {phase === 'verifying'
            ? 'LOCAL VERIFY'
            : success
              ? 'RESTORED'
              : 'FAILED'}
        </MonoText>
      </Flex>
      <Flex direction="column" gap="14px" p="20px">
        {phase === 'verifying' ? (
          <>
            <Flex align="center" gap="10px">
              <LoaderCircle size={16} color="var(--chakra-colors-gold)" />
              <Text fontSize="11px" color="textSub">
                本地验签中 · 约 1 秒
              </Text>
            </Flex>
            {[
              ['读取授权文件 license.lic', '完成'],
              ['校验签名 signature', '通过'],
              ['比对机器码 4F2A…8E55', '进行中'],
            ].map(([label, status]) => (
              <Flex
                key={label}
                justify="space-between"
                align="center"
                height="30px"
                px="12px"
                bg="ink"
                borderWidth="1px"
                borderColor="lineSoft"
              >
                <Text fontSize="10.5px" color="textSub">
                  {label}
                </Text>
                <Tag tone={status === '进行中' ? 'amber' : 'jade'}>
                  {status}
                </Tag>
              </Flex>
            ))}
            <MonoText fontSize="9px" color="textFaint" lineHeight="1.8">
              21:07:12 license.lic read 1.2 KB · 21:07:12 signature verified
            </MonoText>
          </>
        ) : null}

        {success ? (
          <>
            <Flex align="center" gap="12px">
              <ActivationBadge tone="jade" icon="check" />
              <Box>
                <Text fontSize="14px" color="jade">
                  本地验签通过
                </Text>
                <Text fontSize="10px" color="textSub" mt="4px">
                  新序列号已生效 · 运行按钮已恢复
                </Text>
              </Box>
            </Flex>
            <Flex
              gap="1px"
              bg="lineSoft"
              borderWidth="1px"
              borderColor="lineSoft"
            >
              {[
                ['套餐', 'PRO · 365 天'],
                ['到期', '2026-12-06'],
                ['设备', '本机 · PC-OFFICE'],
                ['宽限', '已结束'],
              ].map(([label, value]) => (
                <Box key={label} bg="panel" flex="1" p="10px 12px">
                  <Text fontSize="9px" color="textFaint">
                    {label}
                  </Text>
                  <Text fontSize="10.5px" color="textMain" mt="4px">
                    {value}
                  </Text>
                </Box>
              ))}
            </Flex>
          </>
        ) : null}

        {failure ? (
          <>
            <Flex align="center" gap="12px">
              <ActivationBadge tone="red" icon="x" />
              <Box>
                <Text fontSize="14px" color="red">
                  更换失败
                </Text>
                <Text fontSize="10px" color="textSub" mt="4px">
                  该序列号已激活在另一台设备。
                </Text>
              </Box>
            </Flex>
            <Text fontSize="10px" color="textFaint" lineHeight="1.7">
              序列号未做任何改动，仍可只读使用；宽限期结束时窗口完全锁定，本地数据保留。
            </Text>
          </>
        ) : null}
      </Flex>
      <Flex
        align="center"
        justify="flex-end"
        gap="10px"
        height="61px"
        px="20px"
        borderTopWidth="1px"
        borderColor="lineSoft"
        bg="inkRaise"
      >
        {phase === 'verifying' ? (
          <KButton size="sm" onClick={onRetry}>
            取消
          </KButton>
        ) : null}
        {success ? (
          <KButton size="sm" variant="primary" onClick={onClose}>
            完成
          </KButton>
        ) : null}
        {failure ? (
          <>
            <KButton size="sm" variant="secondary" onClick={onRetry}>
              重新输入
            </KButton>
            <KButton size="sm" variant="ghost" onClick={onClose}>
              关闭
            </KButton>
          </>
        ) : null}
      </Flex>
    </Flex>
  );
}

function LicenseChange({ onActivate }: { onActivate: () => void }) {
  const [phase, setPhase] = useState<ChangePhase>('input');
  const [serial, setSerial] = useState('');

  const submit = () => {
    const value = serial.trim();
    if (!value) return;
    setPhase('verifying');
    window.setTimeout(() => {
      setPhase(value.includes('FAIL') ? 'failure' : 'success');
    }, 600);
  };

  return (
    <LicenseFrame
      badge="更换密钥"
      badgeTone="amber"
      caption="传奇助手 · 授权 / 更换密钥"
      footer={{
        status: phase === 'success' ? '有效' : '已过期',
        plan: 'PRO · 365 天',
        device: '本机 1 台',
        validity: phase === 'success' ? '365 天' : '宽限 4 / 7 天',
      }}
    >
      {phase === 'input' ? (
        <Flex
          position={{ base: 'static', lg: 'absolute' }}
          left={{ base: 'auto', lg: '400px' }}
          top={{ base: 'auto', lg: '127px' }}
          width={{ base: '100%', lg: '640px' }}
          maxW="640px"
          direction="column"
          align="center"
          gap={{ base: '8px', lg: '15px' }}
          px={{ base: '16px', lg: '0' }}
        >
          <ActivationBadge tone="gold" icon="shield" />
          <Text fontSize="10.5px" color="amber" letterSpacing="3px">
            LICENSE · 更换密钥 · 本机验签
          </Text>
          <Text
            as="h1"
            fontFamily="heading"
            fontSize={{ base: '26px', lg: '36px' }}
            fontWeight="600"
            color="textMain"
            letterSpacing="1.5px"
            lineHeight={{ base: '36px', lg: '52px' }}
            textAlign="center"
          >
            更换密钥 · 只换号，不换机
          </Text>
          <Text
            width={{ base: '100%', lg: '480px' }}
            fontSize="13.5px"
            color="textSub"
            lineHeight="1.8"
            textAlign="center"
          >
            粘贴客服签发的新序列号，或导入 .lic
            文件；验签在本机完成，换号不改变设备绑定，本地数据与方案全部保留。
          </Text>
          <MachineCodePanel />
          <SerialField
            label="新序列号"
            value={serial}
            placeholder="粘贴新的序列号"
            onChange={setSerial}
          />
          <Flex width="full" gap="10px">
            <KButton
              variant="primary"
              size="hero"
              flex="1"
              gap="9px"
              onClick={submit}
            >
              <KeyRound size={16} />
              更换并激活
            </KButton>
            <KButton variant="secondary" size="hero" onClick={onActivate}>
              返回工作台
            </KButton>
          </Flex>
          <Text fontSize="10px" color="textFaint">
            更换后本机绑定与本地数据保持不变 · 可随时返回工作台
          </Text>
          <SecondaryLinks />
        </Flex>
      ) : (
        <ChangeStateCard
          phase={phase}
          onClose={() => {
            setPhase('input');
            onActivate();
          }}
          onRetry={() => setPhase('input')}
        />
      )}
    </LicenseFrame>
  );
}

export function LicensePage({
  variant,
  onActivate,
}: {
  variant: LicenseMode;
  onActivate: () => void;
}) {
  if (variant === 'grace') {
    return <LicenseGrace onActivate={onActivate} />;
  }
  if (variant === 'change') {
    return <LicenseChange onActivate={onActivate} />;
  }
  return <LicenseLock onActivate={onActivate} />;
}
