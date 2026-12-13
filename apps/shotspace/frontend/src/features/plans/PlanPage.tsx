import {
  Box,
  chakra,
  Flex,
  Input,
  Popover,
  Portal,
  Text,
} from '@chakra-ui/react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import {
  AppWindow,
  Check,
  ChevronDown,
  ChevronRight,
  Clock3,
  Copy,
  Edit3,
  LibraryBig,
  PackagePlus,
  Pencil,
  Plus,
  Route as RouteIcon,
  ScanLine,
  ShoppingBag,
  Trash2,
  Upload,
} from 'lucide-react';
import { Fragment, useEffect, useState } from 'react';
import { planApi } from '../../app/planApi';
import { planLibraryQuery, planQuery } from '../../app/planQueries';
import type {
  MatchCondition,
  MatchField,
  MatchOperator,
  Plan,
  Route,
  RouteRotationMode,
  SecondaryCheck,
  Stage,
  StageKind,
  TimeWindow,
  WindowScanResult,
} from '../../app/planTypes';
import {
  PlanWorkspaceContext,
  type PlanWorkspaceValue,
  usePlanWorkspace,
} from '../../app/planWorkspace';
import type {
  PlanDetail,
  PlanSection,
  PurchaseRow,
  RouteRow,
} from '../../app/types';
import {
  Dot,
  Eyebrow,
  GoldRule,
  KButton,
  Modal,
  MonoText,
  PageHeader,
  Panel,
  ProgressBar,
  SectionHeader,
  Switch,
  TextField,
} from '../../components/ui/Primitives';
import { useToast } from '../../components/ui/Toast';
import { TemplatesSection } from '../templates/TemplatesPage';
import {
  type PlanCopyOptions,
  PlanDialog,
  type PlanDialogMode,
  RouteDialog,
  StageDialog,
} from './PlanDialogs';

const PlanCardButton = chakra('button');
const TabButton = chakra('button');

function formatClock(value: number) {
  return new Date(value).toLocaleTimeString('zh-CN', {
    hour12: false,
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  });
}

function toPlanDetail(plan: Plan, ordinal: number): PlanDetail {
  return {
    id: plan.id,
    ordinal,
    name: plan.name,
    instances: 0,
    routes: plan.routePlan.routes.length,
    enabled: plan.enabled,
    updatedAt: formatClock(plan.updatedAt),
  };
}

function formatOrdinal(value: number) {
  return String(value).padStart(2, '0');
}

function zoneFromTitle(title: string) {
  return /(\d{4}(?:-\d{4})?)\s*区/.exec(title)?.[1] ?? '—';
}

function shortHandle(handle: string) {
  const cleaned = handle.replace(/^0x/i, '').toUpperCase();
  return cleaned.slice(-4) || '—';
}

const libraryComposition = [
  {
    icon: <AppWindow size={12} color="var(--chakra-colors-gold-dim)" />,
    name: '窗口绑定',
    description: '1 个游戏窗口 · 自动接管',
  },
  {
    icon: <RouteIcon size={12} color="var(--chakra-colors-gold-dim)" />,
    name: '进图路线',
    description: '路线按顺序轮转 · 线内固定',
  },
  {
    icon: <ShoppingBag size={12} color="var(--chakra-colors-gold-dim)" />,
    name: '购买物品',
    description: '回城补给清单 · 按优先级',
  },
];

function PlanLibraryEmptyState({
  planCount,
  onNew,
}: {
  planCount: number;
  onNew: () => void;
}) {
  return (
    <Flex
      flex="1"
      minW="0"
      minH="0"
      direction="column"
      p="30px 40px"
      gap="20px"
    >
      <PageHeader
        path="工作台 / 方案库 · PLAN LIBRARY"
        title="方案库"
        note={`${planCount} 个方案`}
        subtitle="一个方案绑定 1 个游戏窗口，保存进图路线、购买物品与匹配规则"
        actions={
          <KButton size="lg" variant="primary" onClick={onNew}>
            <Plus size={12} />
            新建方案
          </KButton>
        }
      />
      <Panel
        data-testid="plan-library-empty"
        flex="1"
        minH="0"
        borderStyle="dashed"
        borderColor="lineSoft"
        display="flex"
        flexDirection="column"
        alignItems="center"
        justifyContent="center"
        gap="20px"
        p="40px"
      >
        <Flex
          boxSize="66px"
          borderRadius="full"
          borderWidth="1px"
          borderColor="goldDim"
          bg="goldWash"
          align="center"
          justify="center"
          flexShrink={0}
        >
          <LibraryBig size={26} color="var(--chakra-colors-gold)" />
        </Flex>
        <Text
          fontFamily="heading"
          fontSize="26px"
          fontWeight="600"
          color="textMain"
          letterSpacing="0.5px"
          lineHeight="37px"
        >
          还没有方案
        </Text>
        <Text
          width="470px"
          maxW="100%"
          fontSize="12.5px"
          color="textSub"
          lineHeight="1.7"
          textAlign="center"
        >
          方案是助手的基本单位：一个方案绑定 1
          个游戏窗口，并保存它的进图路线、购买物品与匹配规则。新建后第一步就是绑定窗口。
        </Text>
        <KButton size="xl" variant="primary" onClick={onNew}>
          <Plus size={13} />
          新建方案
        </KButton>
        <Flex
          width="660px"
          maxW="100%"
          borderTopWidth="1px"
          borderColor="lineSoft"
          pt="16px"
        >
          {libraryComposition.map((item, index) => (
            <Fragment key={item.name}>
              {index > 0 ? (
                <Box width="1px" height="34px" bg="lineSoft" flexShrink={0} />
              ) : null}
              <Flex flex="1" minW="0" direction="column" gap="5px" px="10px">
                <Flex align="center" gap="7px">
                  {item.icon}
                  <Text fontSize="11.5px" color="textMain">
                    {item.name}
                  </Text>
                </Flex>
                <Text fontSize="10px" color="textFaint">
                  {item.description}
                </Text>
              </Flex>
            </Fragment>
          ))}
        </Flex>
      </Panel>
    </Flex>
  );
}

const stageKindLabels: Record<StageKind, string> = {
  transfer: 'TP',
  grind: 'LOOP',
  purchase: 'SHOP',
  loot: 'LOOT',
  return: 'TOWN',
  other: 'OTHER',
};

function formatTimeWindow(window?: TimeWindow | null) {
  if (!window) return '不限时段';
  const format = (value: { hour: number; minute: number }) =>
    `${String(value.hour).padStart(2, '0')}:${String(value.minute).padStart(2, '0')}`;
  return `${format(window.start)} – ${format(window.end)}`;
}

function parseTimeWindow(start: string, end: string): TimeWindow | null {
  const parse = (value: string) => {
    const match = /^(\d{1,2}):(\d{2})$/.exec(value.trim());
    if (!match) return null;
    const hour = Number(match[1]);
    const minute = Number(match[2]);
    if (hour > 23 || minute > 59) return null;
    return { hour, minute };
  };
  if (!start.trim() && !end.trim()) return null;
  const startTime = parse(start);
  const endTime = parse(end);
  if (!startTime || !endTime) return null;
  return { start: startTime, end: endTime };
}

function rotationModeLabel(mode: RouteRotationMode) {
  return mode === 'random' ? '随机' : mode === 'ai' ? 'AI 自动' : '顺序';
}

function rotationModeFromLabel(label: string): RouteRotationMode {
  return label === '随机'
    ? 'random'
    : label === 'AI 自动'
      ? 'ai'
      : 'sequential';
}

const tabs: { value: PlanSection; label: string }[] = [
  { value: 'binding', label: '窗口绑定' },
  { value: 'templates', label: '地图模板' },
  { value: 'routes', label: '进图路线' },
  { value: 'purchase', label: '购买物品' },
  { value: 'settings', label: '其他设置' },
];

function PlanSwitch({
  compact = false,
  hint = '默认开启 · 关闭后不参与运行',
  checked = true,
  onChange,
}: {
  compact?: boolean;
  hint?: string;
  checked?: boolean;
  onChange?: (checked: boolean) => void;
}) {
  const [internal, setInternal] = useState(checked);
  const value = checked ?? internal;
  return (
    <Flex align="center" gap="9px">
      <Dot tone="gold" />
      <Flex direction="column" gap="2px">
        <Text fontSize="10.5px" color="textSub" whiteSpace="nowrap">
          方案启用
        </Text>
        {compact ? null : (
          <Text fontSize="8.5px" color="textFaint" whiteSpace="nowrap">
            {hint}
          </Text>
        )}
      </Flex>
      <Switch
        checked={value}
        onChange={(next) => {
          if (onChange) onChange(next);
          else setInternal(next);
        }}
        label="方案启用"
      />
    </Flex>
  );
}

function PlanSidebar({
  plans,
  selectedId,
  onSelect,
  onNew,
  onContextMenu,
  scopeLabel,
  description,
}: {
  plans: PlanDetail[];
  selectedId: string;
  onSelect: (id: string) => void;
  onNew: () => void;
  onContextMenu: (plan: PlanDetail, x: number, y: number) => void;
  scopeLabel?: string;
  description: string;
}) {
  const selected = plans.find((plan) => plan.id === selectedId) ?? plans[0];
  return (
    <Flex
      direction="column"
      width="304px"
      flexShrink={0}
      minH="0"
      bg="inkRaise"
      p="22px 20px"
      gap="16px"
    >
      <Text
        as="h1"
        position="absolute"
        width="1px"
        height="1px"
        overflow="hidden"
        clipPath="inset(50%)"
      >
        方案库
      </Text>
      <Flex align="center" justify="space-between" height="20px">
        <Flex align="center" gap="8px">
          <GoldRule height="13px" />
          <Text fontSize="13.5px" color="textMain" lineHeight="20px">
            方案库
          </Text>
        </Flex>
        <MonoText fontSize="10.5px" color="gold">
          {String(plans.length).padStart(2, '0')}
        </MonoText>
      </Flex>
      <Text fontSize="9.5px" color="textFaint" lineHeight="14px">
        PLAN LIBRARY · {plans.length} 个方案
      </Text>

      <Flex direction="column" gap="4px">
        {plans.map((plan) => {
          const active = plan.id === selectedId;
          return (
            <PlanCardButton
              key={plan.id}
              type="button"
              width="264px"
              height="58px"
              position="relative"
              textAlign="left"
              bg={active ? 'panelHi' : 'transparent'}
              border="none"
              cursor="pointer"
              aria-pressed={active}
              _hover={{ bg: active ? 'panelHi' : 'panel' }}
              onClick={() => onSelect(plan.id)}
              onContextMenu={(event) => {
                event.preventDefault();
                onContextMenu(plan, event.clientX, event.clientY);
              }}
            >
              {active ? (
                <Box
                  position="absolute"
                  left="0"
                  top="10px"
                  width="2px"
                  height="28px"
                  bg="gold"
                />
              ) : null}
              <MonoText
                position="absolute"
                left="12px"
                top="23px"
                fontSize="9.5px"
                color={active ? 'gold' : 'textFaint'}
              >
                {formatOrdinal(plan.ordinal)}
              </MonoText>
              <Box position="absolute" left="35px" top="11px">
                <Text
                  fontSize="12.5px"
                  color={active ? 'textMain' : 'textSub'}
                  lineHeight="18px"
                >
                  {plan.name}
                </Text>
                <Text
                  fontSize="9.5px"
                  color="textFaint"
                  lineHeight="14px"
                  mt="4px"
                >
                  {plan.instances} 个实例
                </Text>
              </Box>
            </PlanCardButton>
          );
        })}
        <chakra.button
          type="button"
          display="flex"
          alignItems="center"
          gap="8px"
          width="264px"
          height="33px"
          px="12px"
          color="gold"
          borderWidth="1px"
          borderColor="line"
          borderRadius="1px"
          cursor="pointer"
          _hover={{ bg: 'panel' }}
          onClick={onNew}
        >
          <Plus size={10} />
          <Text fontSize="10.5px">新建方案</Text>
        </chakra.button>
      </Flex>

      <Box flex="1" />

      <Box borderTopWidth="1px" borderColor="lineSoft" pt="12px">
        <Text fontSize="9px" color="textFaint" lineHeight="13px">
          配置摘要 · SCOPE
        </Text>
        <Flex direction="column" gap="7px" mt="8px">
          {[
            ['应用范围', scopeLabel ?? `${selected.instances} 个实例`],
            ['保存方式', '改动即时生效'],
            ['最近修改', selected.updatedAt],
          ].map(([label, value]) => (
            <Flex key={label} align="center" gap="8px">
              <Text
                fontSize="10px"
                color="textFaint"
                width="40px"
                flexShrink={0}
              >
                {label}
              </Text>
              <Box flex="1" height="1px" />
              <Text
                fontSize="9.5px"
                color={
                  label === '保存方式'
                    ? 'jade'
                    : label === '最近修改'
                      ? 'textFaint'
                      : 'textMain'
                }
                fontFamily={label === '最近修改' ? 'mono' : 'body'}
              >
                {value}
              </Text>
            </Flex>
          ))}
        </Flex>
        <Text fontSize="9.5px" color="textFaint" mt="10px" lineHeight="16px">
          {description}
        </Text>
      </Box>
    </Flex>
  );
}

