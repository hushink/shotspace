import { Box, chakra, Flex, Text } from '@chakra-ui/react';
import { useQuery } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import {
  Ban,
  Check,
  Copy as CopyIcon,
  Eye,
  Lock,
  Pause,
  Play,
  RotateCw,
  Square,
} from 'lucide-react';
import { Fragment, useState } from 'react';
import { useAppState } from '../../app/appState';
import {
  settledStageSummaries,
  settledStages,
  stepStages,
} from '../../app/mockData';
import { planApi } from '../../app/planApi';
import {
  eventsQuery,
  hudQuery,
  instancesQuery,
  routesQuery,
  settledStepsQuery,
  stepsQuery,
} from '../../app/queries';
import {
  EMERGENCY_HOTKEY_LABEL,
  type RuntimeStatus,
  runtimeFreezeInstance,
  runtimeRescan,
  runtimeSetMasterSwitch,
  runtimeStartInstance,
  runtimeStopInstance,
} from '../../app/runtimeApi';
import {
  buildRuntimeWorkbenchView,
  type RuntimeStepPanel,
  type RuntimeWorkbenchData,
  type RuntimeWorkbenchView,
  useRuntimeWorkbench,
} from '../../app/runtimeWorkbench';
import type {
  InstanceStatus,
  InstanceSummary,
  StagePanelStatus,
  StepStatus,
  WorkbenchMode,
} from '../../app/types';
import {
  Dot,
  Eyebrow,
  GoldRule,
  KButton,
  MonoText,
  PageHeader,
  Panel,
  ProgressBar,
  Tag,
} from '../../components/ui/Primitives';
import { useToast } from '../../components/ui/Toast';

const InstanceCardButton = chakra('button');

const statusText: Record<InstanceStatus, string> = {
  running: '运行中',
  waiting: '待运行',
  abnormal: '异常',
};

const statusTone: Record<InstanceStatus, string> = {
  running: 'jade',
  waiting: 'amber',
  abnormal: 'red',
};

const stepStatusText: Record<StepStatus, string> = {
  done: '完成',
  active: '进行中',
  pending: '待执行',
};

const stageStatusText: Record<StagePanelStatus, string> = {
  done: '已完成',
  active: '进行中',
  pending: '待执行',
};

function demoStepPanel(mode: WorkbenchMode): RuntimeStepPanel {
  if (mode === 'settled') {
    return {
      countLabel: '03 / 03 步',
      modeLabel: '路线 01 白天刷图 · 环节 04/04 · 顺序',
      footnote:
        '步骤属于环节 04「收尾结算」，由 方案 › 进图路线 定义；实例只读本轮结果',
      selectedStageId: 'stage-4',
      stages: settledStages,
    };
  }
  const modeLabel =
    mode === 'random' ? '随机' : mode === 'ai' ? 'AI 择优' : '顺序';
  return {
    countLabel: '06 / 12 步',
    modeLabel: `路线 01 白天刷图 · 环节 02/04 · ${modeLabel}`,
    footnote:
      '步骤属于环节 02「地图循环打怪」，由 方案 › 进图路线 定义；实例只读',
    selectedStageId: 'stage-2',
    stages: stepStages,
  };
}

const modeHint: Record<WorkbenchMode, { label: string; next?: string }> = {
  live: { label: '路线间 顺序 · 无限循环 · 线内固定顺序' },
  random: {
    label: '路线间 随机 · 3 条等概率抽取 · 线内固定顺序',
    next: '下一路线 · 待抽取',
  },
  ai: {
    label: '路线间 AI 自动 · 按收益 / 时段 / 失败率择优 · 线内固定顺序',
    next: 'AI 下一选 · 打宝专线 0.82',
  },
  settled: { label: '路线间 顺序 · 无限循环 · 线内固定顺序' },
  unbound: { label: '路线间 顺序 · 无限循环 · 线内固定顺序' },
};

type InstanceAction = 'start' | 'pause' | 'stop' | 'details' | 'exclude';

function InstanceSidebar({
  selectedId,
  onSelect,
  items,
  countLabel,
  footer,
  empty = false,
  onInstanceAction,
}: {
  selectedId?: string;
  onSelect?: (id: string) => void;
  items: InstanceSummary[];
  countLabel?: string;
  footer: string;
  empty?: boolean;
  onInstanceAction?: (
    action: InstanceAction,
    instance: InstanceSummary,
  ) => void;
}) {
  const { pushToast } = useToast();
  const [menu, setMenu] = useState<{
    instance: InstanceSummary;
    x: number;
    y: number;
  } | null>(null);
  return (
    <Flex
      direction="column"
      width={{ base: '176px', lg: '304px' }}
      flexShrink={0}
      minH="0"
      bg="inkRaise"
      p={{ base: '8px 12px', lg: '22px 20px' }}
      gap={{ base: '4px', lg: '16px' }}
      display={empty ? { base: 'none', lg: 'flex' } : 'flex'}
    >
      <Flex align="center" justify="space-between" gap="8px" height="20px">
        <Flex align="center" gap="8px">
          <GoldRule height="13px" />
          <Text fontSize="13.5px" color="textMain" lineHeight="20px">
            实例
          </Text>
        </Flex>
        <Text
          fontFamily="body"
          fontSize="10.5px"
          color={empty ? 'textFaint' : 'gold'}
          whiteSpace="nowrap"
        >
          {countLabel ?? `${items.length} 个实例`}
        </Text>
      </Flex>
      <Text
        fontSize="9.5px"
        color="textFaint"
        lineHeight="14px"
        display={{ base: 'none', lg: 'block' }}
      >
        {empty
          ? 'INSTANCES · 服务待启用 · 新建方案后开始扫描'
          : 'INSTANCES · 自动接管 · 无需手动加入'}
      </Text>

      <Flex
        direction="column"
        gap="8px"
        minH="0"
        overflowX="hidden"
        overflowY="auto"
        display={empty ? { base: 'none', lg: 'flex' } : 'flex'}
      >
        {empty ? (
          <Flex
            direction="column"
            align="center"
            justify="center"
            gap="9px"
            height="156px"
            borderWidth="1px"
            borderColor="lineSoft"
            px="16px"
            textAlign="center"
          >
            <Text fontFamily="heading" fontSize="22px" color="goldDim">
              未
            </Text>
            <Text fontSize="11px" color="textSub">
              还没有实例
            </Text>
            <Text fontSize="9px" color="textFaint" lineHeight="1.6">
              新建方案并启动游戏后，命中的窗口会自动出现在这里。
            </Text>
          </Flex>
        ) : (
          items.map((instance) => {
            const selected = selectedId === instance.id;
            return (
              <InstanceCardButton
                key={`${instance.id}-${instance.server}`}
                type="button"
                width={{ base: '148px', lg: '264px' }}
                height={{ base: '54px', lg: '89px' }}
                textAlign="left"
                position="relative"
                bg={selected ? 'panel' : 'transparent'}
                border="none"
                cursor="pointer"
                px={{ base: '8px', lg: '14px' }}
                py={{ base: '6px', lg: '13px' }}
                flexShrink={0}
                aria-pressed={selected}
                _hover={{ bg: selected ? 'panel' : 'panelHi' }}
                onClick={() => onSelect?.(instance.id)}
                onContextMenu={(event) => {
                  event.preventDefault();
                  setMenu({
                    instance,
                    x: event.clientX,
                    y: event.clientY,
                  });
                }}
              >
                {selected ? (
                  <Box
                    position="absolute"
                    left={{ base: '8px', lg: '14px' }}
                    top={{ base: '6px', lg: '13px' }}
                    width="2px"
                    height={{ base: '40px', lg: '58px' }}
                    bg="gold"
                  />
                ) : null}
                <Flex
                  direction="column"
                  gap={{ base: '3px', lg: '6px' }}
                  ml={{ base: '8px', lg: '14px' }}
                  width={{ base: '118px', lg: '222px' }}
                  minW="0"
                >
                  <Flex align="center" gap="8px" height="20px">
                    <MonoText fontSize="9.5px" color="gold" flexShrink={0}>
                      {instance.id}
                    </MonoText>
                    <Text fontSize="13.5px" color="textMain" truncate>
                      {instance.name}
                    </Text>
                    <Box flex="1" />
                    <Text
                      fontSize="10.5px"
                      color={statusTone[instance.status]}
                      whiteSpace="nowrap"
                    >
                      {statusText[instance.status]}
                    </Text>
                  </Flex>
                  <Text
                    fontSize="10.5px"
                    color="textFaint"
                    truncate
                    lineHeight="15px"
                  >
                    {instance.server} · {instance.route}
                  </Text>
                  <Flex
                    align="center"
                    gap="9px"
                    height="16px"
                    display={{ base: 'none', lg: 'flex' }}
                  >
                    <Text fontSize="9px" color="textFaint" whiteSpace="nowrap">
                      {instance.stage}
                    </Text>
                    <Box width="70px" height="2px" bg="line" flexShrink={0}>
                      <Box
                        height="2px"
                        width={instance.status === 'abnormal' ? '8px' : '28px'}
                        bg={instance.status === 'abnormal' ? 'red' : 'jade'}
                      />
                    </Box>
                    <Box flex="1" />
                    <Flex
                      align="center"
                      justify="center"
                      minW="31px"
                      height="16px"
                      px="6px"
                      borderWidth="1px"
                      borderColor="line"
                      flexShrink={0}
                    >
                      <Text fontSize="8.5px" color="gold">
                        {instance.mode}
                      </Text>
                    </Flex>
                  </Flex>
                </Flex>
              </InstanceCardButton>
            );
          })
        )}
      </Flex>

      <Box flex="1" display={{ base: 'none', lg: 'block' }} />
      <Text
        fontSize="9px"
        color="textFaint"
        lineHeight="13px"
        display={{ base: 'none', lg: 'block' }}
      >
        {footer}
      </Text>

      {menu ? (
        <>
          <Box
            position="fixed"
            inset="0"
            zIndex="140"
            onClick={() => setMenu(null)}
          />
          <Flex
            role="menu"
            aria-label={menu.instance.name}
            position="fixed"
            left={`${menu.x}px`}
            top={`${menu.y}px`}
            width="222px"
            bg="panel"
            borderWidth="1px"
            borderColor="line"
            direction="column"
            py="6px"
            zIndex="150"
            boxShadow="0 18px 40px rgba(0,0,0,0.45)"
          >
            <Box
              px="14px"
              py="8px"
              borderBottomWidth="1px"
              borderColor="lineSoft"
            >
              <Text fontSize="11.5px" color="textMain">
                {menu.instance.name} · {menu.instance.account}
              </Text>
              <Text fontSize="9px" color="textFaint" mt="3px">
                实例 {menu.instance.id} · {statusText[menu.instance.status]}
              </Text>
            </Box>
            {[
              {
                action: 'start' as const,
                label: '启动运行',
                message: '已启动实例运行（示例）',
                icon: <Play size={11} color="var(--chakra-colors-gold)" />,
                color: 'gold',
              },
              {
                action: 'pause' as const,
                label: '暂停',
                message: '已暂停实例（示例）',
                icon: <Pause size={11} color="var(--chakra-colors-text-sub)" />,
                color: 'textMain',
              },
              {
                action: 'stop' as const,
                label: '停止',
                message: '已停止实例（示例）',
                icon: <Square size={10} color="var(--chakra-colors-red)" />,
                color: 'red',
              },
              {
                action: 'details' as const,
                label: '查看运行详情',
                message: '已打开运行详情（示例）',
                icon: <Eye size={11} color="var(--chakra-colors-text-sub)" />,
                color: 'textMain',
              },
              {
                action: 'exclude' as const,
                label: '加入排除名单',
                message: '已加入排除名单（示例）',
                icon: <Ban size={11} color="var(--chakra-colors-gold)" />,
                color: 'gold',
              },
            ].map((item) => (
              <chakra.button
                key={item.label}
                type="button"
                role="menuitem"
                display="flex"
                alignItems="center"
                gap="8px"
                textAlign="left"
                height="32px"
                px="14px"
                color={item.color}
                _hover={{ bg: 'panelHi' }}
                onClick={() => {
                  const instance = menu.instance;
                  setMenu(null);
                  if (onInstanceAction) onInstanceAction(item.action, instance);
                  else pushToast(item.message);
                }}
              >
                {item.icon}
                <Text fontSize="10.5px">{item.label}</Text>
              </chakra.button>
            ))}
          </Flex>
        </>
      ) : null}
    </Flex>
  );
}

function StatusPanel({
  mode,
  view,
}: {
  mode: WorkbenchMode;
  view?: RuntimeWorkbenchView;
}) {
  const { data: queriedRoutes = [] } = useQuery({
    ...routesQuery,
    enabled: !view,
  });
  const routeRows = view ? view.routes : queriedRoutes;
  const runtime = view?.status;
  const metrics = runtime
    ? ([
        ['当前环节', runtime.stage, 'gold'],
        ['当前路线', runtime.route, 'jade'],
        ['步骤', runtime.steps, 'main'],
        ['线内进度', runtime.stageProgress, 'main'],
        ['已用', runtime.elapsed, 'main'],
        ['预计剩余', runtime.eta, 'main'],
        ['心跳', runtime.heartbeat, 'jade'],
      ] as const)
    : ([
        ['当前环节', 'F2 · 地图循环打怪', 'gold'],
        ['当前路线', '01 · 白天刷图', 'jade'],
        ['步骤', '06 / 12', 'main'],
        ['线内进度', '02 / 04 · 50%', 'main'],
        ['已用', '41:12', 'main'],
        ['预计剩余', '6 分', 'main'],
        ['心跳', '1.2 s', 'jade'],
      ] as const);
  const liveTone = view ? view.status.liveTone : 'jade';
  const liveLabel = view ? view.status.liveLabel : 'LIVE';
  const activeRouteId = view ? view.status.route.split(' · ')[0] : null;
  return (
    <Panel
      height={{ base: 'auto', lg: '119px' }}
      flexShrink={0}
      px="20px"
      py="16px"
      position="relative"
    >
      <Text
        position="absolute"
        width="1px"
        height="1px"
        overflow="hidden"
        clipPath="inset(50%)"
      >
        运行状态
      </Text>
      {view ? null : (
        <Text
          position="absolute"
          width="1px"
          height="1px"
          overflow="hidden"
          clipPath="inset(50%)"
        >
          01 白天刷图
        </Text>
      )}
      <Flex
        align="center"
        height={{ base: 'auto', lg: '35px' }}
        gap={{ base: '10px 18px', lg: '22px' }}
        flexWrap={{ base: 'wrap', lg: 'nowrap' }}
      >
        {metrics.map(([label, value, tone]) => (
          <Box
            key={label}
            minW="0"
            flex={{ base: '1 1 120px', lg: '0 1 auto' }}
          >
            <Text
              fontSize="10px"
              color="textFaint"
              lineHeight="14px"
              whiteSpace={{ base: 'normal', lg: 'nowrap' }}
            >
              {label}
            </Text>
            <Text
              fontSize="11.5px"
              lineHeight="17px"
              color={
                tone === 'gold' ? 'gold' : tone === 'jade' ? 'jade' : 'textMain'
              }
              fontFamily={
                label === '步骤' ||
                label === '线内进度' ||
                label === '已用' ||
                label === '心跳'
                  ? 'mono'
                  : 'body'
              }
              whiteSpace="nowrap"
            >
              {value}
            </Text>
          </Box>
        ))}
        <Box flex="1" />
        <Flex align="center" gap="6px">
          <Dot tone={liveTone} />
          <MonoText fontSize="9px" color={liveTone}>
            {liveLabel}
          </MonoText>
        </Flex>
      </Flex>
      <Box mt="12px">
        <ProgressBar value={view ? view.status.progress : 46} height="4px" />
      </Box>
      <Flex
        align="center"
        gap="8px"
        mt="12px"
        height="24px"
        minW="0"
        overflowX="auto"
      >
        <Text fontSize="9px" color="goldDim" whiteSpace="nowrap">
          轮转概览
        </Text>
        {routeRows.length === 0 ? (
          <Text fontSize="9px" color="textFaint" whiteSpace="nowrap">
            暂无路线
          </Text>
        ) : null}
        {routeRows.map((route, index) => {
          const active = view ? route.id === activeRouteId : index === 0;
          return (
            <Fragment key={route.id}>
              <Flex
                align="center"
                gap="7px"
                height="24px"
                px="10px"
                bg={active ? 'goldWash' : 'transparent'}
                borderWidth="1px"
                borderColor={active ? 'goldDim' : 'lineSoft'}
                borderRadius="2px"
                flexShrink={0}
                opacity={route.disabled ? 0.55 : 1}
              >
                <MonoText fontSize="9px" color={active ? 'gold' : 'textFaint'}>
                  {route.id}
                </MonoText>
                <Text
                  fontSize="11px"
                  color={active ? 'textMain' : 'textSub'}
                  whiteSpace="nowrap"
                >
                  {route.name}
                </Text>
                <MonoText fontSize="9px" color={active ? 'gold' : 'textFaint'}>
                  {route.progress}
                </MonoText>
              </Flex>
              {index < routeRows.length - 1 ? (
                <Text fontSize="10px" color="line" fontFamily="mono">
                  →
                </Text>
              ) : null}
            </Fragment>
          );
        })}
        <RotateCw size={11} color="var(--chakra-colors-line)" />
        <Box flex="1" />
        <Text fontSize="9px" color="amber" whiteSpace="nowrap">
          急停 {EMERGENCY_HOTKEY_LABEL}
        </Text>
        <Text fontSize="9px" color="textFaint" whiteSpace="nowrap">
          {view ? view.status.rotationLabel : modeHint[mode].label}
        </Text>
      </Flex>
    </Panel>
  );
}