function PlanTabs({
  active,
  onChange,
  includeTemplates = true,
  hint,
}: {
  active: PlanSection;
  onChange: (section: PlanSection) => void;
  includeTemplates?: boolean;
  hint: string;
}) {
  const visible = includeTemplates
    ? tabs
    : tabs.filter((tab) => tab.value !== 'templates' && tab.value !== 'rules');
  return (
    <Flex align="center" gap="26px" height="44px" flexShrink={0}>
      {visible.map((tab) => {
        const selected = tab.value === active;
        return (
          <TabButton
            key={tab.value}
            type="button"
            display="flex"
            flexDirection="column"
            gap="8px"
            alignItems="center"
            width="51px"
            flexShrink={0}
            height="44px"
            p="0"
            justifyContent="flex-end"
            cursor="pointer"
            onClick={() => onChange(tab.value)}
          >
            <Text
              fontSize="12.5px"
              lineHeight="18px"
              color={selected ? 'textMain' : 'textSub'}
              _hover={{ color: 'textMain' }}
              whiteSpace="nowrap"
            >
              {tab.label}
            </Text>
            <Box
              width={selected ? '18px' : '0'}
              height="2px"
              bg={selected ? 'gold' : 'transparent'}
            />
          </TabButton>
        );
      })}
      <Box flex="1" />
      <Text fontSize="9px" color="textFaint" whiteSpace="nowrap" flexShrink={0}>
        {hint}
      </Text>
    </Flex>
  );
}

const sectionMeta: Record<
  PlanSection,
  { path: string; title: string; note?: string }
> = {
  binding: {
    path: '方案 / {plan} / 窗口绑定 · PLAN',
    title: '窗口绑定',
    note: '第 01 号窗口',
  },
  rules: {
    path: '方案 / {plan} / 窗口绑定 / 匹配规则',
    title: '匹配规则',
  },
  templates: {
    path: '方案 / {plan} / 地图模板 · MAP ROI',
    title: '地图模板',
  },
  routes: {
    path: '方案 / {plan} / 进图路线 · ROUTES × STAGES',
    title: '进图路线',
  },
  purchase: {
    path: '方案 / {plan} / 购买物品 · PLAN',
    title: '购买物品',
  },
  settings: {
    path: '方案 / {plan} / 其他设置 · PLAN',
    title: '其他设置',
  },
};