function StepTable({
  settled = false,
  mode = 'live',
  view,
  onOpenPlan,
}: {
  settled?: boolean;
  mode?: WorkbenchMode;
  view?: RuntimeWorkbenchView;
  onOpenPlan?: () => void;
}) {
  const { data: queriedSteps = [] } = useQuery({
    ...(settled ? settledStepsQuery : stepsQuery),
    enabled: !view,
  });
  const stepRows = view ? view.steps : queriedSteps;
  const displaySteps = settled
    ? stepRows.map((step) => ({ ...step, status: 'done' as StepStatus }))
    : stepRows;
  const panel = view ? view.stepPanel : demoStepPanel(mode);
  const summary = settled && !view ? settledStageSummaries : undefined;
  const rows = displaySteps.map((step) => {
    const active = step.status === 'active';
    return (
      <Flex
        key={`${step.index}-${step.name}`}
        align="center"
        gap="10px"
        height="28px"
        px="18px"
        position="relative"
        borderBottomWidth="1px"
        borderColor="lineSoft"
        bg={active ? 'goldWash' : 'transparent'}
        flexShrink={0}
      >
        {active ? (
          <Box
            position="absolute"
            left="0"
            top="6px"
            width="2px"
            height="17px"
            bg="gold"
          />
        ) : null}
        <MonoText
          width="20px"
          flexShrink={0}
          fontSize="10px"
          color="textFaint"
          lineHeight="13px"
        >
          {step.index}
        </MonoText>
        <MonoText
          width="44px"
          flexShrink={0}
          fontSize="9px"
          color="goldDim"
          lineHeight="12px"
        >
          {step.kind}
        </MonoText>
        <Text
          width="144px"
          flexShrink={0}
          fontSize="11px"
          color="textMain"
          lineHeight="16px"
          truncate
        >
          {step.name}
        </Text>
        <Text
          flex="1"
          minW="0"
          fontSize="9.5px"
          color="textFaint"
          lineHeight="14px"
          truncate
        >
          {step.target}
        </Text>
        <MonoText
          width="46px"
          flexShrink={0}
          fontSize="9.5px"
          color={step.duration === '—' ? 'textFaint' : 'textSub'}
          lineHeight="13px"
        >
          {step.duration}
        </MonoText>
        <Flex width="46px" flexShrink={0} align="center">
          {step.status === 'done' ? (
            <Check size={12} color="var(--chakra-colors-jade)" />
          ) : (
            <Text
              fontSize="9.5px"
              lineHeight="14px"
              color={active ? 'gold' : 'textFaint'}
              whiteSpace="nowrap"
            >
              {stepStatusText[step.status]}
            </Text>
          )}
        </Flex>
      </Flex>
    );
  });
  return (
    <Panel
      width={{ base: '100%', lg: '696px' }}
      height="510px"
      flexShrink={0}
      overflow="hidden"
      minW="0"
    >
      <Flex direction="column" height="full">
        <Flex
          align="center"
          gap="10px"
          height="37px"
          px="18px"
          borderBottomWidth="1px"
          borderColor="lineSoft"
          flexShrink={0}
        >
          <GoldRule height="12px" />
          <Text
            fontSize="12px"
            color="textMain"
            lineHeight="17px"
            whiteSpace="nowrap"
          >
            当前环节步骤
          </Text>
          <Text
            fontSize="9px"
            color="textFaint"
            lineHeight="13px"
            whiteSpace="nowrap"
          >
            {panel.countLabel}
          </Text>
          <Box flex="1" />
          <Text
            fontSize="9px"
            color="textFaint"
            lineHeight="13px"
            whiteSpace="nowrap"
          >
            {panel.modeLabel}
          </Text>
        </Flex>
        <Flex
          align="center"
          gap="8px"
          height="58px"
          px="18px"
          borderBottomWidth="1px"
          borderColor="lineSoft"
          flexShrink={0}
          overflowX="auto"
        >
          {panel.stages.length === 0 ? (
            <Text fontSize="9px" color="textFaint" whiteSpace="nowrap">
              暂无环节
            </Text>
          ) : (
            panel.stages.map((stage) => {
              const selected = panel.selectedStageId === stage.id;
              const numberColor = selected ? 'gold' : 'textFaint';
              const nameColor = selected
                ? 'textMain'
                : stage.status === 'done'
                  ? 'textSub'
                  : stage.status === 'active'
                    ? 'textMain'
                    : 'textFaint';
              const statusColor =
                stage.status === 'done'
                  ? 'jade'
                  : stage.status === 'active'
                    ? 'gold'
                    : 'textFaint';
              return (
                <Flex
                  key={stage.id}
                  direction="column"
                  width="159px"
                  height="42px"
                  flexShrink={0}
                  px="8px"
                  pt="7px"
                  bg={selected ? 'goldWash' : 'transparent'}
                  borderWidth="1px"
                  borderColor={selected ? 'goldDim' : 'lineSoft'}
                  borderRadius="2px"
                >
                  <Flex align="center" gap="5px" height="14px" minW="0">
                    <MonoText
                      fontSize="9px"
                      color={numberColor}
                      lineHeight="12px"
                      flexShrink={0}
                    >
                      {stage.index}
                    </MonoText>
                    <Text
                      fontSize="10px"
                      color={nameColor}
                      lineHeight="14px"
                      truncate
                    >
                      {stage.name}
                    </Text>
                  </Flex>
                  <Text
                    mt="2px"
                    fontSize="8.5px"
                    color={statusColor}
                    lineHeight="12px"
                    whiteSpace="nowrap"
                  >
                    {stage.stepCount} 步 · {stageStatusText[stage.status]}
                  </Text>
                </Flex>
              );
            })
          )}
        </Flex>
        <Flex
          align="center"
          height="25px"
          px="18px"
          borderBottomWidth="1px"
          borderColor="lineSoft"
          flexShrink={0}
          gap="10px"
        >
          {[
            { label: '#', width: '20px', mono: true },
            { label: '类型', width: '44px', mono: false },
            { label: '步骤', width: '144px', mono: false },
            { label: '参数', width: 'auto', mono: false },
            { label: '耗时', width: '46px', mono: false },
            { label: '状态', width: '46px', mono: false },
          ].map((column) =>
            column.mono ? (
              <MonoText
                key={column.label}
                width={column.width === 'auto' ? undefined : column.width}
                flex={column.width === 'auto' ? '1' : undefined}
                minW={column.width === 'auto' ? '0' : undefined}
                flexShrink={column.width === 'auto' ? 1 : 0}
                fontSize="9px"
                color="textFaint"
                lineHeight="12px"
                whiteSpace="nowrap"
              >
                {column.label}
              </MonoText>
            ) : (
              <Text
                key={column.label}
                width={column.width === 'auto' ? undefined : column.width}
                flex={column.width === 'auto' ? '1' : undefined}
                minW={column.width === 'auto' ? '0' : undefined}
                flexShrink={column.width === 'auto' ? 1 : 0}
                fontSize="9px"
                color="textFaint"
                lineHeight="13px"
                whiteSpace="nowrap"
              >
                {column.label}
              </Text>
            ),
          )}
        </Flex>
        {summary ? (
          <>
            <Box flexShrink={0}>
              {displaySteps.length === 0 ? (
                <Flex align="center" justify="center" height="84px" px="18px">
                  <Text fontSize="11px" color="textFaint">
                    当前环节暂无可执行步骤
                  </Text>
                </Flex>
              ) : null}
              {rows}
            </Box>
            <Box flex="1" />
            <Box flexShrink={0} px="18px" py="12px">
              <Box
                bg="panelHi"
                borderWidth="1px"
                borderColor="lineSoft"
                borderRadius="2px"
                height="118px"
                px="12px"
                pt="8px"
                overflowY="auto"
              >
                <Flex align="center" justify="space-between" height="14px">
                  <Text fontSize="10px" color="textSub" lineHeight="14px">
                    {summary.title}
                  </Text>
                  <Text fontSize="9px" color="textFaint" lineHeight="13px">
                    {summary.meta}
                  </Text>
                </Flex>
                {summary.rows.map((row) => (
                  <Flex
                    key={row.id}
                    align="center"
                    gap="10px"
                    height="22px"
                    minW="0"
                  >
                    <MonoText
                      width="20px"
                      flexShrink={0}
                      fontSize="9px"
                      color="textFaint"
                      lineHeight="12px"
                    >
                      {row.index}
                    </MonoText>
                    <Text
                      flex="1"
                      minW="0"
                      fontSize="10px"
                      color="textMain"
                      lineHeight="14px"
                      truncate
                    >
                      {row.name}
                    </Text>
                    <MonoText
                      width="74px"
                      flexShrink={0}
                      fontSize="9.5px"
                      color="textSub"
                      lineHeight="13px"
                    >
                      {row.steps}
                    </MonoText>
                    <MonoText
                      width="46px"
                      flexShrink={0}
                      fontSize="9.5px"
                      color="textSub"
                      lineHeight="13px"
                    >
                      {row.duration}
                    </MonoText>
                    <Flex width="46px" flexShrink={0} align="center">
                      {row.done ? (
                        <Check size={11} color="var(--chakra-colors-jade)" />
                      ) : (
                        <Text fontSize="9px" color="textFaint">
                          待执行
                        </Text>
                      )}
                    </Flex>
                  </Flex>
                ))}
              </Box>
            </Box>
            <Box flex="1" />
          </>
        ) : (
          <Box flex="1" minH="0" overflowY="auto">
            {displaySteps.length === 0 ? (
              <Flex align="center" justify="center" height="100%" px="18px">
                <Text fontSize="11px" color="textFaint">
                  当前环节暂无可执行步骤
                </Text>
              </Flex>
            ) : null}
            {rows}
          </Box>
        )}
        <Flex
          align="center"
          height="34px"
          px="18px"
          borderTopWidth="1px"
          borderColor="lineSoft"
          gap="8px"
          flexShrink={0}
        >
          <Lock size={10} color="var(--chakra-colors-text-faint)" />
          <Text fontSize="9.5px" color="textFaint" lineHeight="14px" truncate>
            {panel.footnote}
          </Text>
          <Box flex="1" />
          <Text
            fontSize="9.5px"
            color="gold"
            lineHeight="14px"
            whiteSpace="nowrap"
            cursor="pointer"
            onClick={onOpenPlan}
          >
            前往方案设置 →
          </Text>
        </Flex>
      </Flex>
    </Panel>
  );
}

function HudPanel({
  settled = false,
  view,
}: {
  settled?: boolean;
  view?: RuntimeWorkbenchView;
}) {
  const { data: queriedHud } = useQuery({
    ...hudQuery,
    enabled: !view,
  });
  const hud = view ? view.hud : queriedHud;
  const rows = hud?.rows ?? [];
  const hpPercent = view ? view.hud.hpPercent : 100;
  const mpPercent = view ? view.hud.mpPercent : 100;
  const level = rows.find((row) => row.label === '等级');
  const revive = rows.find((row) => row.label === '复活状态');
  const reviveColor = revive?.value === '可用' ? 'jade' : 'textMain';
  return (
    <Panel height="180px" flexShrink={0} overflow="hidden">
      <Flex direction="column" height="full">
        <Flex
          align="center"
          gap="10px"
          height="39px"
          px="16px"
          borderBottomWidth="1px"
          borderColor="lineSoft"
          flexShrink={0}
        >
          <GoldRule height="12px" />
          <Text
            fontSize="12px"
            color="textMain"
            lineHeight="17px"
            whiteSpace="nowrap"
          >
            角色状态
          </Text>
          <Box flex="1" />
          <MonoText fontSize="9px" color="textFaint">
            {settled ? 'HUD · SETTLED' : 'HUD · READ'}
          </MonoText>
        </Flex>
        <Flex
          direction="column"
          gap="9px"
          px="14px"
          py="10px"
          flex="1"
          minH="0"
        >
          {[
            ['HP', rows[0]?.value ?? '—', 'red', hpPercent],
            ['MP', rows[1]?.value ?? '—', 'jade', mpPercent],
          ].map(([label, value, tone, percent]) => (
            <Box key={label}>
              <Flex align="center" height="13px">
                <MonoText fontSize="9px" color="textFaint" lineHeight="12px">
                  {label}
                </MonoText>
                <Box flex="1" />
                <MonoText fontSize="9.5px" color="textSub" lineHeight="13px">
                  {value}
                </MonoText>
              </Flex>
              <Box mt="4px">
                <ProgressBar
                  value={Number(percent)}
                  tone={tone as 'red' | 'jade'}
                  height="3px"
                />
              </Box>
            </Box>
          ))}
          <Flex gap="8px" height="32px">
            <Box flex="1" minW="0">
              <Text fontSize="9.5px" color="textFaint" lineHeight="14px">
                等级
              </Text>
              <MonoText
                display="block"
                fontSize="11px"
                color="textMain"
                lineHeight="15px"
                mt="2px"
              >
                {level?.value ?? '—'}
              </MonoText>
            </Box>
            <Box flex="1" minW="0">
              <Text fontSize="9.5px" color="textFaint" lineHeight="14px">
                复活状态
              </Text>
              <Text
                fontSize="11px"
                color={reviveColor}
                lineHeight="15px"
                mt="2px"
              >
                {revive?.value ?? '—'}
              </Text>
            </Box>
          </Flex>
          <Flex
            align="center"
            height="22px"
            borderTopWidth="1px"
            borderColor="lineSoft"
          >
            <Text fontSize="9.5px" color="textFaint" lineHeight="14px">
              当前地图
            </Text>
            <Box flex="1" />
            <Text
              fontSize="10px"
              color="textSub"
              lineHeight="14px"
              whiteSpace="nowrap"
              truncate
            >
              {view ? view.hud.map : (hud?.map ?? '—')}
            </Text>
          </Flex>
        </Flex>
      </Flex>
    </Panel>
  );
}

function EventPanel({
  settled = false,
  view,
}: {
  settled?: boolean;
  view?: RuntimeWorkbenchView;
}) {
  const { pushToast } = useToast();
  const { data: queriedEvents = [] } = useQuery({
    ...eventsQuery,
    enabled: !view,
  });
  const eventRows = view ? view.events : queriedEvents;
  const metaLabel = `${eventRows.length} 条 · ${settled ? '已结束' : '自动滚动'}`;
  const recentFrom = Math.max(0, eventRows.length - 6);
  const copyAll = () => {
    const text = eventRows
      .map((event) => `${event.time} ${event.text}`)
      .join('\n');
    const clipboard = navigator.clipboard;
    if (!clipboard?.writeText) {
      pushToast('复制失败：剪贴板不可用', { tone: 'red' });
      return;
    }
    void clipboard
      .writeText(text)
      .then(() =>
        pushToast('已复制全部事件', {
          tone: 'blue',
          description: `${eventRows.length} 条事件已写入剪贴板`,
        }),
      )
      .catch(() => pushToast('复制失败', { tone: 'red' }));
  };
  return (
    <Panel
      id="runtime-event-panel"
      height="314px"
      flexShrink={0}
      overflow="hidden"
      display="flex"
      flexDirection="column"
    >
      <Flex
        align="center"
        gap="8px"
        height="41px"
        px="14px"
        borderBottomWidth="1px"
        borderColor="lineSoft"
        flexShrink={0}
      >
        <Text
          fontSize="11.5px"
          color="textMain"
          lineHeight="17px"
          whiteSpace="nowrap"
        >
          事件流
        </Text>
        <Box flex="1" />
        <Text
          fontSize="8.5px"
          color="textFaint"
          lineHeight="12px"
          whiteSpace="nowrap"
        >
          {metaLabel}
        </Text>
        <chakra.button
          type="button"
          aria-label="复制全部"
          title="复制全部事件"
          display="inline-flex"
          alignItems="center"
          gap="5px"
          height="21px"
          px="8px"
          bg="transparent"
          borderWidth="1px"
          borderColor="line"
          borderRadius="2px"
          cursor="pointer"
          _hover={{ borderColor: 'goldDim', color: 'textMain' }}
          onClick={copyAll}
        >
          <CopyIcon size={10} color="var(--chakra-colors-text-sub)" />
          <Text
            fontSize="9px"
            color="textSub"
            lineHeight="13px"
            whiteSpace="nowrap"
          >
            复制全部
          </Text>
        </chakra.button>
      </Flex>
      <Flex
        direction="column"
        flex="1"
        minH="0"
        bg="ink"
        px="14px"
        pt="10px"
        pb="14px"
        overflowY="auto"
      >
        {eventRows.length === 0 ? (
          <Text fontSize="9.5px" color="textFaint">
            暂无运行时事件
          </Text>
        ) : (
          <Flex direction="column" gap="6px" mt="auto" flexShrink={0}>
            {eventRows.map((event, index) => (
              <Flex
                key={`${event.time}-${index}-${event.text}`}
                align="flex-start"
                gap="8px"
                minH="13px"
              >
                <MonoText
                  width="44px"
                  flexShrink={0}
                  fontSize="8.5px"
                  color="textFaint"
                  lineHeight="13px"
                >
                  {event.time}
                </MonoText>
                <Text
                  flex="1"
                  minW="0"
                  fontSize="9.5px"
                  color={index >= recentFrom ? 'textSub' : 'textFaint'}
                  lineHeight="13px"
                  wordBreak="break-word"
                >
                  {event.text}
                </Text>
              </Flex>
            ))}
          </Flex>
        )}
      </Flex>
    </Panel>
  );
}