function BindingSection({
  onNavigate,
  scanData,
  scanLoading,
  scanError,
  onRescan,
}: {
  onNavigate: (section: PlanSection) => void;
  scanData?: WindowScanResult;
  scanLoading: boolean;
  scanError: string | null;
  onRescan: () => void;
}) {
  const { plan, run, toastError } = usePlanWorkspace();
  const [manualOpen, setManualOpen] = useState(false);
  const [manualName, setManualName] = useState('');
  const groups = plan.windowBinding.matchRules.groups;
  const conditionCount = groups.reduce(
    (total, group) => total + group.conditions.length,
    0,
  );
  const matched = scanData?.matched ?? [];
  const rotation = plan.routePlan?.rotation ?? {
    mode: 'sequential' as const,
    loopForever: true,
    retries: 2,
    allowSlotOverride: true,
  };
  const rotationLabel =
    rotation.mode === 'random'
      ? '随机抽取'
      : rotation.mode === 'ai'
        ? 'AI 自动择优'
        : '顺序轮转';
  const addManualWindow = () => {
    const name = manualName.trim();
    if (!name) {
      toastError('请输入窗口名');
      return;
    }
    const group = {
      id: `group-${Date.now().toString(36)}`,
      name,
      logic: 'and' as const,
      conditions: [
        {
          field: 'windowTitle' as const,
          operator: 'contains' as const,
          value: name,
        },
      ],
    };
    void run(
      () =>
        planApi.saveWindowBinding(plan.id, {
          ...plan.windowBinding,
          matchRules: {
            ...plan.windowBinding.matchRules,
            groups: [...groups, group],
          },
        }),
      '窗口规则已保存',
    ).then((saved) => {
      if (saved) {
        setManualOpen(false);
        setManualName('');
      }
    });
  };
  const excludeWindow = (fingerprint: string) => {
    if (plan.windowBinding.excludedWindowFingerprints.includes(fingerprint)) {
      return;
    }
    void run(
      () =>
        planApi.saveWindowBinding(plan.id, {
          ...plan.windowBinding,
          excludedWindowFingerprints: [
            ...plan.windowBinding.excludedWindowFingerprints,
            fingerprint,
          ],
        }),
      '已加入排除名单',
    );
  };
  const chooseGameRoot = async () => {
    try {
      const selected = await openDialog({
        directory: true,
        multiple: false,
        title: '选择游戏根目录',
        defaultPath: plan.windowBinding.gameRoot ?? undefined,
      });
      if (typeof selected !== 'string' || !selected) return;
      await run(
        () =>
          planApi.saveWindowBinding(plan.id, {
            ...plan.windowBinding,
            gameRoot: selected,
          }),
        '游戏目录已保存',
      );
    } catch (cause) {
      toastError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  return (
    <Flex direction="column" gap="16px" height="646px" flexShrink={0}>
      <Flex align="center" gap="24px" height="37px" flexShrink={0}>
        {[
          ['匹配规则 →', `${groups.length} 组`, 'textMain'],
          ['条件', `${conditionCount} 条 · AND/OR`, 'textSub'],
          [
            '命中',
            scanLoading && !scanData ? '扫描中…' : `${matched.length} 个`,
            'gold',
          ],
          [
            '路线',
            `${plan.routePlan.routes.length} 条 · ${rotationLabel}`,
            'gold',
          ],
          [
            '扫描',
            scanData
              ? `${scanData.scanned} 进程 · ${scanData.elapsedMs} ms`
              : `${plan.windowBinding.scanIntervalSeconds}s`,
            'textSub',
          ],
        ].map(([label, value, color], index) => (
          <Flex key={label} direction="column" gap="4px" flexShrink={0}>
            <Text fontSize="10.5px" color="textFaint" lineHeight="15px">
              {label}
            </Text>
            <Text
              fontSize="12.5px"
              color={color}
              lineHeight="18px"
              fontFamily={index === 0 || index === 4 ? 'mono' : 'body'}
              cursor={index === 0 ? 'pointer' : 'default'}
              onClick={index === 0 ? () => onNavigate('rules') : undefined}
            >
              {value}
            </Text>
          </Flex>
        ))}
        <Box flex="1" />
        <KButton size="lg" onClick={() => onNavigate('rules')}>
          匹配规则 →
        </KButton>
        <KButton size="lg" onClick={() => onNavigate('routes')}>
          进图路线 →
        </KButton>
      </Flex>

      {groups.length === 0 ? (
        <Panel
          flex="1"
          minH="0"
          display="flex"
          flexDirection="column"
          alignItems="center"
          justifyContent="center"
          gap="16px"
          px="40px"
        >
          <GoldRule height="18px" />
          <Text fontSize="19px" fontFamily="heading" color="textMain">
            还没有绑定窗口
          </Text>
          <Text
            maxW="560px"
            textAlign="center"
            fontSize="11px"
            color="textSub"
            lineHeight="1.8"
          >
            一个方案绑定 1
            个游戏窗口。扫描当前打开的游戏窗口并选中即绑定；绑定后助手自动接管该窗口，不需要手动加入。
          </Text>
          <Flex gap="10px" mt="6px">
            <KButton
              size="lg"
              onClick={() => toastError('请先配置匹配规则，或手动输入窗口名')}
            >
              扫描窗口
            </KButton>
            <KButton
              size="lg"
              variant="primary"
              onClick={() => setManualOpen(true)}
            >
              手动输入窗口名
            </KButton>
          </Flex>
          <Flex align="center" gap="10px" mt="14px">
            {['绑定窗口', '添加进图路线', '启动方案'].map((label, index) => (
              <Fragment key={label}>
                <Flex align="center" gap="7px">
                  <MonoText fontSize="9px" color="gold">
                    0{index + 1}
                  </MonoText>
                  <Text fontSize="10.5px" color="textSub">
                    {label}
                  </Text>
                </Flex>
                {index < 2 ? (
                  <Text fontSize="10px" color="goldDim">
                    →
                  </Text>
                ) : null}
              </Fragment>
            ))}
          </Flex>
        </Panel>
      ) : (
        <Panel flex="1" minH="0" display="flex" flexDirection="column">
          <Flex
            align="center"
            gap="12px"
            height="46px"
            px="18px"
            borderBottomWidth="1px"
            borderColor="lineSoft"
            flexShrink={0}
          >
            <GoldRule height="12px" />
            <Text fontSize="13px" color="textMain" whiteSpace="nowrap">
              候选窗口
            </Text>
            <Text fontSize="10px" color="textFaint" whiteSpace="nowrap">
              {matched.length} 个命中窗口 · 仅用于绑定配置预览
            </Text>
            <Box flex="1" />
            <MonoText fontSize="9px" color="textFaint">
              RULE {groups[0]?.name ?? '—'} · TEMP SCAN
            </MonoText>
          </Flex>

          <Flex
            align="center"
            gap="10px"
            height="29px"
            px="18px"
            borderBottomWidth="1px"
            borderColor="lineSoft"
            flexShrink={0}
          >
            {[
              ['序号', '28px'],
              ['进程 / 句柄', '140px'],
              ['窗口标题', 'auto'],
              ['尺寸', '92px'],
              ['区服', '92px'],
              ['指纹', '92px'],
              ['状态 / 操作', '178px'],
            ].map(([label, width]) => (
              <Text
                key={label}
                width={width}
                flex={width === 'auto' ? '1' : undefined}
                minW={width === 'auto' ? '0' : undefined}
                flexShrink={width === 'auto' ? undefined : 0}
                fontSize="9px"
                color="textFaint"
                whiteSpace="nowrap"
              >
                {label}
              </Text>
            ))}
          </Flex>

          <Box flex="1" minH="0" overflowY="auto">
            {scanLoading && !scanData ? (
              <Flex align="center" justify="center" height="140px">
                <Text fontSize="10.5px" color="textSub">
                  正在扫描窗口…
                </Text>
              </Flex>
            ) : scanError ? (
              <Flex
                align="center"
                justify="center"
                height="140px"
                px="30px"
                direction="column"
                gap="8px"
              >
                <Text fontSize="10.5px" color="red" textAlign="center">
                  窗口扫描失败：{scanError}
                </Text>
                <KButton size="sm" onClick={onRescan}>
                  重新扫描
                </KButton>
              </Flex>
            ) : matched.length === 0 ? (
              <Flex
                align="center"
                justify="center"
                height="140px"
                direction="column"
                gap="8px"
              >
                <Text fontSize="12px" color="textMain">
                  未扫描到命中规则的窗口
                </Text>
                <Text fontSize="9.5px" color="textFaint">
                  检查匹配规则后重新扫描；临时扫描不会影响运行时。
                </Text>
              </Flex>
            ) : (
              matched.map((candidate, index) => (
                <Flex
                  key={candidate.fingerprint}
                  data-testid="window-candidate-row"
                  align="center"
                  gap="10px"
                  height="40px"
                  px="18px"
                  borderBottomWidth="1px"
                  borderColor="lineSoft"
                >
                  <MonoText
                    width="28px"
                    flexShrink={0}
                    fontSize="9px"
                    color="textFaint"
                  >
                    {index + 1}
                  </MonoText>
                  <Text
                    width="140px"
                    flexShrink={0}
                    fontSize="10px"
                    color="textMain"
                    truncate
                  >
                    {candidate.processName || candidate.appName || '未知进程'} ·{' '}
                    {shortHandle(candidate.handle)}
                  </Text>
                  <Text
                    flex="1"
                    minW="0"
                    fontSize="11px"
                    color="textMain"
                    truncate
                  >
                    {candidate.title}
                  </Text>
                  <MonoText
                    width="92px"
                    flexShrink={0}
                    fontSize="9.5px"
                    color="textSub"
                  >
                    {candidate.width} × {candidate.height}
                  </MonoText>
                  <Text
                    width="92px"
                    flexShrink={0}
                    fontSize="9.5px"
                    color="textSub"
                    truncate
                  >
                    {zoneFromTitle(candidate.title)}
                  </Text>
                  <MonoText
                    width="92px"
                    flexShrink={0}
                    fontSize="9px"
                    color="textFaint"
                  >
                    {candidate.fingerprint}
                  </MonoText>
                  <Flex width="178px" flexShrink={0} align="center" gap="7px">
                    <Dot tone="jade" size="4px" />
                    <Text fontSize="9.5px" color="jade" truncate>
                      命中「{candidate.matchedGroup}」
                    </Text>
                    <Box flex="1" />
                    <Text
                      fontSize="9.5px"
                      color="gold"
                      cursor="pointer"
                      whiteSpace="nowrap"
                      onClick={() => excludeWindow(candidate.fingerprint)}
                    >
                      排除
                    </Text>
                  </Flex>
                </Flex>
              ))
            )}
          </Box>

          <Flex
            align="center"
            gap="10px"
            height="42px"
            px="18px"
            flexShrink={0}
          >
            <Text fontSize="9px" color="textFaint">
              临时扫描，不影响运行时 ·
              仅显示命中规则的窗口；加入排除名单后立即停止控制。
            </Text>
            <Box flex="1" />
            <Text
              fontSize="10px"
              color="gold"
              cursor="pointer"
              whiteSpace="nowrap"
              onClick={onRescan}
            >
              重新扫描
            </Text>
          </Flex>
        </Panel>
      )}

      <Flex gap="16px" height="79px" flexShrink={0}>
        <Panel width="520px" px="16px" py="12px">
          <Flex justify="space-between" align="center">
            <Text fontSize="11.5px" color="textSub">
              路线间轮转
            </Text>
            <Text fontSize="9px" color="textFaint">
              ROTATE · 一条路线完成后切换
            </Text>
          </Flex>
          <Flex align="center" height="30px" mt="8px" bg="ink" px="12px">
            <Text fontSize="11.5px" color="gold">
              {rotationLabel} · {rotation.loopForever ? '无限循环' : '单轮'}
            </Text>
            <Box flex="1" />
            <Text
              fontSize="10.5px"
              color="textSub"
              cursor="pointer"
              onClick={() => onNavigate('routes')}
            >
              在进图路线修改 →
            </Text>
          </Flex>
        </Panel>
        <Panel flex="1" px="16px" py="12px">
          <Flex justify="space-between" align="center">
            <Text fontSize="11.5px" color="textSub">
              游戏根目录
            </Text>
            <MonoText fontSize="9px" color="textFaint">
              {plan.windowBinding.gameRoot ? 'EXISTS' : 'NOT SET'}
            </MonoText>
          </Flex>
          <Flex align="center" gap="8px" mt="8px">
            <Text
              fontSize="11px"
              color={plan.windowBinding.gameRoot ? 'textMain' : 'textFaint'}
            >
              {plan.windowBinding.gameRoot ?? '未设置'}
            </Text>
            <Box flex="1" />
            <Text
              fontSize="11px"
              color="gold"
              cursor="pointer"
              onClick={() => void chooseGameRoot()}
            >
              选择目录
            </Text>
          </Flex>
        </Panel>
      </Flex>

      {manualOpen ? (
        <Modal
          title="手动输入窗口名"
          eyebrow="WINDOW NAME"
          onClose={() => setManualOpen(false)}
          footer={
            <>
              <KButton size="md" onClick={() => setManualOpen(false)}>
                取消
              </KButton>
              <KButton size="md" variant="primary" onClick={addManualWindow}>
                保存规则
              </KButton>
            </>
          }
        >
          <TextField
            label="窗口标题包含"
            value={manualName}
            placeholder="例如：地狱杀神"
            onChange={(event) => setManualName(event.currentTarget.value)}
          />
        </Modal>
      ) : null}
    </Flex>
  );
}

const matchFieldLabels: Record<string, string> = {
  processName: '进程名',
  windowTitle: '窗口标题',
  processPath: '进程路径',
  appName: '应用名',
  windowClass: '窗口类名',
  windowHandle: '窗口句柄',
  windowSize: '窗口尺寸',
};

const matchOperatorLabels: Record<string, string> = {
  prefix: '前缀',
  contains: '包含',
  regex: '正则',
};

const matchFieldOptions: { value: MatchField; label: string }[] = [
  { value: 'processName', label: '进程名' },
  { value: 'windowTitle', label: '窗口标题' },
  { value: 'processPath', label: '进程路径' },
  { value: 'appName', label: '应用名' },
  { value: 'windowClass', label: '窗口类名' },
  { value: 'windowHandle', label: '窗口句柄' },
  { value: 'windowSize', label: '窗口尺寸' },
];

const matchOperatorOptions: { value: MatchOperator; label: string }[] = [
  { value: 'prefix', label: '前缀' },
  { value: 'contains', label: '包含' },
  { value: 'regex', label: '正则' },
];

function secondaryCheckLabels(secondary: SecondaryCheck) {
  return [
    `分辨率 ≥ ${secondary.minWidth} × ${secondary.minHeight}`,
    secondary.requireVisible && secondary.requireNotMinimized
      ? '窗口可见 · 未最小化'
      : '窗口可见性未校验',
    secondary.requireProcessResponsive ? '进程未挂起' : '进程挂起未校验',
    secondary.titleExcludes.length > 0
      ? `标题不含「${secondary.titleExcludes.join('、')}」字样`
      : '标题未设置排除词',
  ];
}

const logicOptions: { value: 'AND' | 'OR'; hint: string }[] = [
  { value: 'AND', hint: '组内条件全部满足' },
  { value: 'OR', hint: '组内任一条件满足' },
];

function LogicPicker({
  groupName,
  logic,
  onChange,
}: {
  groupName: string;
  logic: 'AND' | 'OR';
  onChange: (logic: 'AND' | 'OR') => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <Popover.Root
      open={open}
      onOpenChange={(details) => setOpen(details.open)}
      positioning={{ placement: 'bottom-start' }}
    >
      <Popover.Trigger asChild>
        <chakra.button
          type="button"
          aria-label={`${groupName}逻辑：${logic}`}
          display="inline-flex"
          alignItems="center"
          gap="4px"
          height="16px"
          px="7px"
          bg="goldWash"
          borderWidth="1px"
          borderColor="goldDim"
          borderRadius="1px"
          cursor="pointer"
          flexShrink={0}
        >
          <Text fontSize="8.5px" lineHeight="11px" color="gold">
            {logic}
          </Text>
          <ChevronDown size={8} color="var(--chakra-colors-gold)" />
        </chakra.button>
      </Popover.Trigger>
      <Portal>
        <Popover.Positioner>
          <Popover.Content
            width="180px"
            p="4px 0"
            bg="panelHi"
            borderWidth="1px"
            borderColor="goldDim"
            borderRadius="0"
            zIndex="1600"
          >
            <Box role="listbox" aria-label="逻辑关系">
              {logicOptions.map((option) => {
                const selected = option.value === logic;
                return (
                  <chakra.button
                    key={option.value}
                    type="button"
                    role="option"
                    aria-selected={selected}
                    display="flex"
                    alignItems="center"
                    gap="10px"
                    width="full"
                    height="34px"
                    px="12px"
                    bg={selected ? 'goldWash' : 'transparent'}
                    cursor="pointer"
                    textAlign="left"
                    onClick={() => {
                      onChange(option.value);
                      setOpen(false);
                    }}
                  >
                    <Text
                      fontSize="10.5px"
                      color={selected ? 'gold' : 'textMain'}
                    >
                      {option.value}
                    </Text>
                    {selected ? (
                      <Check size={11} color="var(--chakra-colors-gold)" />
                    ) : null}
                  </chakra.button>
                );
              })}
            </Box>
          </Popover.Content>
        </Popover.Positioner>
      </Portal>
    </Popover.Root>
  );
}

function RuleSelect<T extends string>({
  ariaLabel,
  listLabel,
  width,
  menuWidth,
  value,
  options,
  onChange,
}: {
  ariaLabel: string;
  listLabel: string;
  width: string;
  menuWidth: string;
  value: T;
  options: readonly { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  const [open, setOpen] = useState(false);
  const selectedLabel =
    options.find((option) => option.value === value)?.label ?? value;
  return (
    <Popover.Root
      open={open}
      onOpenChange={(details) => setOpen(details.open)}
      positioning={{
        placement: 'bottom-start',
        offset: { mainAxis: 7, crossAxis: 0 },
      }}
    >
      <Popover.Trigger asChild>
        <chakra.button
          type="button"
          aria-label={ariaLabel}
          width={width}
          height="30px"
          bg="ink"
          borderWidth="1px"
          borderColor="line"
          px="10px"
          display="flex"
          alignItems="center"
          gap="6px"
          cursor="pointer"
          flexShrink={0}
        >
          <Text
            fontSize="10.5px"
            color="textSub"
            flex="1"
            truncate
            textAlign="left"
          >
            {selectedLabel}
          </Text>
          <ChevronDown size={10} color="var(--chakra-colors-text-faint)" />
        </chakra.button>
      </Popover.Trigger>
      <Portal>
        <Popover.Positioner>
          <Popover.Content
            width={menuWidth}
            p="4px 0"
            bg="panel"
            borderWidth="1px"
            borderColor="line"
            borderRadius="0"
            boxShadow="0 14px 34px rgba(0,0,0,0.6)"
            zIndex="1600"
          >
            <Box role="listbox" aria-label={listLabel}>
              {options.map((option) => {
                const selected = option.value === value;
                return (
                  <chakra.button
                    key={option.value}
                    type="button"
                    role="option"
                    aria-selected={selected}
                    display="flex"
                    alignItems="center"
                    gap="8px"
                    width="full"
                    height="29px"
                    px="12px"
                    bg={selected ? 'panelHi' : 'transparent'}
                    cursor="pointer"
                    textAlign="left"
                    _hover={{ bg: selected ? 'panelHi' : 'ink' }}
                    onClick={() => {
                      onChange(option.value);
                      setOpen(false);
                    }}
                  >
                    <Text
                      fontSize="11.5px"
                      color={selected ? 'gold' : 'textSub'}
                      flex="1"
                      textAlign="left"
                    >
                      {option.label}
                    </Text>
                    {selected ? (
                      <Check size={10} color="var(--chakra-colors-gold)" />
                    ) : null}
                  </chakra.button>
                );
              })}
            </Box>
          </Popover.Content>
        </Popover.Positioner>
      </Portal>
    </Popover.Root>
  );
}

function RulesSection({
  onBack,
  onNavigate,
}: {
  onBack: () => void;
  onNavigate: (section: PlanSection) => void;
}) {
  const { plan, run, ordinal } = usePlanWorkspace();
  const { pushToast } = useToast();
  const planLabel = formatOrdinal(ordinal);
  const [tab] = useState<'binding'>('binding');
  const [groups, setGroups] = useState(plan.windowBinding.matchRules.groups);
  useEffect(() => {
    setGroups(plan.windowBinding.matchRules.groups);
  }, [plan.windowBinding.matchRules.groups]);
  const secondaryChecks = secondaryCheckLabels(
    plan.windowBinding.matchRules.secondaryCheck,
  );
  const conditionCount = groups.reduce(
    (total, group) => total + group.conditions.length,
    0,
  );
  const logicFor = (group: { logic?: 'and' | 'or' }) =>
    group.logic === 'or' ? 'OR' : 'AND';
  const updateCondition = (
    groupId: string,
    index: number,
    patch: Partial<MatchCondition>,
  ) => {
    setGroups((current) =>
      current.map((group) =>
        group.id === groupId
          ? {
              ...group,
              conditions: group.conditions.map((condition, conditionIndex) =>
                conditionIndex === index
                  ? { ...condition, ...patch }
                  : condition,
              ),
            }
          : group,
      ),
    );
  };
  const expression = groups
    .map(
      (group) =>
        `( ${group.conditions
          .map(
            (condition) =>
              `${matchFieldLabels[condition.field] ?? condition.field} ${
                matchOperatorLabels[condition.operator] ?? condition.operator
              } "${condition.value}"`,
          )
          .join(` ${logicFor(group)} `)} )`,
    )
    .join(' OR ');
  return (
    <>
      <Flex
        minH="116px"
        justify="space-between"
        align="flex-end"
        flexShrink={0}
      >
        <Box>
          <Text
            fontSize="10.5px"
            color="gold"
            cursor="pointer"
            onClick={onBack}
            lineHeight="15px"
          >
            ‹ 返回窗口绑定
          </Text>
          <Eyebrow mt="9px">方案 / {plan.name} / 窗口绑定 / 匹配规则</Eyebrow>
          <Flex align="flex-end" gap="12px" mt="9px">
            <Text
              as="h1"
              fontFamily="heading"
              fontSize="30px"
              fontWeight="600"
              color="textMain"
              lineHeight="43px"
            >
              匹配规则
            </Text>
            <Text fontSize="10px" color="textFaint" pb="6px">
              {groups.length} 组 · {conditionCount} 条条件
            </Text>
          </Flex>
          <Text fontSize="12px" color="textSub" mt="9px">
            方案 {planLabel} · 命中即自动接管 · 规则变化实时重算
          </Text>
        </Box>
        <Flex gap="9px" align="center" pb="3px">
          <PlanSwitch
            checked={plan.enabled}
            onChange={(next) => {
              void run(
                () => planApi.updatePlanMeta(plan.id, plan.name, next),
                '方案已更新',
              );
            }}
          />
          <Box width="1px" height="22px" bg="line" />
          <KButton
            size="lg"
            onClick={() => pushToast('窗口扫描接口尚未接入，无法测试匹配')}
          >
            测试匹配
          </KButton>
          <KButton
            size="lg"
            variant="primary"
            onClick={() => {
              void run(
                () =>
                  planApi.saveWindowBinding(plan.id, {
                    ...plan.windowBinding,
                    matchRules: {
                      ...plan.windowBinding.matchRules,
                      groups,
                    },
                  }),
                '匹配规则已保存',
              ).then((saved) => {
                if (saved) onBack();
              });
            }}
          >
            保存并应用
          </KButton>
        </Flex>
      </Flex>

      <PlanTabs
        active={tab}
        onChange={(nextSection) => {
          if (nextSection === 'binding') onBack();
          else onNavigate(nextSection);
        }}
        includeTemplates={false}
        hint={`${groups.length} 组规则 · 改动即时生效`}
      />

      <Flex direction="column" gap="14px" height="622px" flexShrink={0}>
        <Panel
          height="45px"
          flexShrink={0}
          display="flex"
          alignItems="center"
          px="16px"
          gap="12px"
        >
          <Text fontSize="9.5px" color="textFaint">
            规则组
          </Text>
          <Text fontSize="12px" color="textMain">
            {groups.length} 组 · {conditionCount} 条条件
          </Text>
          <Box width="1px" height="16px" bg="line" />
          <Text fontSize="10.5px" color="textFaint">
            组内逻辑可切换（AND/OR），组间任一满足（OR）
          </Text>
          <Box flex="1" />
          <Text fontSize="11px" color="textFaint">
            命中统计将在运行时生成
          </Text>
          <KButton
            size="sm"
            onClick={() =>
              setGroups((current) => [
                ...current,
                {
                  id: `group-${Date.now().toString(36)}`,
                  name: '新规则组',
                  logic: 'and' as const,
                  conditions: [
                    {
                      field: 'windowTitle' as const,
                      operator: 'contains' as const,
                      value: '',
                    },
                  ],
                },
              ])
            }
          >
            添加规则组
          </KButton>
        </Panel>

        <Flex gap="14px" height="563px" flexShrink={0}>
          <Flex direction="column" gap="14px" width="712px" flexShrink={0}>
            {groups.map((group) => (
              <Panel key={group.id} flexShrink={0}>
                <Flex align="center" height="40px" px="16px" gap="10px">
                  <MonoText fontSize="10px" color="gold">
                    {group.id}
                  </MonoText>
                  <Text fontSize="12.5px" color="textMain">
                    {group.name}
                  </Text>
                  <LogicPicker
                    groupName={group.name}
                    logic={logicFor(group)}
                    onChange={(logic) =>
                      setGroups((current) =>
                        current.map((item) =>
                          item.id === group.id
                            ? {
                                ...item,
                                logic: logic.toLowerCase() as 'and' | 'or',
                              }
                            : item,
                        ),
                      )
                    }
                  />
                  <Text fontSize="10px" color="textFaint">
                    {group.conditions.length} 条条件
                  </Text>
                  <Box flex="1" />
                  <Text
                    fontSize="10px"
                    color="textFaint"
                    cursor="pointer"
                    onClick={() =>
                      setGroups((current) =>
                        current.filter((item) => item.id !== group.id),
                      )
                    }
                  >
                    删除
                  </Text>
                </Flex>
                {group.conditions.map((condition, index) => (
                  <Flex
                    key={`${group.id}-${index}`}
                    align="center"
                    gap="9px"
                    height="46px"
                    px="16px"
                    borderTopWidth="1px"
                    borderColor="lineSoft"
                  >
                    <MonoText width="16px" fontSize="9px" color="textFaint">
                      {String(index + 1).padStart(2, '0')}
                    </MonoText>
                    <RuleSelect
                      ariaLabel={`${group.name}条件 ${index + 1} 字段：${
                        matchFieldLabels[condition.field] ?? condition.field
                      }`}
                      listLabel="匹配字段"
                      width="124px"
                      menuWidth="156px"
                      value={condition.field}
                      options={matchFieldOptions}
                      onChange={(field) =>
                        updateCondition(group.id, index, { field })
                      }
                    />
                    <RuleSelect
                      ariaLabel={`${group.name}条件 ${index + 1} 操作符：${
                        matchOperatorLabels[condition.operator] ??
                        condition.operator
                      }`}
                      listLabel="匹配操作符"
                      width="86px"
                      menuWidth="124px"
                      value={condition.operator}
                      options={matchOperatorOptions}
                      onChange={(operator) =>
                        updateCondition(group.id, index, { operator })
                      }
                    />
                    <Input
                      aria-label={`${group.name}条件 ${index + 1} 匹配值`}
                      value={condition.value}
                      placeholder="匹配值"
                      onChange={(event) =>
                        updateCondition(group.id, index, {
                          value: event.currentTarget.value,
                        })
                      }
                      flex="1"
                      minW="0"
                      height="30px"
                      bg="ink"
                      borderWidth="1px"
                      borderColor="line"
                      borderRadius="0"
                      px="10px"
                      fontFamily="mono"
                      fontSize="10.5px"
                      color="textMain"
                      _placeholder={{ color: 'textFaint' }}
                      _hover={{ borderColor: 'goldDim' }}
                      _focus={{
                        outline: 'none',
                        borderColor: 'gold',
                        boxShadow: 'none',
                      }}
                    />
                    <Text
                      width="36px"
                      flexShrink={0}
                      fontSize="9px"
                      color="textFaint"
                      textAlign="right"
                    >
                      —
                    </Text>
                    <Trash2
                      size={11}
                      color="var(--chakra-colors-text-faint)"
                      cursor="pointer"
                      onClick={() =>
                        setGroups((current) =>
                          current.map((item) =>
                            item.id === group.id
                              ? {
                                  ...item,
                                  conditions: item.conditions.filter(
                                    (_, conditionIndex) =>
                                      conditionIndex !== index,
                                  ),
                                }
                              : item,
                          ),
                        )
                      }
                    />
                  </Flex>
                ))}
                <Flex
                  data-testid="add-condition-row"
                  width="full"
                  borderTopWidth="1px"
                  borderColor="lineSoft"
                  flexShrink={0}
                >
                  <chakra.button
                    type="button"
                    display="flex"
                    alignItems="center"
                    gap="7px"
                    height="33px"
                    px="16px"
                    color="gold"
                    cursor="pointer"
                    _hover={{ bg: 'panelHi' }}
                    onClick={() =>
                      setGroups((current) =>
                        current.map((item) =>
                          item.id === group.id
                            ? {
                                ...item,
                                conditions: [
                                  ...item.conditions,
                                  {
                                    field: 'windowTitle' as const,
                                    operator: 'contains' as const,
                                    value: '',
                                  },
                                ],
                              }
                            : item,
                        ),
                      )
                    }
                  >
                    <Plus size={11} />
                    <Text fontSize="10.5px">添加条件</Text>
                  </chakra.button>
                </Flex>
              </Panel>
            ))}
            <Panel height="80px" flexShrink={0} px="16px" py="11px">
              <Flex align="center" gap="8px">
                <GoldRule height="11px" />
                <Text fontSize="11px" color="textMain">
                  表达式预览
                </Text>
                <Text fontSize="8.5px" color="textFaint">
                  方案 {planLabel} · 命中即自动接管 · 规则变化实时重算
                </Text>
                <Box flex="1" />
                <Text fontSize="8.5px" color="textFaint">
                  正则 60 ms 超时保护
                </Text>
              </Flex>
              <Flex height="34px" bg="ink" mt="8px" px="11px" align="center">
                <Text fontSize="9.5px" color="textSub" truncate>
                  {expression}
                </Text>
              </Flex>
            </Panel>
          </Flex>

          <Flex direction="column" gap="14px" width="330px" flexShrink={0}>
            <Panel height="173px" flexShrink={0}>
              <Flex align="center" gap="8px" height="38px" px="14px">
                <GoldRule height="11px" />
                <Text fontSize="11px" color="textMain">
                  二次确认
                </Text>
              </Flex>
              <Flex direction="column" bg="lineSoft" gap="1px">
                {secondaryChecks.map((check) => (
                  <Flex
                    key={check}
                    align="center"
                    gap="8px"
                    height="33px"
                    px="14px"
                    bg="panel"
                  >
                    <Flex
                      boxSize="14px"
                      bg="goldWash"
                      borderWidth="1px"
                      borderColor="goldDim"
                      align="center"
                      justify="center"
                    >
                      <Text fontSize="8px" color="gold">
                        ✓
                      </Text>
                    </Flex>
                    <Text fontSize="10.5px" color="textSub">
                      {check}
                    </Text>
                  </Flex>
                ))}
              </Flex>
            </Panel>

            <Panel height="144px" flexShrink={0}>
              <Flex align="center" gap="8px" height="38px" px="14px">
                <GoldRule height="11px" />
                <Text fontSize="11px" color="textMain">
                  命中分布
                </Text>
              </Flex>
              <Flex direction="column" gap="9px" px="14px" py="11px">
                <Text fontSize="10px" color="textFaint" lineHeight="1.7">
                  窗口扫描接口尚未接入；规则命中将在运行时统计。
                </Text>
              </Flex>
            </Panel>

            <Panel height="72px" flexShrink={0} px="14px" py="11px">
              <Text fontSize="9.5px" color="textFaint" lineHeight="1.7">
                规则写入 SQLite
                持久保存；进程名或标题变化后自动重新匹配，无需重新绑定。
              </Text>
              <Text fontSize="8.5px" color="textFaint" mt="7px">
                扫描周期 {plan.windowBinding.scanIntervalSeconds} 秒 ·
                命中即接管
              </Text>
            </Panel>
          </Flex>
        </Flex>
      </Flex>
    </>
  );
}

function RoutesSection({
  onSectionChange,
}: {
  onSectionChange: (section: PlanSection) => void;
}) {
  const { plan, run, toastError } = usePlanWorkspace();
  const routes = plan.routePlan?.routes ?? [];
  const rotation = plan.routePlan?.rotation ?? {
    mode: 'sequential' as const,
    loopForever: true,
    retries: 2,
    allowSlotOverride: true,
  };
  const routeRows: RouteRow[] = routes.map((route, index) => ({
    id: String(index + 1).padStart(2, '0'),
    name: route.name ?? '',
    enabled: route.enabled,
    time: formatTimeWindow(route.timeWindow),
    stages: (route.stages ?? []).map((stage, stageIndex) => ({
      id: String(stageIndex + 1).padStart(2, '0'),
      kind: stageKindLabels[stage.kind] ?? stage.kind ?? '—',
      name: stage.name ?? '',
      steps: stage.steps?.length ?? 0,
      map: stage.mapName ?? '',
    })),
  }));
  const stageCount = routes.reduce(
    (total, route) => total + (route.stages?.length ?? 0),
    0,
  );
  const [collapsedRoutes, setCollapsedRoutes] = useState<Set<string>>(
    () => new Set(),
  );
  const toggleRoute = (routeId: string) => {
    setCollapsedRoutes((current) => {
      const next = new Set(current);
      if (next.has(routeId)) next.delete(routeId);
      else next.add(routeId);
      return next;
    });
  };
  const routeMode = rotationModeLabel(rotation.mode);
  const [routeDialog, setRouteDialog] = useState<{
    mode: 'new' | 'edit';
    route?: RouteRow;
    routeIndex?: number;
  } | null>(null);
  const [stageDialog, setStageDialog] = useState<{
    mode: 'new' | 'edit';
    route: RouteRow;
    routeIndex: number;
    stage?: Stage;
    stageIndex?: number;
  } | null>(null);
  return (
    <>
      <Flex minH="92px" justify="space-between" align="flex-end" flexShrink={0}>
        <Box>
          <Eyebrow>方案 / {plan.name} / 进图路线 · ROUTES × STAGES</Eyebrow>
          <Flex align="flex-end" gap="12px" mt="9px">
            <Text
              as="h1"
              fontFamily="heading"
              fontSize="30px"
              fontWeight="600"
              color="textMain"
              lineHeight="43px"
            >
              进图路线
            </Text>
            <Text fontSize="10px" color="textFaint" pb="6px">
              {routes.length} 条路线 · {stageCount} 个环节
            </Text>
          </Flex>
          <Text fontSize="12px" color="textSub" mt="9px">
            {routes.length > 0
              ? `${routes.map((route) => `${route.name}${route.enabled ? '' : '（关闭）'}`).join(' → ')} · 路线间${routeMode}轮转 · 线内环节固定顺序`
              : '还没有路线 · 添加后按顺序轮转 · 线内环节固定顺序'}
          </Text>
        </Box>
        <Flex gap="9px" align="center" pb="3px">
          <PlanSwitch
            checked={plan.enabled}
            onChange={(next) => {
              void run(
                () => planApi.updatePlanMeta(plan.id, plan.name, next),
                '方案已更新',
              );
            }}
          />
          <Box width="1px" height="22px" bg="line" />
          <Flex align="center" gap="7px">
            <Dot tone="jade" />
            <Text fontSize="9px" color="textFaint" whiteSpace="nowrap">
              已自动保存 · {formatClock(plan.updatedAt)}
            </Text>
          </Flex>
          <KButton
            size="lg"
            variant="primary"
            onClick={() => setRouteDialog({ mode: 'new' })}
          >
            新建路线
          </KButton>
        </Flex>
      </Flex>

      <PlanTabs
        active="routes"
        onChange={onSectionChange}
        includeTemplates={false}
        hint={`${routes.length} 条路线 · 改动即时生效`}
      />

      <Flex direction="column" gap="20px" height="646px" flexShrink={0}>
        <Flex align="center" gap="14px" height="25px" flexShrink={0}>
          <Flex
            bg="ink"
            borderWidth="1px"
            borderColor="line"
            p="2px"
            height="25px"
          >
            {(['顺序', '随机', 'AI 自动'] as const).map((mode) => (
              <chakra.button
                key={mode}
                type="button"
                height="21px"
                px="10px"
                bg={routeMode === mode ? 'goldWash' : 'transparent'}
                color={routeMode === mode ? 'gold' : 'textFaint'}
                fontSize="10px"
                borderRadius="2px"
                cursor="pointer"
                onClick={() => {
                  void run(
                    () =>
                      planApi.saveRotation(plan.id, {
                        ...rotation,
                        mode: rotationModeFromLabel(mode),
                      }),
                    '轮转策略已保存',
                  );
                }}
              >
                {mode}
              </chakra.button>
            ))}
          </Flex>
          <Box width="1px" height="16px" bg="line" />
          <Flex align="center" gap="8px">
            {routeRows.map((route, index) => (
              <Flex key={route.id} align="center" gap="8px">
                <Flex
                  align="center"
                  justify="center"
                  minW="72px"
                  height="20px"
                  px="9px"
                  bg={index === 0 ? 'goldWash' : 'transparent'}
                  borderWidth="1px"
                  borderColor={index === 0 ? 'goldDim' : 'lineSoft'}
                  borderRadius="2px"
                >
                  <Text
                    fontSize="9.5px"
                    color={index === 0 ? 'gold' : 'textFaint'}
                  >
                    <Text as="span">{route.name.slice(0, 2)}</Text>
                    <Text as="span">{route.name.slice(2)}</Text>
                  </Text>
                </Flex>
                {index < routeRows.length - 1 ? (
                  <Text fontSize="10px" color="textFaint" fontFamily="mono">
                    →
                  </Text>
                ) : null}
              </Flex>
            ))}
          </Flex>
          <Box flex="1" />
          <Text fontSize="9px" color="textFaint">
            顺序按序 · 随机抽取 · AI 自动择优 · 线内固定顺序
          </Text>
        </Flex>

        <Panel
          height="601px"
          flexShrink={0}
          display="flex"
          flexDirection="column"
          overflow="hidden"
        >
          <Flex
            align="center"
            gap="10px"
            height="41px"
            px="18px"
            borderBottomWidth="1px"
            borderColor="lineSoft"
            flexShrink={0}
          >
            <GoldRule height="12px" />
            <Text fontSize="13px" color="textMain">
              路线与环节
            </Text>
            <Text fontSize="10px" color="textFaint">
              4 条 · 10 个环节
            </Text>
            <Box flex="1" />
            <Text fontSize="9px" color="textFaint">
              点击路线行展开 / 收起环节 · 线内固定顺序
            </Text>
          </Flex>
          <Flex
            align="center"
            gap="12px"
            height="27px"
            px="18px"
            borderBottomWidth="1px"
            borderColor="lineSoft"
            flexShrink={0}
          >
            <Box width="14px" flexShrink={0} />
            {[
              ['序号', '56px'],
              ['类型', '110px'],
              ['名称', '240px'],
              ['步骤', '64px'],
              ['目标地图', '200px'],
            ].map(([label, width]) => (
              <Text
                key={label}
                width={width}
                flexShrink={0}
                fontSize="9px"
                color="textFaint"
              >
                {label}
              </Text>
            ))}
            <Box flex="1" />
            <Text
              width="64px"
              fontSize="9px"
              color="textFaint"
              textAlign="right"
            >
              操作
            </Text>
          </Flex>

          <Box flex="1" minH="0" overflowY="auto">
            {routes.length === 0 ? (
              <Flex
                direction="column"
                align="center"
                justify="center"
                flex="1"
                gap="14px"
                px="40px"
                minH="420px"
              >
                <GoldRule height="18px" />
                <Text fontSize="19px" fontFamily="heading" color="textMain">
                  还没有创建进图路线
                </Text>
                <Text
                  maxW="600px"
                  textAlign="center"
                  fontSize="11px"
                  color="textSub"
                  lineHeight="1.8"
                >
                  一条路线由若干环节按顺序组成。方案启动后先按顺序轮转路线，再在路线内按列表顺序执行环节——路线内的顺序不需要也不能调整。
                </Text>
                <Flex gap="10px" mt="4px">
                  <KButton
                    size="lg"
                    variant="primary"
                    onClick={() => setRouteDialog({ mode: 'new' })}
                  >
                    新建路线
                  </KButton>
                  <KButton
                    size="lg"
                    onClick={() => toastError('从其他方案复制路线接口尚未接入')}
                  >
                    从其他方案复制路线
                  </KButton>
                </Flex>
                <Text fontSize="9.5px" color="textFaint">
                  轮转模式与路线轨道在添加路线后可设置；启动方案时按添加顺序执行。
                </Text>
              </Flex>
            ) : (
              routeRows.map((route, routeIndex) => {
                const collapsed = collapsedRoutes.has(route.id);
                return (
                  <Box key={route.id}>
                    <Flex
                      align="center"
                      gap="12px"
                      height="34px"
                      px="18px"
                      bg={route.enabled ? 'panelHi' : 'panel'}
                      borderBottomWidth="1px"
                      borderColor="lineSoft"
                      cursor="pointer"
                      onClick={() => toggleRoute(route.id)}
                    >
                      <chakra.button
                        type="button"
                        aria-label={`${collapsed ? '展开' : '收起'}「${route.name}」环节`}
                        aria-expanded={!collapsed}
                        display="flex"
                        alignItems="center"
                        justifyContent="center"
                        width="14px"
                        height="14px"
                        flexShrink={0}
                        color={route.enabled ? 'gold' : 'textFaint'}
                        cursor="pointer"
                        onClick={(event) => {
                          event.stopPropagation();
                          toggleRoute(route.id);
                        }}
                      >
                        {collapsed ? (
                          <ChevronRight size={14} />
                        ) : (
                          <ChevronDown size={14} />
                        )}
                      </chakra.button>
                      <Text
                        width="56px"
                        flexShrink={0}
                        fontSize="10px"
                        color={route.enabled ? 'gold' : 'textFaint'}
                      >
                        路线 {route.id}
                      </Text>
                      <Box width="110px" flexShrink={0} />
                      <Text
                        fontSize="12.5px"
                        color={route.enabled ? 'textMain' : 'textSub'}
                        whiteSpace="nowrap"
                      >
                        {route.name}
                      </Text>
                      <Flex
                        align="center"
                        gap="5px"
                        height="17px"
                        px="7px"
                        borderWidth="1px"
                        borderColor="line"
                        borderRadius="2px"
                        flexShrink={0}
                      >
                        <Clock3
                          size={9}
                          color="var(--chakra-colors-text-sub)"
                        />
                        <Text
                          fontSize="9.5px"
                          color={route.enabled ? 'textSub' : 'textFaint'}
                          fontFamily="mono"
                          whiteSpace="nowrap"
                        >
                          {route.time}
                        </Text>
                      </Flex>
                      <Box flex="1" />
                      <Text
                        width="90px"
                        flexShrink={0}
                        fontSize="10px"
                        color={route.enabled ? 'textSub' : 'textFaint'}
                      >
                        {route.stages.length} 个环节
                      </Text>
                      <Flex
                        width="64px"
                        flexShrink={0}
                        gap="8px"
                        justify="flex-end"
                        onClick={(event) => event.stopPropagation()}
                      >
                        <Plus
                          size={11}
                          color="var(--chakra-colors-gold)"
                          cursor="pointer"
                          onClick={() =>
                            setStageDialog({ mode: 'new', route, routeIndex })
                          }
                        />
                        <Edit3
                          size={11}
                          color="var(--chakra-colors-text-sub)"
                          cursor="pointer"
                          onClick={() =>
                            setRouteDialog({ mode: 'edit', route, routeIndex })
                          }
                        />
                        <Trash2
                          size={11}
                          color="var(--chakra-colors-text-faint)"
                          cursor="pointer"
                          onClick={() => {
                            void run(
                              () =>
                                planApi.deleteRoute(
                                  plan.id,
                                  routes[routeIndex].id,
                                ),
                              '路线已删除',
                            );
                          }}
                        />
                      </Flex>
                      <Flex
                        width="54px"
                        flexShrink={0}
                        align="center"
                        gap="6px"
                        justify="flex-end"
                        onClick={(event) => event.stopPropagation()}
                      >
                        <Text
                          fontSize="9.5px"
                          color={route.enabled ? 'textSub' : 'textFaint'}
                          whiteSpace="nowrap"
                        >
                          {route.enabled ? '启用' : '关闭'}
                        </Text>
                        <Switch
                          checked={route.enabled}
                          onChange={(next) => {
                            void run(
                              () =>
                                planApi.saveRoute(plan.id, {
                                  ...routes[routeIndex],
                                  enabled: next,
                                }),
                              '路线已保存',
                            );
                          }}
                          label={`${route.name}启用`}
                        />
                      </Flex>
                    </Flex>
                    {collapsed
                      ? null
                      : route.stages.map((stage, stageIndex) => (
                          <Flex
                            key={`${route.id}-${stage.id}`}
                            align="center"
                            gap="12px"
                            height="33px"
                            pl="44px"
                            pr="18px"
                            borderBottomWidth="1px"
                            borderColor="lineSoft"
                          >
                            <MonoText
                              width="56px"
                              flexShrink={0}
                              fontSize="10.5px"
                              color={route.enabled ? 'gold' : 'textFaint'}
                            >
                              {stage.id}
                            </MonoText>
                            <MonoText
                              width="110px"
                              flexShrink={0}
                              fontSize="10.5px"
                              color={route.enabled ? 'textSub' : 'textFaint'}
                            >
                              {stage.kind}
                            </MonoText>
                            <Text
                              width="240px"
                              flexShrink={0}
                              fontSize="12px"
                              color={route.enabled ? 'textMain' : 'textFaint'}
                            >
                              {stage.name}
                            </Text>
                            <Text
                              width="64px"
                              flexShrink={0}
                              fontSize="10.5px"
                              color={route.enabled ? 'textSub' : 'textFaint'}
                            >
                              {stage.steps} 步
                            </Text>
                            <Text
                              width="200px"
                              flexShrink={0}
                              fontSize="10.5px"
                              color={route.enabled ? 'textSub' : 'textFaint'}
                            >
                              {stage.map}
                            </Text>
                            <Box flex="1" />
                            <Flex width="64px" gap="8px" justify="flex-end">
                              <Pencil
                                size={11}
                                color="var(--chakra-colors-text-sub)"
                                cursor="pointer"
                                onClick={() =>
                                  setStageDialog({
                                    mode: 'edit',
                                    route,
                                    routeIndex,
                                    stage:
                                      routes[routeIndex].stages[stageIndex],
                                    stageIndex,
                                  })
                                }
                              />
                              <Trash2
                                size={11}
                                color="var(--chakra-colors-text-faint)"
                                cursor="pointer"
                                onClick={() => {
                                  void run(
                                    () =>
                                      planApi.deleteStage(
                                        plan.id,
                                        routes[routeIndex].id,
                                        routes[routeIndex].stages[stageIndex]
                                          .id,
                                      ),
                                    '环节已删除',
                                  );
                                }}
                              />
                            </Flex>
                          </Flex>
                        ))}
                  </Box>
                );
              })
            )}
            <chakra.button
              type="button"
              display="flex"
              alignItems="center"
              gap="8px"
              width="full"
              height="35px"
              px="18px"
              color="gold"
              cursor="pointer"
              borderTopWidth="1px"
              borderColor="lineSoft"
              onClick={() => setRouteDialog({ mode: 'new' })}
            >
              <Text fontSize="11px" fontFamily="mono">
                +
              </Text>
              <Text fontSize="11.5px">
                添加路线（方案内可有多条路线，按顺序轮转）
              </Text>
            </chakra.button>
            <Flex align="center" gap="10px" height="31px" px="18px">
              <Text fontSize="10.5px" color="textFaint">
                路线不设时段时，开启即始终生效；设了时段则只在区间内参与轮转。环节内的步骤在「编辑环节」弹窗中录制。
              </Text>
            </Flex>
          </Box>
        </Panel>
      </Flex>

      {routeDialog ? (
        <RouteDialog
          mode={routeDialog.mode}
          route={routeDialog.route}
          onClose={() => setRouteDialog(null)}
          onConfirm={({ name, enabled, start, end }) => {
            const hasWindow = Boolean(start.trim() || end.trim());
            const timeWindow = parseTimeWindow(start, end);
            if (hasWindow && !timeWindow) {
              toastError('时段格式无效，请使用 HH:MM');
              return;
            }
            const existing =
              routeDialog.routeIndex !== undefined
                ? routes[routeDialog.routeIndex]
                : undefined;
            const nextRoute: Route = existing
              ? { ...existing, name, enabled, timeWindow }
              : {
                  id: `route-${Date.now().toString(36)}`,
                  name,
                  enabled,
                  timeWindow,
                  stages: [],
                };
            void run(
              () => planApi.saveRoute(plan.id, nextRoute),
              existing ? '路线已保存' : '路线已创建',
            ).then((saved) => {
              if (saved) setRouteDialog(null);
            });
          }}
        />
      ) : null}
      {stageDialog ? (
        <StageDialog
          mode={stageDialog.mode}
          stage={stageDialog.stage}
          planId={plan.id}
          onClose={() => setStageDialog(null)}
          onConfirm={({ name, kind, map, steps }) => {
            const route = routes[stageDialog.routeIndex];
            if (!route) return;
            const existing = stageDialog.stage;
            const nextStage: Stage = existing
              ? {
                  ...existing,
                  name,
                  kind,
                  mapName: map,
                  steps,
                }
              : {
                  id: `stage-${Date.now().toString(36)}`,
                  name,
                  kind,
                  mapName: map,
                  templateId: null,
                  steps,
                };
            void run(
              () => planApi.saveStage(plan.id, route.id, nextStage),
              existing ? '环节已保存' : '环节已创建',
            ).then((saved) => {
              if (saved) setStageDialog(null);
            });
          }}
        />
      ) : null}
    </>
  );
}

function AddItemPanel({
  onSubmit,
}: {
  onSubmit: (value: {
    name: string;
    trigger: number;
    target: number;
    rule: '系统联动' | '手动';
  }) => void;
}) {
  const [name, setName] = useState('金创药（大）');
  const [trigger, setTrigger] = useState('2');
  const [target, setTarget] = useState('20');
  const [rule, setRule] = useState<'手动补货' | '系统联动'>('手动补货');
  return (
    <Panel
      id="add-item-panel"
      width="300px"
      height="457px"
      flexShrink={0}
      role="dialog"
      aria-label="添加物品"
      display="flex"
      flexDirection="column"
      px="16px"
      py="14px"
      gap="12px"
    >
      <Flex align="center" gap="8px">
        <GoldRule height="11px" />
        <Text fontSize="11.5px" color="textMain">
          添加物品
        </Text>
        <Box flex="1" />
        <MonoText fontSize="8.5px" color="textFaint">
          ADD ITEM
        </MonoText>
      </Flex>
      <Box>
        <Flex justify="space-between" align="center" mb="6px">
          <Text fontSize="9.5px" color="textFaint">
            物品名称
          </Text>
          <Text fontSize="9px" color="gold" cursor="pointer">
            扫描背包
          </Text>
        </Flex>
        <Input
          aria-label="物品名称"
          value={name}
          height="32px"
          bg="ink"
          borderWidth="1px"
          borderColor="line"
          borderRadius="0"
          px="10px"
          fontSize="11px"
          color="textMain"
          _focus={{ outline: 'none', borderColor: 'gold' }}
          onChange={(event) => setName(event.currentTarget.value)}
        />
      </Box>
      <Flex gap="10px">
        <Box flex="1">
          <Text fontSize="9.5px" color="textFaint" mb="6px">
            库存低于
          </Text>
          <Input
            aria-label="库存低于"
            value={trigger}
            height="32px"
            bg="ink"
            borderWidth="1px"
            borderColor="line"
            borderRadius="0"
            px="10px"
            fontFamily="mono"
            fontSize="11px"
            color="textMain"
            _focus={{ outline: 'none', borderColor: 'gold' }}
            onChange={(event) => setTrigger(event.currentTarget.value)}
          />
        </Box>
        <Box flex="1">
          <Text fontSize="9.5px" color="textFaint" mb="6px">
            补充到
          </Text>
          <Input
            aria-label="补充到"
            value={target}
            height="32px"
            bg="ink"
            borderWidth="1px"
            borderColor="line"
            borderRadius="0"
            px="10px"
            fontFamily="mono"
            fontSize="11px"
            color="textMain"
            _focus={{ outline: 'none', borderColor: 'gold' }}
            onChange={(event) => setTarget(event.currentTarget.value)}
          />
        </Box>
      </Flex>
      <Box>
        <Text fontSize="9.5px" color="textFaint" mb="6px">
          执行规则
        </Text>
        <Flex
          bg="ink"
          borderWidth="1px"
          borderColor="line"
          p="2px"
          height="30px"
        >
          {(['手动补货', '系统联动'] as const).map((option) => (
            <chakra.button
              key={option}
              type="button"
              flex="1"
              bg={rule === option ? 'goldWash' : 'transparent'}
              color={rule === option ? 'gold' : 'textFaint'}
              fontSize="10px"
              onClick={() => setRule(option)}
            >
              {option}
            </chakra.button>
          ))}
        </Flex>
      </Box>
      <Flex
        align="flex-start"
        gap="7px"
        bg="goldWash"
        borderWidth="1px"
        borderColor="goldDim"
        p="8px 10px"
      >
        <Text fontSize="9px" color="gold">
          !
        </Text>
        <Text fontSize="9.5px" color="textSub" lineHeight="1.6">
          名称需与背包中文字完全一致；清单最多 5 项，低于阈值时按顺序补货。
        </Text>
      </Flex>
      <Flex gap="8px">
        <KButton
          variant="primary"
          size="md"
          flex="1"
          onClick={() =>
            onSubmit({
              name,
              trigger: Number(trigger) || 0,
              target: Number(target) || 0,
              rule: rule === '手动补货' ? '手动' : '系统联动',
            })
          }
        >
          添加到清单
        </KButton>
        <KButton size="md" width="96px">
          取消
        </KButton>
      </Flex>
      <Box borderTopWidth="1px" borderColor="lineSoft" pt="12px">
        <Flex align="center" gap="7px">
          <GoldRule height="10px" />
          <Text fontSize="10.5px" color="textMain">
            补货规则
          </Text>
          <MonoText fontSize="8px" color="textFaint">
            ORDER
          </MonoText>
        </Flex>
        <Flex direction="column" gap="8px" mt="9px">
          {[
            '按清单顺序执行，金币不足时跳过并记录',
            '系统联动项由环节自动补充，无需手动维护',
            '扫描背包可读取物品名称与当前数量',
          ].map((hint) => (
            <Flex key={hint} align="flex-start" gap="7px">
              <Box boxSize="3px" borderRadius="full" bg="goldDim" mt="5px" />
              <Text fontSize="9.5px" color="textFaint" lineHeight="1.6">
                {hint}
              </Text>
            </Flex>
          ))}
        </Flex>
      </Box>
    </Panel>
  );
}

function PurchaseSection({
  onSectionChange,
}: {
  onSectionChange: (section: PlanSection) => void;
}) {
  const { plan, run } = usePlanWorkspace();
  const purchase = plan.purchaseItems;
  const rows: PurchaseRow[] = purchase.items.map((item, index) => ({
    id: String(index + 1).padStart(2, '0'),
    name: item.name,
    rule: item.rule === 'systemLinked' ? '系统联动' : '手动',
    trigger: item.triggerBelow,
    target: item.target,
    stock: 0,
    enabled: item.enabled,
  }));
  const focusAdd = () => {
    document
      .getElementById('add-item-panel')
      ?.scrollIntoView({ block: 'nearest' });
  };
  const addItem = (value: {
    name: string;
    trigger: number;
    target: number;
    rule: '系统联动' | '手动';
  }) => {
    void run(
      () =>
        planApi.savePurchaseItems(plan.id, {
          ...purchase,
          items: [
            ...purchase.items,
            {
              id: `item-${Date.now().toString(36)}`,
              name: value.name || '未命名物品',
              rule: value.rule === '手动' ? 'manual' : 'systemLinked',
              triggerBelow: value.trigger,
              target: value.target,
              enabled: true,
            },
          ],
        }),
      '物品已加入清单',
    );
  };
  return (
    <>
      <Flex minH="92px" justify="space-between" align="flex-end" flexShrink={0}>
        <Box>
          <Eyebrow>方案 / {plan.name} / 购买物品 · PLAN</Eyebrow>
          <Flex align="flex-end" gap="12px" mt="9px">
            <Text
              as="h1"
              fontFamily="heading"
              fontSize="30px"
              fontWeight="600"
              color="textMain"
              lineHeight="43px"
            >
              购买物品
            </Text>
            <Text fontSize="10px" color="textFaint" pb="6px">
              方案级
            </Text>
          </Flex>
          <Text fontSize="12px" color="textSub" mt="9px">
            {plan.name} · {purchase.items.length} 项补货规则
          </Text>
        </Box>
        <Flex gap="9px" align="center" pb="3px">
          <PlanSwitch
            checked={plan.enabled}
            onChange={(next) => {
              void run(
                () => planApi.updatePlanMeta(plan.id, plan.name, next),
                '方案已更新',
              );
            }}
          />
          <Box width="1px" height="22px" bg="line" />
          <KButton size="lg">
            <ScanLine size={12} />
            扫描背包
          </KButton>
          <KButton size="lg" variant="primary" onClick={focusAdd}>
            添加物品
          </KButton>
        </Flex>
      </Flex>

      <PlanTabs
        active="purchase"
        onChange={onSectionChange}
        includeTemplates={false}
        hint={`${purchase.items.length} 项 · 改动即时生效`}
      />

      <Flex direction="column" gap="16px" height="646px" flexShrink={0}>
        <Flex
          align="center"
          height="59px"
          px="18px"
          bg="panel"
          borderWidth="1px"
          borderColor="line"
          gap="26px"
          flexShrink={0}
        >
          {[
            ['自动购买', purchase.autoPurchase ? '开启' : '关闭', 'jade'],
            ['刷新周期', `${purchase.refreshIntervalSeconds} s`, 'main'],
            ['补货阈值', `库存 < ${purchase.restockThreshold}`, 'gold'],
          ].map(([label, value, color]) => (
            <Flex key={label} direction="column" gap="3px">
              <Text fontSize="9px" color="textFaint">
                {label}
              </Text>
              <Flex align="center" gap="5px">
                {label === '自动购买' ? <Dot tone="gold" size="4px" /> : null}
                <Text
                  fontSize="11px"
                  color={
                    color === 'jade'
                      ? 'jade'
                      : color === 'gold'
                        ? 'gold'
                        : 'textMain'
                  }
                >
                  {value}
                </Text>
              </Flex>
            </Flex>
          ))}
          <Box flex="1" />
          <KButton size="md">
            <ScanLine size={11} />
            扫描背包
          </KButton>
          <KButton size="md" onClick={focusAdd}>
            <PackagePlus size={11} />
            添加物品
          </KButton>
        </Flex>

        <Flex gap="18px" height="571px" flexShrink={0}>
          <Panel
            width="738px"
            flexShrink={0}
            display="flex"
            flexDirection="column"
          >
            <Flex
              align="center"
              gap="10px"
              height="42px"
              px="18px"
              borderBottomWidth="1px"
              borderColor="lineSoft"
            >
              <GoldRule height="12px" />
              <Text fontSize="12.5px" color="textMain">
                补货清单
              </Text>
              <Text fontSize="9px" color="textFaint">
                {rows.length} 项 · {rows.filter((row) => row.enabled).length}{' '}
                项启用
              </Text>
              <Box flex="1" />
              <Text fontSize="10.5px" color="textFaint">
                背包低于阈值时触发
              </Text>
            </Flex>
            <Flex
              align="center"
              gap="12px"
              height="29px"
              px="18px"
              borderBottomWidth="1px"
              borderColor="lineSoft"
            >
              {['IDX', '物品', '规则', '触发', '目标', '库存', '状态'].map(
                (label) => (
                  <Text
                    key={label}
                    flexShrink={0}
                    fontSize="9px"
                    color="textFaint"
                    fontFamily={label === 'IDX' ? 'mono' : 'body'}
                    whiteSpace="nowrap"
                  >
                    {label}
                  </Text>
                ),
              )}
            </Flex>
            {rows.map((item) => (
              <Flex
                key={item.id}
                align="center"
                gap="12px"
                height="40px"
                px="18px"
                borderBottomWidth="1px"
                borderColor="lineSoft"
              >
                <MonoText
                  flexShrink={0}
                  fontSize="10px"
                  color={item.enabled ? 'gold' : 'textFaint'}
                >
                  {item.id}
                </MonoText>
                <Text
                  flexShrink={0}
                  fontSize="12px"
                  color={item.enabled ? 'textMain' : 'textSub'}
                  whiteSpace="nowrap"
                >
                  {item.name}
                </Text>
                <Text
                  flexShrink={0}
                  fontSize="9.5px"
                  color="textFaint"
                  whiteSpace="nowrap"
                >
                  {item.rule}
                </Text>
                <MonoText flexShrink={0} fontSize="10.5px" color="textSub">
                  {item.trigger}
                </MonoText>
                <MonoText flexShrink={0} fontSize="10.5px" color="textSub">
                  {item.target}
                </MonoText>
                <Flex width="132px" flexShrink={0} align="center" gap="6px">
                  <Box width="86px" height="3px" bg="line" flexShrink={0}>
                    <Box
                      height="3px"
                      width={`${Math.min(86, (item.stock / item.target) * 86)}px`}
                      bg={item.enabled ? 'gold' : 'textFaint'}
                    />
                  </Box>
                  <MonoText
                    fontSize="9.5px"
                    color="textFaint"
                    whiteSpace="nowrap"
                  >
                    — / {item.target}
                  </MonoText>
                </Flex>
                <Text
                  flexShrink={0}
                  fontSize="10.5px"
                  color={item.enabled ? 'jade' : 'textFaint'}
                  whiteSpace="nowrap"
                >
                  {item.enabled ? '启用' : '停用'}
                </Text>
                <Text
                  flexShrink={0}
                  fontSize="10.5px"
                  color="gold"
                  cursor="pointer"
                  whiteSpace="nowrap"
                >
                  编辑
                </Text>
              </Flex>
            ))}
            <chakra.button
              type="button"
              display="flex"
              alignItems="center"
              gap="8px"
              height="39px"
              px="18px"
              color="gold"
              cursor="pointer"
              width="full"
              onClick={focusAdd}
            >
              <PackagePlus size={12} />
              <Text fontSize="11.5px">添加物品</Text>
            </chakra.button>
            <Box flex="1" />
          </Panel>

          <AddItemPanel onSubmit={addItem} />
        </Flex>
      </Flex>
    </>
  );
}

function SettingsSection({
  onSectionChange,
}: {
  onSectionChange: (section: PlanSection) => void;
}) {
  const { plan, run } = usePlanWorkspace();
  const settings = plan.otherSettings;
  const saveSettings = (next: typeof settings) => {
    void run(() => planApi.saveOtherSettings(plan.id, next), '设置已保存');
  };
  return (
    <>
      <Flex minH="92px" justify="space-between" align="flex-end" flexShrink={0}>
        <Box>
          <Eyebrow>方案 / {plan.name} / 其他设置 · PLAN</Eyebrow>
          <Flex align="flex-end" gap="12px" mt="9px">
            <Text
              as="h1"
              fontFamily="heading"
              fontSize="30px"
              fontWeight="600"
              color="textMain"
              lineHeight="43px"
            >
              其他设置
            </Text>
            <Text fontSize="10px" color="textFaint" pb="6px">
              方案级
            </Text>
          </Flex>
          <Text fontSize="12px" color="textSub" mt="9px">
            {plan.name} · 回城与周期参数
          </Text>
        </Box>
        <Flex align="center" pb="3px">
          <PlanSwitch
            checked={plan.enabled}
            onChange={(next) => {
              void run(
                () => planApi.updatePlanMeta(plan.id, plan.name, next),
                '方案已更新',
              );
            }}
          />
        </Flex>
      </Flex>

      <PlanTabs
        active="settings"
        onChange={onSectionChange}
        includeTemplates={false}
        hint="改动即时生效"
      />

      <Flex direction="column" gap="16px" height="646px" flexShrink={0}>
        <Flex gap="16px" height="593px" flexShrink={0}>
          <Flex direction="column" gap="16px" width="708px" flexShrink={0}>
            <Panel height="397px" flexShrink={0}>
              <SectionHeader
                title="回城与物品"
                action={
                  <MonoText fontSize="9px" color="textFaint">
                    RETURN
                  </MonoText>
                }
              />
              <Flex direction="column" gap="0" px="0">
                <Flex
                  align="center"
                  height="23px"
                  px="14px"
                  borderBottomWidth="1px"
                  borderColor="lineSoft"
                >
                  <Text fontSize="8.5px" color="textFaint">
                    物品名称 · ITEMS
                  </Text>
                </Flex>
                {[
                  ['回城物品', settings.returnAndItems.itemNames.returnStone],
                  [
                    '随机传送',
                    settings.returnAndItems.itemNames.randomTeleportStone,
                  ],
                  [
                    '红名清洗',
                    settings.returnAndItems.itemNames.redNameCleaner,
                  ],
                ].map(([label, value]) => (
                  <Flex
                    key={label}
                    align="center"
                    height="38px"
                    px="14px"
                    gap="10px"
                    borderTopWidth="1px"
                    borderColor="lineSoft"
                  >
                    <Text width="140px" fontSize="10.5px" color="textFaint">
                      {label}
                    </Text>
                    <Box flex="1" />
                    <Flex
                      height="24px"
                      minW="62px"
                      px="9px"
                      bg="ink"
                      borderWidth="1px"
                      borderColor="line"
                      align="center"
                      gap="6px"
                    >
                      <Text fontSize="11px" color="textMain">
                        {value}
                      </Text>
                      <Text fontSize="8px" color="textFaint">
                        ▾
                      </Text>
                    </Flex>
                  </Flex>
                ))}
                <Flex
                  align="center"
                  height="23px"
                  px="14px"
                  borderTopWidth="1px"
                  borderColor="lineSoft"
                >
                  <Text fontSize="8.5px" color="textFaint">
                    回城触发 · TRIGGER
                  </Text>
                </Flex>
                {[
                  [
                    '连续无怪',
                    `${settings.returnAndItems.trigger.noMonsterSeconds} 秒`,
                  ],
                  [
                    '停留上限',
                    `${settings.returnAndItems.trigger.stayLimitMinutes} 分钟`,
                  ],
                ].map(([label, value]) => (
                  <Flex
                    key={label}
                    align="center"
                    height="37px"
                    px="14px"
                    gap="10px"
                  >
                    <Text width="140px" fontSize="10.5px" color="textFaint">
                      {label}
                    </Text>
                    <Box flex="1" />
                    <Flex
                      height="23px"
                      px="9px"
                      bg="ink"
                      borderWidth="1px"
                      borderColor="line"
                      align="center"
                    >
                      <MonoText fontSize="11px" color="textMain">
                        {value}
                      </MonoText>
                    </Flex>
                  </Flex>
                ))}
                <Flex align="center" height="46px" px="14px" gap="10px">
                  <Box flex="1">
                    <Text fontSize="10.5px" color="textMain">
                      环节失败后自动回城
                    </Text>
                    <Text fontSize="9px" color="textFaint">
                      失败重试后仍无法继续时
                    </Text>
                  </Box>
                  <Switch
                    checked={
                      settings.returnAndItems.trigger.autoReturnOnStageFailure
                    }
                    onChange={(next) =>
                      saveSettings({
                        ...settings,
                        returnAndItems: {
                          ...settings.returnAndItems,
                          trigger: {
                            ...settings.returnAndItems.trigger,
                            autoReturnOnStageFailure: next,
                          },
                        },
                      })
                    }
                    label="环节失败后自动回城"
                  />
                </Flex>
                <Flex align="flex-start" gap="8px" px="14px" py="8px" mt="0">
                  <Text fontSize="8.5px" color="goldDim">
                    注意
                  </Text>
                  <Text fontSize="9.5px" color="textFaint" lineHeight="1.5">
                    移动或战斗状态下不会触发回城；回城后按顺序补给并返回原挂机点。
                  </Text>
                </Flex>
                <Flex align="center" gap="8px" height="40px" px="14px" bg="ink">
                  <Text fontSize="8.5px" color="goldDim">
                    触发顺序
                  </Text>
                  {[
                    `无怪 ${settings.returnAndItems.trigger.noMonsterSeconds} 秒`,
                    '回城',
                    '补给',
                    `返回挂机 ≤${settings.returnAndItems.trigger.stayLimitMinutes}min`,
                  ].map((step, index) => (
                    <Fragment key={step}>
                      <Flex
                        px="8px"
                        height="20px"
                        align="center"
                        borderWidth="1px"
                        borderColor="line"
                      >
                        <Text fontSize="9.5px" color="textSub">
                          {step}
                        </Text>
                      </Flex>
                      {index < 3 ? (
                        <Text fontSize="10px" color="goldDim">
                          →
                        </Text>
                      ) : null}
                    </Fragment>
                  ))}
                </Flex>
              </Flex>
            </Panel>

            <Panel height="180px" flexShrink={0}>
              <SectionHeader
                title="红名处理"
                action={
                  <MonoText fontSize="9px" color="textFaint">
                    SAFE
                  </MonoText>
                }
              />
              <Flex direction="column" px="14px" py="4px">
                <Flex align="center" gap="10px" height="46px">
                  <Box flex="1">
                    <Text fontSize="10.5px" color="textMain">
                      检测红名并使用清洗卡
                    </Text>
                    <Text fontSize="9px" color="textFaint">
                      红名会被卫兵攻击
                    </Text>
                  </Box>
                  <Switch
                    checked={settings.redName.detectAndClean}
                    onChange={(next) =>
                      saveSettings({
                        ...settings,
                        redName: { ...settings.redName, detectAndClean: next },
                      })
                    }
                    label="检测红名并使用清洗卡"
                  />
                </Flex>
                <Flex align="center" height="37px">
                  <Text width="140px" fontSize="10.5px" color="textFaint">
                    使用后等待
                  </Text>
                  <Box flex="1" />
                  <Flex
                    height="23px"
                    px="9px"
                    bg="ink"
                    borderWidth="1px"
                    borderColor="line"
                    align="center"
                    gap="4px"
                  >
                    <MonoText fontSize="11px" color="textMain">
                      {settings.redName.waitAfterUseSeconds}
                    </MonoText>
                    <Text fontSize="9px" color="textFaint">
                      秒
                    </Text>
                  </Flex>
                </Flex>
                <Text fontSize="9.5px" color="textFaint" lineHeight="1.5">
                  背包无清洗卡时跳过，不会中断循环。
                </Text>
              </Flex>
            </Panel>
          </Flex>

          <Flex direction="column" gap="16px" width="332px" flexShrink={0}>
            <Panel height="164px" flexShrink={0}>
              <SectionHeader
                title="运行周期"
                action={
                  <MonoText fontSize="9px" color="textFaint">
                    CYCLE
                  </MonoText>
                }
              />
              <Flex direction="column" px="14px" py="4px">
                {[
                  ['连续运行', String(settings.runCycle.runMinutes), '分钟'],
                  ['休息', String(settings.runCycle.restMinutes), '分钟'],
                ].map(([label, value, unit]) => (
                  <Flex key={label} align="center" height="37px">
                    <Text width="120px" fontSize="10.5px" color="textFaint">
                      {label}
                    </Text>
                    <Box flex="1" />
                    <Flex
                      height="23px"
                      px="9px"
                      bg="ink"
                      borderWidth="1px"
                      borderColor="line"
                      align="center"
                      gap="4px"
                    >
                      <MonoText fontSize="11px" color="textMain">
                        {value}
                      </MonoText>
                      <Text fontSize="9px" color="textFaint">
                        {unit}
                      </Text>
                    </Flex>
                  </Flex>
                ))}
                <Flex align="center" gap="8px" pt="6px">
                  <Text fontSize="10.5px" color="textFaint">
                    今日累计
                  </Text>
                  <Box flex="1" />
                  <Text fontSize="12px" fontFamily="mono" color="gold">
                    —
                  </Text>
                </Flex>
                <Box mt="6px">
                  <ProgressBar value={0} />
                </Box>
              </Flex>
            </Panel>

            <Panel height="158px" flexShrink={0}>
              <SectionHeader
                title="距离与等待"
                action={
                  <MonoText fontSize="9px" color="textFaint">
                    DEFAULT
                  </MonoText>
                }
              />
              <Flex direction="column" px="14px" py="4px">
                {[
                  [
                    'NPC 接近范围',
                    `${settings.distanceAndWait.npcApproach.min} – ${settings.distanceAndWait.npcApproach.max}`,
                    '格',
                  ],
                  [
                    '回城等待',
                    `${settings.distanceAndWait.returnWait.min} – ${settings.distanceAndWait.returnWait.max}`,
                    '秒',
                  ],
                  [
                    '中转地图等待',
                    `${settings.distanceAndWait.transferWait.min} – ${settings.distanceAndWait.transferWait.max}`,
                    '秒',
                  ],
                ].map(([label, value, unit]) => (
                  <Flex key={label} align="center" height="37px">
                    <Text width="150px" fontSize="10.5px" color="textFaint">
                      {label}
                    </Text>
                    <Box flex="1" />
                    <Flex
                      height="23px"
                      px="9px"
                      bg="ink"
                      borderWidth="1px"
                      borderColor="line"
                      align="center"
                      gap="4px"
                    >
                      <MonoText fontSize="11px" color="textMain">
                        {value}
                      </MonoText>
                      <Text fontSize="9px" color="textFaint">
                        {unit}
                      </Text>
                    </Flex>
                  </Flex>
                ))}
              </Flex>
            </Panel>

            <Panel height="239px" flexShrink={0}>
              <SectionHeader
                title="日志与提醒"
                action={
                  <MonoText fontSize="9px" color="textFaint">
                    LOG
                  </MonoText>
                }
              />
              <Flex direction="column" px="14px" py="4px">
                <Flex align="center" gap="10px" height="46px">
                  <Box flex="1">
                    <Text fontSize="10.5px" color="textMain">
                      异常时记录详细日志
                    </Text>
                    <Text fontSize="9px" color="textFaint">
                      info 级别
                    </Text>
                  </Box>
                  <Switch
                    checked={settings.loggingAndAlerts.detailedOnError}
                    onChange={(next) =>
                      saveSettings({
                        ...settings,
                        loggingAndAlerts: {
                          ...settings.loggingAndAlerts,
                          detailedOnError: next,
                        },
                      })
                    }
                    label="异常时记录详细日志"
                  />
                </Flex>
                {[
                  {
                    label: '断线重连后继续原环节',
                    checked: settings.loggingAndAlerts.resumeAfterReconnect,
                    key: 'resumeAfterReconnect' as const,
                  },
                  {
                    label: '补货失败时推送通知',
                    checked: settings.loggingAndAlerts.notifyOnRestockFailure,
                    key: 'notifyOnRestockFailure' as const,
                  },
                ].map((option) => (
                  <Flex
                    key={option.label}
                    align="center"
                    gap="10px"
                    height="32px"
                  >
                    <Text flex="1" fontSize="10.5px" color="textMain">
                      {option.label}
                    </Text>
                    <Switch
                      checked={option.checked}
                      onChange={(next) =>
                        saveSettings({
                          ...settings,
                          loggingAndAlerts: {
                            ...settings.loggingAndAlerts,
                            [option.key]: next,
                          },
                        })
                      }
                      label={option.label}
                    />
                  </Flex>
                ))}
                <Flex align="center" height="37px">
                  <Text width="120px" fontSize="10.5px" color="textFaint">
                    日志保留
                  </Text>
                  <Box flex="1" />
                  <Flex
                    height="23px"
                    px="9px"
                    bg="ink"
                    borderWidth="1px"
                    borderColor="line"
                    align="center"
                    gap="4px"
                  >
                    <MonoText fontSize="11px" color="textMain">
                      {settings.loggingAndAlerts.retentionDays}
                    </MonoText>
                    <Text fontSize="9px" color="textFaint">
                      天
                    </Text>
                  </Flex>
                </Flex>
                <Text fontSize="9.5px" color="textFaint" lineHeight="1.5">
                  日志写入 logs/desk_*.log，单文件上限 20 MB。
                </Text>
              </Flex>
            </Panel>
          </Flex>
        </Flex>

        <Flex align="center" gap="12px" height="37px" px="10px">
          <Text fontSize="9.5px" color="gold">
            说明
          </Text>
          <Text fontSize="11.5px" color="textFaint">
            改动即时生效并自动保存，无需手动提交；休息期间自动暂停全部实例。
          </Text>
          <Box flex="1" />
          <MonoText fontSize="10px" color="textFaint">
            logs/desk_*.log
          </MonoText>
        </Flex>
      </Flex>
    </>
  );
}

function PlanContextMenu({
  state,
  onClose,
  onAction,
}: {
  state: { plan: PlanDetail; x: number; y: number } | null;
  onClose: () => void;
  onAction: (type: 'rename' | 'copy' | 'export' | 'delete') => void;
}) {
  if (!state) return null;
  return (
    <>
      <Box position="fixed" inset="0" zIndex="140" onClick={onClose} />
      <Flex
        role="menu"
        aria-label={state.plan.name}
        position="fixed"
        left={`${state.x}px`}
        top={`${state.y}px`}
        width="222px"
        bg="panel"
        borderWidth="1px"
        borderColor="line"
        direction="column"
        py="6px"
        zIndex="150"
        boxShadow="0 18px 40px rgba(0,0,0,0.45)"
      >
        {[
          {
            label: '重命名',
            type: 'rename' as const,
            icon: <Pencil size={11} color="var(--chakra-colors-text-sub)" />,
          },
          {
            label: '复制方案',
            type: 'copy' as const,
            icon: <Copy size={11} color="var(--chakra-colors-text-sub)" />,
          },
          {
            label: '导出方案',
            type: 'export' as const,
            icon: <Upload size={11} color="var(--chakra-colors-text-sub)" />,
          },
        ].map((item) => (
          <chakra.button
            key={item.type}
            type="button"
            role="menuitem"
            display="flex"
            alignItems="center"
            gap="8px"
            textAlign="left"
            height="32px"
            px="14px"
            color="textMain"
            _hover={{ bg: 'panelHi' }}
            onClick={() => onAction(item.type)}
          >
            {item.icon}
            <Text fontSize="10.5px">{item.label}</Text>
          </chakra.button>
        ))}
        <Box height="1px" bg="line" my="2px" />
        <chakra.button
          type="button"
          role="menuitem"
          display="flex"
          alignItems="center"
          gap="8px"
          textAlign="left"
          height="32px"
          px="14px"
          color="red"
          _hover={{ bg: 'panelHi' }}
          onClick={() => onAction('delete')}
        >
          <Trash2 size={11} color="var(--chakra-colors-red)" />
          <Text fontSize="10.5px">删除方案</Text>
        </chakra.button>
      </Flex>
    </>
  );
}

function newPlanId() {
  if (typeof crypto !== 'undefined' && 'randomUUID' in crypto) {
    return `plan-${crypto.randomUUID()}`;
  }
  return `plan-${Date.now().toString(36)}`;
}

export function PlanPage({
  planId = '',
  section,
  onSectionChange,
  onPlanSelect,
}: {
  planId?: string;
  section: PlanSection;
  onSectionChange: (section: PlanSection) => void;
  onPlanSelect?: (planId: string) => void;
}) {
  const { pushToast } = useToast();
  const queryClient = useQueryClient();
  const {
    data: library = [],
    isLoading,
    isError,
    error,
  } = useQuery(planLibraryQuery);
  const plans = library.map((plan, index) => toPlanDetail(plan, index + 1));
  const [selectedPlan, setSelectedPlan] = useState(planId);
  const [planMenu, setPlanMenu] = useState<{
    plan: PlanDetail;
    x: number;
    y: number;
  } | null>(null);
  const [planDialog, setPlanDialog] = useState<{
    mode: PlanDialogMode;
    plan?: PlanDetail;
    source?: Plan;
  } | null>(null);

  useEffect(() => {
    setSelectedPlan(planId);
  }, [planId]);
  useEffect(() => {
    if (plans.length > 0 && !plans.some((plan) => plan.id === selectedPlan)) {
      setSelectedPlan(plans[0].id);
    }
  }, [plans, selectedPlan]);

  const activePlanId = plans.some((plan) => plan.id === selectedPlan)
    ? selectedPlan
    : plans[0]?.id;
  const { data: plan } = useQuery(planQuery(activePlanId));
  const scanQuery = useQuery({
    queryKey: ['plans', activePlanId, 'windows'],
    queryFn: () =>
      activePlanId ? planApi.scanWindows(activePlanId) : Promise.resolve(null),
    enabled: section === 'binding' && Boolean(activePlanId),
    staleTime: 0,
    refetchInterval:
      section === 'binding' && plan
        ? plan.windowBinding.scanIntervalSeconds * 1000
        : false,
  });

  const refresh = async () => {
    await queryClient.invalidateQueries({ queryKey: ['plans'] });
    if (activePlanId) {
      await queryClient.invalidateQueries({
        queryKey: ['plans', activePlanId],
      });
    }
  };
  const run = async (
    action: () => Promise<unknown>,
    success: string,
  ): Promise<boolean> => {
    try {
      pushToast(success);
      await action();
      await refresh();
      return true;
    } catch (cause) {
      pushToast(cause instanceof Error ? cause.message : String(cause), {
        tone: 'red',
      });
      return false;
    }
  };
  const toastError = (message: string) => pushToast(message, { tone: 'red' });

  const rules = section === 'rules';

  const handlePlanAction = (type: 'rename' | 'copy' | 'export' | 'delete') => {
    const target = planMenu?.plan;
    setPlanMenu(null);
    if (!target) return;
    if (type === 'export') {
      pushToast('方案导出接口尚未接入');
      return;
    }
    if (type === 'copy') {
      void (async () => {
        try {
          const source = await planApi.loadPlan(target.id);
          if (!source) throw new Error('源方案不存在');
          setPlanDialog({ mode: 'copy', plan: target, source });
        } catch (cause) {
          toastError(cause instanceof Error ? cause.message : String(cause));
        }
      })();
      return;
    }
    setPlanDialog({ mode: type, plan: target });
  };

  const handlePlanDialogConfirm = async (
    name: string,
    copyOptions?: PlanCopyOptions,
  ) => {
    const mode = planDialog?.mode;
    const target = planDialog?.plan;
    const sourcePlan = planDialog?.source;
    setPlanDialog(null);
    if (!mode) return;
    if (mode === 'new') {
      const id = newPlanId();
      const created = await run(
        () => planApi.createPlan(id, name),
        '方案已创建',
      );
      if (created) {
        setSelectedPlan(id);
        onPlanSelect?.(id);
      }
      return;
    }
    if (!target) return;
    if (mode === 'rename') {
      const current = library.find((item) => item.id === target.id);
      await run(
        () =>
          planApi.updatePlanMeta(
            target.id,
            name,
            current?.enabled ?? target.enabled,
          ),
        '方案已重命名',
      );
      return;
    }
    if (mode === 'copy') {
      try {
        const source = sourcePlan ?? (await planApi.loadPlan(target.id));
        if (!source) throw new Error('源方案不存在');
        const options = copyOptions ?? {
          routes: true,
          purchaseItems: true,
          matchRules: true,
        };
        const id = newPlanId();
        const now = Date.now();
        await planApi.savePlan({
          ...source,
          id,
          name,
          createdAt: now,
          updatedAt: now,
          windowBinding: {
            ...source.windowBinding,
            matchRules: options.matchRules
              ? source.windowBinding.matchRules
              : {
                  groups: [],
                  secondaryCheck:
                    source.windowBinding.matchRules.secondaryCheck,
                },
            excludedWindowFingerprints: [],
          },
          routePlan: {
            ...source.routePlan,
            routes: options.routes ? source.routePlan.routes : [],
          },
          purchaseItems: {
            ...source.purchaseItems,
            items: options.purchaseItems ? source.purchaseItems.items : [],
          },
        });
        await refresh();
        pushToast('方案已复制');
        setSelectedPlan(id);
        onPlanSelect?.(id);
      } catch (cause) {
        toastError(cause instanceof Error ? cause.message : String(cause));
      }
      return;
    }
    if (mode === 'delete') {
      const deleted = await run(
        () => planApi.deletePlan(target.id),
        '方案已删除',
      );
      if (deleted) {
        const remaining = plans.filter((item) => item.id !== target.id);
        const next = remaining[0]?.id;
        setSelectedPlan(next ?? '');
        if (next) onPlanSelect?.(next);
      }
    }
  };

  if (isLoading) {
    return (
      <Flex flex="1" align="center" justify="center">
        <Text fontSize="12px" color="textSub">
          正在加载方案库…
        </Text>
      </Flex>
    );
  }
  if (isError) {
    return (
      <Flex
        flex="1"
        align="center"
        justify="center"
        direction="column"
        gap="10px"
      >
        <Text fontSize="12px" color="red">
          方案库加载失败：
          {error instanceof Error ? error.message : String(error)}
        </Text>
        <KButton size="sm" onClick={() => void refresh()}>
          重试
        </KButton>
      </Flex>
    );
  }
  if (plans.length === 0) {
    return (
      <>
        <PlanLibraryEmptyState
          planCount={plans.length}
          onNew={() => setPlanDialog({ mode: 'new' })}
        />
        {planDialog ? (
          <PlanDialog
            mode={planDialog.mode}
            planName={planDialog.plan?.name}
            sourcePlan={planDialog.source}
            onClose={() => setPlanDialog(null)}
            onConfirm={(name, copyOptions) =>
              void handlePlanDialogConfirm(name, copyOptions)
            }
          />
        ) : null}
      </>
    );
  }
  if (!plan) {
    return (
      <Flex flex="1" align="center" justify="center">
        <Text fontSize="12px" color="textSub">
          正在加载方案…
        </Text>
      </Flex>
    );
  }

  const baseMeta = sectionMeta[section];
  const planOrdinal = plans.find((item) => item.id === plan.id)?.ordinal ?? 1;
  const planLabel = formatOrdinal(planOrdinal);
  const matchedCount = scanQuery.data?.matched.length ?? 0;
  const groups = plan.windowBinding.matchRules.groups;
  const conditionCount = groups.reduce(
    (total, group) => total + group.conditions.length,
    0,
  );
  const defaultTemplate = plan.mapTemplates.find((item) => item.isDefault);
  const overrideCount = plan.mapTemplates.reduce(
    (total, template) => total + template.recognitionItems.length,
    0,
  );
  const routeNames = plan.routePlan.routes
    .map((route) => `${route.name}${route.enabled ? '' : '（关闭）'}`)
    .join(' → ');
  const subtitleBySection: Record<PlanSection, string> = {
    binding: `方案 ${planLabel} · ${matchedCount} 个实例共享 · 含 ${plan.routePlan.routes.length} 条路线 · 改动即时生效`,
    rules: `方案 ${planLabel} · ${groups.length} 组 · ${conditionCount} 条条件 · 规则变化实时重算`,
    templates: `${plan.mapTemplates.length} 个模板 · 默认「${defaultTemplate?.name ?? '未设置'}」 · 共 ${overrideCount} 项覆盖`,
    routes: `方案 ${planLabel} · ${routeNames || '尚未添加路线'} · 线内环节固定顺序`,
    purchase: `方案 ${planLabel} · ${plan.purchaseItems.items.length} 项补货规则 · 自动购买${plan.purchaseItems.autoPurchase ? '开启' : '关闭'}`,
    settings: `方案 ${planLabel} · 回城与周期参数 · 运行 ${plan.otherSettings.runCycle.runMinutes} 分 / 休息 ${plan.otherSettings.runCycle.restMinutes} 分`,
  };
  const hintBySection: Record<PlanSection, string> = {
    binding: `${matchedCount} 个实例 · 改动即时生效`,
    rules: `${groups.length} 组规则 · 改动即时生效`,
    templates: `${plan.mapTemplates.length} 个模板 · 改动即时生效`,
    routes: `${plan.routePlan.routes.length} 条路线 · 改动即时生效`,
    purchase: `${plan.purchaseItems.items.length} 项 · 改动即时生效`,
    settings: '改动即时生效',
  };
  const meta = {
    ...baseMeta,
    path: baseMeta.path.replace('{plan}', plan.name),
    subtitle: subtitleBySection[section],
    hint: hintBySection[section],
  };

  const workspace: PlanWorkspaceValue = {
    plan,
    planId: plan.id,
    ordinal: planOrdinal,
    refresh,
    run,
    toastError,
  };

  return (
    <PlanWorkspaceContext.Provider value={workspace}>
      <Flex flex="1" minW="0" minH="0">
        <PlanSidebar
          plans={plans}
          selectedId={plan.id}
          onSelect={(next) => {
            setSelectedPlan(next);
            onPlanSelect?.(next);
          }}
          onNew={() => setPlanDialog({ mode: 'new' })}
          onContextMenu={(target, x, y) => setPlanMenu({ plan: target, x, y })}
          scopeLabel={
            section === 'binding' ? `${matchedCount} 个实例` : undefined
          }
          description={
            section === 'binding'
              ? `一个实例只绑定一个方案；方案内的 ${plan.routePlan.routes.length} 条路线按顺序轮转。`
              : section === 'templates'
                ? '模板按名称区分（如「比奇省 · GOM」）；默认模板作基准，其余只覆盖不同项。'
                : '所有实例共用一套参数，无需逐个配置。'
          }
        />
        <Flex
          direction="column"
          flex="1"
          minW="0"
          minH="0"
          p="30px 40px"
          gap="20px"
        >
          {rules ? (
            <RulesSection
              onBack={() => onSectionChange('binding')}
              onNavigate={onSectionChange}
            />
          ) : section === 'routes' ? (
            <RoutesSection onSectionChange={onSectionChange} />
          ) : section === 'purchase' ? (
            <PurchaseSection onSectionChange={onSectionChange} />
          ) : section === 'settings' ? (
            <SettingsSection onSectionChange={onSectionChange} />
          ) : (
            <>
              <PageHeader
                path={meta.path}
                title={meta.title}
                note={meta.note}
                subtitle={meta.subtitle}
                actions={
                  <>
                    <PlanSwitch
                      compact={section !== 'binding' && section !== 'templates'}
                      checked={plan.enabled}
                      onChange={(next) => {
                        void run(
                          () =>
                            planApi.updatePlanMeta(plan.id, plan.name, next),
                          '方案已更新',
                        );
                      }}
                      hint={
                        section === 'templates'
                          ? '名称自定 · 按「地图 + 客户端」区分即可'
                          : '默认开启 · 关闭后不参与运行'
                      }
                    />
                    {section === 'binding' ? (
                      <>
                        <Box width="1px" height="22px" bg="line" />
                        <KButton
                          size="lg"
                          onClick={() => onSectionChange('rules')}
                        >
                          匹配规则 →
                        </KButton>
                        <KButton
                          size="lg"
                          onClick={() => onSectionChange('routes')}
                        >
                          进图路线 →
                        </KButton>
                        <KButton
                          size="lg"
                          variant="primary"
                          disabled={scanQuery.isFetching}
                          onClick={() => void scanQuery.refetch()}
                        >
                          重新扫描
                        </KButton>
                      </>
                    ) : null}
                  </>
                }
              />
              <PlanTabs
                active={section}
                onChange={onSectionChange}
                hint={meta.hint}
              />
              <Flex direction="column" flex="1" minH="0">
                {section === 'binding' ? (
                  <BindingSection
                    onNavigate={onSectionChange}
                    scanData={scanQuery.data ?? undefined}
                    scanLoading={scanQuery.isPending}
                    scanError={
                      scanQuery.error instanceof Error
                        ? scanQuery.error.message
                        : scanQuery.error
                          ? String(scanQuery.error)
                          : null
                    }
                    onRescan={() => void scanQuery.refetch()}
                  />
                ) : null}
                {section === 'templates' ? <TemplatesSection /> : null}
              </Flex>
            </>
          )}
        </Flex>
      </Flex>
      <PlanContextMenu
        state={planMenu}
        onClose={() => setPlanMenu(null)}
        onAction={handlePlanAction}
      />
      {planDialog ? (
        <PlanDialog
          mode={planDialog.mode}
          planName={planDialog.plan?.name}
          sourcePlan={planDialog.source}
          onClose={() => setPlanDialog(null)}
          onConfirm={(name, copyOptions) =>
            void handlePlanDialogConfirm(name, copyOptions)
          }
        />
      ) : null}
    </PlanWorkspaceContext.Provider>
  );
}