function RoundBanner({
  mode,
  settled = false,
  view,
  frozen = false,
  onNextPlan,
  onFreeze,
  onResume,
  onViewLogs,
}: {
  mode?: WorkbenchMode;
  settled?: boolean;
  view?: RuntimeWorkbenchView;
  frozen?: boolean;
  onNextPlan?: () => void;
  onFreeze?: () => void;
  onResume?: () => void;
  onViewLogs?: () => void;
}) {
  const hint = mode ? modeHint[mode].next : undefined;
  return (
    <Flex
      align="center"
      height={{ base: 'auto', lg: '49px' }}
      px="18px"
      py="11px"
      gap="12px"
      bg="goldWash"
      borderWidth="1px"
      borderColor="goldDim"
      flexShrink={0}
      flexWrap={{ base: 'wrap', lg: 'nowrap' }}
    >
      <Text
        fontSize="11.5px"
        color="gold"
        whiteSpace={{ base: 'normal', lg: 'nowrap' }}
      >
        {settled
          ? '第 03 轮完成 · 路线 01 白天刷图 · 00:42 后切到路线 02 回城补给'
          : view
            ? view.status.roundText
            : '第 06 轮 · 路线 01 白天刷图 · 环节 02/04 · 步骤 06/12 · 预计剩余 6 分'}
      </Text>
      {hint ? (
        <Text fontSize="9px" color="goldDim" whiteSpace="nowrap">
          {hint}
        </Text>
      ) : null}
      <Box flex="1" />
      <chakra.button
        type="button"
        aria-label="下一方案"
        display="inline-flex"
        alignItems="center"
        justifyContent="center"
        height="27px"
        px="11px"
        borderWidth="1px"
        borderColor="goldDim"
        borderRadius="1px"
        fontSize="11.5px"
        color="gold"
        cursor="pointer"
        _hover={{ bg: 'goldWash' }}
        onClick={onNextPlan}
      >
        下一方案 ›
      </chakra.button>
      <chakra.button
        type="button"
        display="inline-flex"
        alignItems="center"
        justifyContent="center"
        height="25px"
        px="11px"
        borderWidth="1px"
        borderColor="goldDim"
        borderRadius="1px"
        fontSize="10.5px"
        color="gold"
        cursor="pointer"
        _hover={{ bg: 'goldWash' }}
        onClick={frozen ? onResume : onFreeze}
      >
        {frozen ? '继续运行' : '暂停本轮'}
      </chakra.button>
      <chakra.button
        type="button"
        display="inline-flex"
        alignItems="center"
        justifyContent="center"
        height="25px"
        px="11px"
        borderWidth="1px"
        borderColor="goldDim"
        borderRadius="1px"
        fontSize="10.5px"
        color="gold"
        cursor="pointer"
        _hover={{ bg: 'goldWash' }}
        onClick={onViewLogs}
      >
        查看日志
      </chakra.button>
    </Flex>
  );
}

function LiveWorkbench({
  serviceRunning,
  mode,
  onToggleService,
}: {
  serviceRunning: boolean;
  mode: WorkbenchMode;
  onToggleService?: () => void;
}) {
  const { data: instanceRows = [] } = useQuery(instancesQuery);
  const [selectedId, setSelectedId] = useState(instanceRows[0]?.id ?? '01');
  const selected =
    instanceRows.find((instance) => instance.id === selectedId) ??
    instanceRows[0];
  if (!selected) return null;
  return (
    <Flex flex="1" minW="0" minH="100%" height="100%" direction="row">
      <InstanceSidebar
        selectedId={selectedId}
        onSelect={setSelectedId}
        items={instanceRows}
        footer="INSTANCES RUNNING · 21:04:33 心跳 1.2s"
      />
      <Flex
        direction="column"
        flex="1"
        minW="0"
        minH="0"
        overflowY={{ base: 'auto', lg: 'visible' }}
        p={{ base: '12px', lg: '30px 40px' }}
        gap={{ base: '10px', lg: '20px' }}
      >
        <PageHeader
          path={`工作台 · 实例 ${selected.id} / RUNTIME LIVE`}
          title={`${selected.name} · ${selected.account}`}
          note="第 01 号窗口"
          subtitle="5 个实例 · 方案 01 · 3 条路线 · 3 运行中 · 1 待运行 · 1 异常 · 心跳 1.2 s"
          actions={
            <>
              <KButton size="lg">编辑绑定</KButton>
              <KButton
                size="lg"
                variant={serviceRunning ? 'secondary' : 'primary'}
                borderColor={serviceRunning ? 'red' : undefined}
                color={serviceRunning ? 'red' : undefined}
                _hover={
                  serviceRunning
                    ? { borderColor: 'red', color: 'red', bg: 'redWash' }
                    : undefined
                }
                onClick={onToggleService}
              >
                {serviceRunning ? <Pause size={12} /> : <Play size={12} />}
                {serviceRunning ? '暂停全部' : '继续全部'}
              </KButton>
            </>
          }
        />
        <Flex direction="column" gap="16px" flex="1" minH="0">
          <StatusPanel mode={mode} />
          <Flex
            direction={{ base: 'column', lg: 'row' }}
            gap="16px"
            height={{ base: 'auto', lg: '510px' }}
            flexShrink={0}
            minW="0"
          >
            <StepTable mode={mode} />
            <Flex
              direction="column"
              gap="16px"
              width={{ base: '100%', lg: '344px' }}
              flexShrink={0}
              minW="0"
            >
              <HudPanel />
              <EventPanel />
            </Flex>
          </Flex>
          <RoundBanner mode={mode} />
        </Flex>
      </Flex>
    </Flex>
  );
}

function UnboundWorkbench() {
  return (
    <Flex flex="1" minW="0" minH="100%" height="100%" direction="row">
      <InstanceSidebar
        empty
        items={[]}
        countLabel="0 个实例"
        footer="INSTANCES 待接管 · 未开始扫描"
      />
      <Flex
        direction="column"
        flex="1"
        minW="0"
        minH="0"
        overflowY={{ base: 'auto', lg: 'visible' }}
        p={{ base: '12px', lg: '30px 40px' }}
        gap={{ base: '10px', lg: '20px' }}
      >
        <Text
          as="h1"
          position="absolute"
          width="1px"
          height="1px"
          overflow="hidden"
          clipPath="inset(50%)"
        >
          还没有实例
        </Text>
        <Flex
          minH={{ base: '76px', lg: '92px' }}
          justify="space-between"
          align="flex-end"
          flexShrink={0}
          flexWrap={{ base: 'wrap', lg: 'nowrap' }}
          gap="12px"
        >
          <Box>
            <Eyebrow>工作台 / 首页 · OVERVIEW</Eyebrow>
            <Flex align="flex-end" gap="12px" mt="9px">
              <Text
                fontFamily="heading"
                fontSize="30px"
                fontWeight="600"
                color="textMain"
                lineHeight="43px"
              >
                还没有分配方案
              </Text>
            </Flex>
            <Text fontSize="12px" color="textSub" mt="9px">
              先新建方案并配置匹配规则 · 命中后自动接管窗口 ·
              匹配不到时可手动绑定
            </Text>
          </Box>
          <Flex gap="9px" pb="3px" flexWrap="wrap">
            <KButton size="lg">重新扫描</KButton>
            <KButton size="lg" disabled>
              开始运行
            </KButton>
          </Flex>
        </Flex>

        <Panel
          height={{ base: 'auto', lg: '616px' }}
          minH={{ base: '0', lg: undefined }}
          flexShrink={0}
          display="flex"
          flexDirection="column"
          alignItems="center"
          p={{ base: '16px', lg: '0' }}
          textAlign="center"
        >
          <Box flex="1" />
          <Flex
            boxSize={{ base: '44px', lg: '72px' }}
            borderWidth="1px"
            borderColor="goldDim"
            align="center"
            justify="center"
          >
            <Text
              fontFamily="heading"
              fontSize="32px"
              fontWeight="600"
              color="goldDim"
            >
              未
            </Text>
          </Flex>
          <Text
            mt={{ base: '8px', lg: '18px' }}
            fontFamily="mono"
            fontSize="9.5px"
            color="gold"
            letterSpacing="1px"
          >
            NO PLAN · INSTANCES 0 / 5
          </Text>
          <Text
            mt={{ base: '8px', lg: '18px' }}
            fontFamily="heading"
            fontSize={{ base: '20px', lg: '26px' }}
            fontWeight="600"
            color="textMain"
            lineHeight="37px"
          >
            还没有分配方案或者匹配不到窗口
          </Text>
          <Text
            mt={{ base: '8px', lg: '18px' }}
            width={{ base: '100%', lg: '420px' }}
            fontSize="12.5px"
            color="textSub"
            textAlign="center"
            lineHeight="1.7"
          >
            先新建方案并配置匹配规则，再启动游戏；命中的窗口会自动接管并分配到方案。
          </Text>
          <Flex
            gap="10px"
            mt={{ base: '8px', lg: '18px' }}
            flexWrap="wrap"
            justify="center"
          >
            {[
              ['01', '新建方案', '配置路线与规则'],
              ['02', '启动游戏客户端', 'game.exe 运行中'],
              ['03', '命中规则并接管', '自动分配方案'],
            ].map(([index, title, desc]) => (
              <Flex
                key={index}
                direction="column"
                gap={{ base: '2px', lg: '6px' }}
                width="196px"
                height={{ base: '60px', lg: '79px' }}
                bg="ink"
                borderWidth="1px"
                borderColor="lineSoft"
                px="14px"
                py={{ base: '6px', lg: '12px' }}
              >
                <MonoText fontSize="9px" color="goldDim">
                  {index}
                </MonoText>
                <Text fontSize="11.5px" color="textMain">
                  {title}
                </Text>
                <Text fontSize="9.5px" color="textFaint">
                  {desc}
                </Text>
              </Flex>
            ))}
          </Flex>
          <KButton
            variant="primary"
            size="xl"
            mt={{ base: '8px', lg: '18px' }}
            px="18px"
          >
            新建方案
          </KButton>
          <Flex align="center" gap="8px" mt={{ base: '8px', lg: '12px' }}>
            <Dot tone="amber" />
            <Text fontSize="9.5px" color="textFaint">
              AUTO-BIND 待启用 · 新建方案并配置规则后开始每 60 秒扫描
            </Text>
          </Flex>
          <Box flex="1" />
        </Panel>

        <Flex
          gap="16px"
          height={{ base: 'auto', lg: '78px' }}
          flexShrink={0}
          flexWrap={{ base: 'wrap', lg: 'nowrap' }}
        >
          {[
            ['授权额度', 'QUOTA', '0 / 5 实例', 'PRO · 365 天'],
            ['环境状态', 'ENV', '已内置 · 免安装', '运行库与识别模型随包加载'],
          ].map(([title, en, value, note]) => (
            <Panel key={title} flex="1" px="16px" py="12px">
              <Flex justify="space-between" align="center">
                <Text fontSize="10px" color="textFaint">
                  {title}
                </Text>
                <MonoText fontSize="8.5px" color="goldDim">
                  {en}
                </MonoText>
              </Flex>
              <Text fontSize="12px" color="textMain" mt="5px">
                {value}
              </Text>
              <Text fontSize="9px" color="textFaint" mt="3px">
                {note}
              </Text>
            </Panel>
          ))}
        </Flex>
      </Flex>
    </Flex>
  );
}

function SettledWorkbench() {
  const { data: instanceRows = [] } = useQuery(instancesQuery);
  const { data: routeRows = [] } = useQuery(routesQuery);
  const [selectedId, setSelectedId] = useState(instanceRows[0]?.id ?? '01');
  const settledInstances = instanceRows.map((instance, index) => ({
    ...instance,
    status: index === 4 ? 'abnormal' : 'waiting',
    stage:
      index === 0
        ? 'STEP 20 / 20'
        : index === 1
          ? 'STEP 20 / 20'
          : index === 2
            ? 'STEP 20 / 20'
            : index === 3
              ? 'STEP 20 / 20'
              : 'STEP 05 / 20',
  })) as InstanceSummary[];
  const selected =
    settledInstances.find((instance) => instance.id === selectedId) ??
    settledInstances[0];
  return (
    <Flex flex="1" minW="0" minH="100%" height="100%" direction="row">
      <InstanceSidebar
        selectedId={selectedId}
        onSelect={setSelectedId}
        items={settledInstances}
        footer="INSTANCES RUNNING · 21:04:33 心跳 1.2s"
      />
      <Flex
        direction="column"
        flex="1"
        minW="0"
        minH="0"
        overflowY={{ base: 'auto', lg: 'visible' }}
        p={{ base: '12px', lg: '30px 40px' }}
        gap={{ base: '10px', lg: '20px' }}
      >
        <PageHeader
          path={`工作台 · 实例 ${selected.id} / ROUND SETTLED`}
          title={`${selected.name} · ${selected.account}`}
          note="第 01 号窗口"
          subtitle="第 03 轮（路线 01 白天刷图）已完成 · 00:42 后进入路线 02 回城补给"
          actions={
            <>
              <KButton size="lg">导出战报</KButton>
              <KButton size="lg" variant="primary">
                重跑本轮
              </KButton>
            </>
          }
        />
        <Flex align="center" gap="8px" mt="-10px">
          <Text fontSize="11.5px" color="textFaint">
            20 / 20 步 · 用时 12:06 · 本轮结算已写入
          </Text>
        </Flex>
        <Flex direction="column" gap="16px" flex="1" minH="0">
          <Panel height="119px" flexShrink={0} px="20px" py="16px">
            <Flex align="center" height="35px" gap="22px">
              {[
                ['当前环节', 'F4 · 收尾结算', 'gold'],
                ['当前路线', '01 · 白天刷图', 'jade'],
                ['步骤', '20 / 20', 'main'],
                ['线内进度', '04 / 04 · 100%', 'main'],
                ['已用', '12:06', 'main'],
                ['预计剩余', '—', 'main'],
                ['心跳', '已结束', 'faint'],
                ['轮转', '03 / 03', 'main'],
              ].map(([label, value, tone]) => (
                <Box key={label}>
                  <Text fontSize="10px" color="textFaint" lineHeight="14px">
                    {label}
                  </Text>
                  <Text
                    fontSize="11.5px"
                    lineHeight="17px"
                    fontFamily={
                      ['步骤', '线内进度', '已用', '心跳', '轮转'].includes(
                        label,
                      )
                        ? 'mono'
                        : 'body'
                    }
                    color={
                      tone === 'gold'
                        ? 'gold'
                        : tone === 'jade'
                          ? 'jade'
                          : tone === 'faint'
                            ? 'textFaint'
                            : 'textMain'
                    }
                  >
                    {value}
                  </Text>
                </Box>
              ))}
              <Box flex="1" />
              <Tag tone="jade">SETTLED</Tag>
            </Flex>
            <Box mt="12px">
              <ProgressBar value={100} height="4px" tone="jade" />
            </Box>
            <Flex align="center" gap="8px" mt="12px" height="24px">
              <Text fontSize="9px" color="goldDim">
                轮转概览
              </Text>
              {routeRows.map((route, index) => (
                <Fragment key={route.id}>
                  <Flex
                    align="center"
                    gap="7px"
                    height="24px"
                    px="10px"
                    bg={index === 0 ? 'goldWash' : 'transparent'}
                    borderWidth="1px"
                    borderColor={index === 0 ? 'goldDim' : 'lineSoft'}
                    borderRadius="2px"
                  >
                    <MonoText
                      fontSize="9px"
                      color={index === 0 ? 'gold' : 'textFaint'}
                    >
                      {route.id}
                    </MonoText>
                    <Text
                      fontSize="11px"
                      color={index === 0 ? 'textMain' : 'textSub'}
                    >
                      {route.name}
                    </Text>
                    <MonoText
                      fontSize="9px"
                      color={index === 0 ? 'gold' : 'textFaint'}
                    >
                      {index === 0 ? '4 / 4' : route.progress}
                    </MonoText>
                  </Flex>
                  {index < routeRows.length - 1 ? (
                    <Text fontSize="10px" color="line" fontFamily="mono">
                      →
                    </Text>
                  ) : null}
                </Fragment>
              ))}
              <Box flex="1" />
              <Text fontSize="9px" color="textFaint">
                路线间 顺序 · 无限循环 · 线内固定顺序
              </Text>
            </Flex>
          </Panel>
          <Flex
            direction={{ base: 'column', lg: 'row' }}
            gap="16px"
            height={{ base: 'auto', lg: '510px' }}
            flexShrink={0}
            minW="0"
          >
            <StepTable settled mode="settled" />
            <Flex
              direction="column"
              gap="16px"
              width={{ base: '100%', lg: '344px' }}
              flexShrink={0}
              minW="0"
            >
              <HudPanel settled />
              <EventPanel settled />
            </Flex>
          </Flex>
          <RoundBanner settled />
        </Flex>
      </Flex>
    </Flex>
  );
}

function RuntimeLiveWorkbench({ data }: { data: RuntimeWorkbenchData }) {
  const view = buildRuntimeWorkbenchView(data);
  const { pushToast } = useToast();
  const navigate = useNavigate();
  const selected =
    view.instances.find((instance) => instance.id === data.selectedId) ??
    view.instances[0];
  if (!selected) return null;
  const meta = view.runtimeMeta[selected.id];
  const planId = meta?.planId ?? data.plans[0]?.id ?? '01';
  const selectedRuntime = data.status.instances.find(
    (instance) => instance.id === selected.id,
  );
  const frozen = selectedRuntime?.frozen ?? false;

  const applyCommandStatus = (
    result: RuntimeStatus | null,
    failure: string,
  ): RuntimeStatus | null => {
    if (!result) {
      pushToast(failure, { tone: 'red' });
      return null;
    }
    data.applyStatus?.(result);
    return result;
  };

  const runInstanceCommand = (
    command: Promise<RuntimeStatus | null>,
    success: string,
    failure: string,
    tone: 'jade' | 'amber' = 'jade',
  ) => {
    void (async () => {
      const result = applyCommandStatus(await command, failure);
      if (!result) return;
      pushToast(success, { tone });
    })();
  };

  const toggleService = () => {
    const next = !view.serviceRunning;
    void (async () => {
      const result = applyCommandStatus(
        await runtimeSetMasterSwitch(next),
        next ? '继续全部失败：运行时未响应' : '暂停全部失败：运行时未响应',
      );
      if (!result) return;
      if (next) {
        pushToast('已继续全部自动化', {
          tone: 'jade',
          description: '实例按检查点恢复执行',
        });
      } else {
        pushToast('已暂停全部自动化', {
          tone: 'amber',
          description: `恢复前请确认桌面安全；急停热键 ${EMERGENCY_HOTKEY_LABEL}`,
        });
      }
    })();
  };

  const handleInstanceAction = (
    action: InstanceAction,
    instance: InstanceSummary,
  ) => {
    if (action === 'details') {
      data.selectInstance(instance.id);
      pushToast(`已定位实例 ${instance.id}`, {
        tone: 'blue',
        description: `${instance.name} · ${instance.route}`,
      });
      return;
    }
    if (action === 'exclude') {
      const itemMeta = view.runtimeMeta[instance.id];
      if (!itemMeta) {
        pushToast('加入排除名单失败：缺少窗口指纹', { tone: 'red' });
        return;
      }
      void (async () => {
        try {
          const plan = await planApi.loadPlan(itemMeta.planId);
          if (!plan) {
            pushToast('加入排除名单失败：方案不存在', { tone: 'red' });
            return;
          }
          const excluded = plan.windowBinding.excludedWindowFingerprints ?? [];
          if (excluded.includes(itemMeta.fingerprint)) {
            pushToast('该窗口已在排除名单中', { tone: 'blue' });
            return;
          }
          await planApi.saveWindowBinding(plan.id, {
            ...plan.windowBinding,
            excludedWindowFingerprints: [...excluded, itemMeta.fingerprint],
          });
          pushToast('已加入排除名单', {
            tone: 'jade',
            description: `${instance.name} · ${itemMeta.fingerprint.slice(0, 8)}`,
          });
          data.refresh?.();
        } catch {
          pushToast('加入排除名单失败', { tone: 'red' });
        }
      })();
      return;
    }
    if (action === 'start') {
      runInstanceCommand(
        runtimeStartInstance(instance.id),
        `已启动实例 ${instance.id} 运行`,
        '启动实例失败：运行时未响应',
      );
    } else if (action === 'pause') {
      runInstanceCommand(
        runtimeFreezeInstance(instance.id),
        `已暂停实例 ${instance.id}`,
        '暂停实例失败：运行时未响应',
        'amber',
      );
    } else if (action === 'stop') {
      runInstanceCommand(
        runtimeStopInstance(instance.id),
        `已停止实例 ${instance.id}`,
        '停止实例失败：运行时未响应',
        'amber',
      );
    }
  };

  const handleFreeze = () => {
    if (frozen) {
      runInstanceCommand(
        runtimeStartInstance(selected.id),
        `已继续实例 ${selected.id} 运行`,
        '继续运行失败：运行时未响应',
      );
      return;
    }
    runInstanceCommand(
      runtimeFreezeInstance(selected.id),
      `已暂停实例 ${selected.id} 本轮执行`,
      '暂停本轮失败：运行时未响应',
      'amber',
    );
  };

  const handleNextPlan = () => {
    pushToast('路线切换由运行时轮转策略自动执行', {
      tone: 'blue',
      description: view.status.rotationLabel,
    });
  };

  const handleViewLogs = () => {
    const latest = view.events[view.events.length - 1];
    pushToast(`事件流 · ${view.events.length} 条`, {
      tone: 'blue',
      description: latest ? `${latest.time} ${latest.text}` : '暂无运行时事件',
    });
    document
      .getElementById('runtime-event-panel')
      ?.scrollIntoView({ block: 'nearest' });
  };

  const openPlan = () => navigate({ to: `/plans/${planId}/binding` });

  return (
    <Flex flex="1" minW="0" minH="100%" height="100%" direction="row">
      <InstanceSidebar
        selectedId={selected.id}
        onSelect={data.selectInstance}
        items={view.instances}
        countLabel={`${view.instances.length} 个实例`}
        footer={view.status.sidebarFooter}
        onInstanceAction={handleInstanceAction}
      />
      <Flex
        direction="column"
        flex="1"
        minW="0"
        minH="0"
        overflowY={{ base: 'auto', lg: 'visible' }}
        p={{ base: '12px', lg: '30px 40px' }}
        gap={{ base: '10px', lg: '20px' }}
      >
        <PageHeader
          path={`工作台 · 实例 ${selected.id} / RUNTIME ${view.status.liveLabel}`}
          title={`${selected.name} · ${selected.account}`}
          note={`窗口 ${selected.server}`}
          subtitle={`${view.status.subtitle} · 急停 ${EMERGENCY_HOTKEY_LABEL}`}
          actions={
            <>
              <KButton size="lg" onClick={openPlan}>
                编辑绑定
              </KButton>
              <KButton
                size="lg"
                variant={view.serviceRunning ? 'secondary' : 'primary'}
                borderColor={view.serviceRunning ? 'red' : undefined}
                color={view.serviceRunning ? 'red' : undefined}
                _hover={
                  view.serviceRunning
                    ? { borderColor: 'red', color: 'red', bg: 'redWash' }
                    : undefined
                }
                onClick={toggleService}
              >
                {view.serviceRunning ? <Pause size={12} /> : <Play size={12} />}
                {view.serviceRunning ? '暂停全部' : '继续全部'}
              </KButton>
            </>
          }
        />
        <Flex direction="column" gap="16px" flex="1" minH="0">
          <StatusPanel mode="live" view={view} />
          <Flex
            direction={{ base: 'column', lg: 'row' }}
            gap="16px"
            height={{ base: 'auto', lg: '510px' }}
            flexShrink={0}
            minW="0"
          >
            <StepTable view={view} onOpenPlan={openPlan} />
            <Flex
              direction="column"
              gap="16px"
              width={{ base: '100%', lg: '344px' }}
              flexShrink={0}
              minW="0"
            >
              <HudPanel view={view} />
              <EventPanel view={view} />
            </Flex>
          </Flex>
          <RoundBanner
            view={view}
            frozen={frozen}
            onNextPlan={handleNextPlan}
            onFreeze={handleFreeze}
            onResume={handleFreeze}
            onViewLogs={handleViewLogs}
          />
        </Flex>
      </Flex>
    </Flex>
  );
}

function RuntimeUnboundWorkbench({ data }: { data: RuntimeWorkbenchData }) {
  const { pushToast } = useToast();
  const navigate = useNavigate();
  const serviceRunning = data.serviceRunning;

  const handleRescan = () => {
    if (!serviceRunning) {
      pushToast('服务未运行，先开启自动接管', {
        tone: 'amber',
        description: `点击「开始运行」启用窗口扫描；急停热键 ${EMERGENCY_HOTKEY_LABEL}`,
      });
      return;
    }
    void (async () => {
      const result = await runtimeRescan();
      if (!result) {
        pushToast('重新扫描失败：运行时未响应', { tone: 'red' });
        return;
      }
      data.applyStatus?.(result);
      data.refresh?.();
      pushToast('已重新扫描窗口', {
        tone: 'jade',
        description: `${result.instances.length} 个实例 · ${data.plans.length} 个方案`,
      });
    })();
  };

  const handleStart = () => {
    void (async () => {
      const result = await runtimeSetMasterSwitch(true);
      if (!result) {
        pushToast('开启自动接管失败：运行时未响应', { tone: 'red' });
        return;
      }
      data.applyStatus?.(result);
      data.refresh?.();
      pushToast('已开启自动接管与窗口扫描', {
        tone: 'jade',
        description: '命中窗口后自动分配方案',
      });
    })();
  };

  const openPlan = () =>
    navigate({ to: `/plans/${data.plans[0]?.id ?? '01'}/binding` });

  return (
    <Flex flex="1" minW="0" minH="100%" height="100%" direction="row">
      <InstanceSidebar
        empty
        items={[]}
        countLabel="0 个实例"
        footer={`INSTANCES ${data.status.state.toUpperCase()} · ${
          data.status.masterSwitch ? '自动扫描已开启' : '未开启扫描'
        }`}
      />
      <Flex
        direction="column"
        flex="1"
        minW="0"
        minH="0"
        overflowY={{ base: 'auto', lg: 'visible' }}
        p={{ base: '12px', lg: '30px 40px' }}
        gap={{ base: '10px', lg: '20px' }}
      >
        <Text
          as="h1"
          position="absolute"
          width="1px"
          height="1px"
          overflow="hidden"
          clipPath="inset(50%)"
        >
          还没有实例
        </Text>
        <Flex
          minH={{ base: '76px', lg: '92px' }}
          justify="space-between"
          align="flex-end"
          flexShrink={0}
          flexWrap={{ base: 'wrap', lg: 'nowrap' }}
          gap="12px"
        >
          <Box>
            <Eyebrow>工作台 / 首页 · OVERVIEW</Eyebrow>
            <Flex align="flex-end" gap="12px" mt="9px">
              <Text
                fontFamily="heading"
                fontSize="30px"
                fontWeight="600"
                color="textMain"
                lineHeight="43px"
              >
                还没有分配方案
              </Text>
            </Flex>
            <Text fontSize="12px" color="textSub" mt="9px">
              {data.plans.length} 个方案已加载 ·{' '}
              {serviceRunning
                ? '自动扫描中 · 命中后自动接管窗口'
                : '服务未运行 · 开启自动接管后开始扫描'}{' '}
              · 急停 {EMERGENCY_HOTKEY_LABEL}
            </Text>
          </Box>
          <Flex gap="9px" pb="3px" flexWrap="wrap">
            <KButton size="lg" onClick={handleRescan}>
              重新扫描
            </KButton>
            <KButton
              size="lg"
              variant={serviceRunning ? 'secondary' : 'primary'}
              disabled={serviceRunning}
              onClick={handleStart}
            >
              开始运行
            </KButton>
          </Flex>
        </Flex>

        <Panel
          height={{ base: 'auto', lg: '616px' }}
          minH={{ base: '0', lg: undefined }}
          flexShrink={0}
          display="flex"
          flexDirection="column"
          alignItems="center"
          p={{ base: '16px', lg: '0' }}
          textAlign="center"
        >
          <Box flex="1" />
          <Flex
            boxSize={{ base: '44px', lg: '72px' }}
            borderWidth="1px"
            borderColor="goldDim"
            align="center"
            justify="center"
          >
            <Text
              fontFamily="heading"
              fontSize="32px"
              fontWeight="600"
              color="goldDim"
            >
              未
            </Text>
          </Flex>
          <Text
            mt={{ base: '8px', lg: '18px' }}
            fontFamily="mono"
            fontSize="9.5px"
            color="gold"
            letterSpacing="1px"
          >
            NO INSTANCE · {data.status.state.toUpperCase()}
          </Text>
          <Text
            mt={{ base: '8px', lg: '18px' }}
            fontFamily="heading"
            fontSize={{ base: '20px', lg: '26px' }}
            fontWeight="600"
            color="textMain"
            lineHeight="37px"
          >
            还没有分配方案或者匹配不到窗口
          </Text>
          <Text
            mt={{ base: '8px', lg: '18px' }}
            width={{ base: '100%', lg: '420px' }}
            fontSize="12.5px"
            color="textSub"
            textAlign="center"
            lineHeight="1.7"
          >
            已加载 {data.plans.length}{' '}
            个方案；先新建方案并配置匹配规则，再启动游戏，命中的窗口会自动接管并分配到方案。
          </Text>
          <Flex
            gap="10px"
            mt={{ base: '8px', lg: '18px' }}
            flexWrap="wrap"
            justify="center"
          >
            {[
              ['01', '新建方案', '配置路线与规则'],
              ['02', '启动游戏客户端', 'game.exe 运行中'],
              ['03', '命中规则并接管', '自动分配方案'],
            ].map(([index, title, desc]) => (
              <Flex
                key={index}
                direction="column"
                gap={{ base: '2px', lg: '6px' }}
                width="196px"
                height={{ base: '60px', lg: '79px' }}
                bg="ink"
                borderWidth="1px"
                borderColor="lineSoft"
                px="14px"
                py={{ base: '6px', lg: '12px' }}
              >
                <MonoText fontSize="9px" color="goldDim">
                  {index}
                </MonoText>
                <Text fontSize="11.5px" color="textMain">
                  {title}
                </Text>
                <Text fontSize="9.5px" color="textFaint">
                  {desc}
                </Text>
              </Flex>
            ))}
          </Flex>
          <KButton
            variant="primary"
            size="xl"
            mt={{ base: '8px', lg: '18px' }}
            px="18px"
            onClick={openPlan}
          >
            新建方案
          </KButton>
          <Flex align="center" gap="8px" mt={{ base: '8px', lg: '12px' }}>
            <Dot tone={serviceRunning ? 'jade' : 'amber'} />
            <Text fontSize="9.5px" color="textFaint">
              {serviceRunning ? 'AUTO-BIND 扫描中' : 'AUTO-BIND 待启用'} ·{' '}
              {data.plans.length} 个方案 · 急停 {EMERGENCY_HOTKEY_LABEL}
            </Text>
          </Flex>
          <Box flex="1" />
        </Panel>

        <Flex
          gap="16px"
          height={{ base: 'auto', lg: '78px' }}
          flexShrink={0}
          flexWrap={{ base: 'wrap', lg: 'nowrap' }}
        >
          {[
            [
              '授权额度',
              'QUOTA',
              `${data.status.instances.length} / 5 实例`,
              'PRO · 365 天',
            ],
            [
              '环境状态',
              'ENV',
              `运行时 ${data.status.state.toUpperCase()}`,
              `方案 ${data.plans.length} 个 · 急停 ${EMERGENCY_HOTKEY_LABEL}`,
            ],
          ].map(([title, en, value, note]) => (
            <Panel key={title} flex="1" px="16px" py="12px">
              <Flex justify="space-between" align="center">
                <Text fontSize="10px" color="textFaint">
                  {title}
                </Text>
                <MonoText fontSize="8.5px" color="goldDim">
                  {en}
                </MonoText>
              </Flex>
              <Text fontSize="12px" color="textMain" mt="5px">
                {value}
              </Text>
              <Text fontSize="9px" color="textFaint" mt="3px">
                {note}
              </Text>
            </Panel>
          ))}
        </Flex>
      </Flex>
    </Flex>
  );
}

export function WorkbenchPage({
  serviceRunning,
  mode = 'live',
}: {
  serviceRunning: boolean;
  mode?: WorkbenchMode;
}) {
  const runtime = useRuntimeWorkbench();
  const { toggleService } = useAppState();
  if (runtime) {
    if (runtime.status.instances.length === 0) {
      return <RuntimeUnboundWorkbench data={runtime} />;
    }
    return <RuntimeLiveWorkbench data={runtime} />;
  }
  if (mode === 'unbound') {
    return <UnboundWorkbench />;
  }
  if (mode === 'settled') {
    return <SettledWorkbench />;
  }
  return (
    <LiveWorkbench
      serviceRunning={serviceRunning}
      mode={mode}
      onToggleService={toggleService}
    />
  );
}
