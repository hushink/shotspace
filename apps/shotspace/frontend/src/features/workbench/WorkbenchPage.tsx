import { Box, chakra, Flex, Text } from '@chakra-ui/react';
import { useQuery } from '@tanstack/react-query';
import {
  Ban,
  Check,
  CircleAlert,
  Eye,
  Pause,
  Play,
  RotateCw,
  Square,
} from 'lucide-react';
import { Fragment, useState } from 'react';
import {
  eventsQuery,
  hudQuery,
  instancesQuery,
  routesQuery,
  stepsQuery,
} from '../../app/queries';
import type {
  InstanceStatus,
  InstanceSummary,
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
  SectionHeader,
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

function InstanceSidebar({
  selectedId,
  onSelect,
  items,
  countLabel,
  footer,
  empty = false,
}: {
  selectedId?: string;
  onSelect?: (id: string) => void;
  items: InstanceSummary[];
  countLabel?: string;
  footer: string;
  empty?: boolean;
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
      width="304px"
      flexShrink={0}
      minH="0"
      bg="inkRaise"
      p="22px 20px"
      gap="16px"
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
      <Text fontSize="9.5px" color="textFaint" lineHeight="14px">
        {empty
          ? 'INSTANCES · 服务待启用 · 新建方案后开始扫描'
          : 'INSTANCES · 自动接管 · 无需手动加入'}
      </Text>

      <Flex direction="column" gap="8px" minH="0" overflowY="auto">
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
                width="264px"
                height="89px"
                textAlign="left"
                position="relative"
                bg={selected ? 'panel' : 'transparent'}
                border="none"
                cursor="pointer"
                px="14px"
                py="13px"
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
                    left="14px"
                    top="13px"
                    width="2px"
                    height="58px"
                    bg="gold"
                  />
                ) : null}
                <Flex
                  direction="column"
                  gap="6px"
                  ml="14px"
                  width="222px"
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
                  <Flex align="center" gap="9px" height="16px">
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

      <Box flex="1" />
      <Text fontSize="9px" color="textFaint" lineHeight="13px">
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
                label: '启动运行',
                message: '已启动实例运行（示例）',
                icon: <Play size={11} color="var(--chakra-colors-gold)" />,
                color: 'gold',
              },
              {
                label: '暂停',
                message: '已暂停实例（示例）',
                icon: <Pause size={11} color="var(--chakra-colors-text-sub)" />,
                color: 'textMain',
              },
              {
                label: '停止',
                message: '已停止实例（示例）',
                icon: <Square size={10} color="var(--chakra-colors-red)" />,
                color: 'red',
              },
              {
                label: '查看运行详情',
                message: '已打开运行详情（示例）',
                icon: <Eye size={11} color="var(--chakra-colors-text-sub)" />,
                color: 'textMain',
              },
              {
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
                  setMenu(null);
                  pushToast(item.message);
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

function StatusPanel({ mode }: { mode: WorkbenchMode }) {
  const { data: routeRows = [] } = useQuery(routesQuery);
  const metrics = [
    ['当前环节', 'F2 · 地图循环打怪', 'gold'],
    ['当前路线', '01 · 白天刷图', 'jade'],
    ['步骤', '06 / 12', 'main'],
    ['线内进度', '02 / 04 · 50%', 'main'],
    ['已用', '41:12', 'main'],
    ['预计剩余', '6 分', 'main'],
    ['心跳', '1.2 s', 'jade'],
  ] as const;
  return (
    <Panel
      height="119px"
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
      <Text
        position="absolute"
        width="1px"
        height="1px"
        overflow="hidden"
        clipPath="inset(50%)"
      >
        01 白天刷图
      </Text>
      <Flex align="center" height="35px" gap="22px">
        {metrics.map(([label, value, tone]) => (
          <Box key={label} minW="0">
            <Text
              fontSize="10px"
              color="textFaint"
              lineHeight="14px"
              whiteSpace="nowrap"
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
          <Dot tone="jade" />
          <MonoText fontSize="9px" color="jade">
            LIVE
          </MonoText>
        </Flex>
      </Flex>
      <Box mt="12px">
        <ProgressBar value={46} height="4px" />
      </Box>
      <Flex align="center" gap="8px" mt="12px" height="24px">
        <Text fontSize="9px" color="goldDim" whiteSpace="nowrap">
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
              flexShrink={0}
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
                whiteSpace="nowrap"
              >
                {route.name}
              </Text>
              <MonoText
                fontSize="9px"
                color={index === 0 ? 'gold' : 'textFaint'}
              >
                {route.progress}
              </MonoText>
            </Flex>
            {index < routeRows.length - 1 ? (
              <Text fontSize="10px" color="line" fontFamily="mono">
                →
              </Text>
            ) : null}
          </Fragment>
        ))}
        <RotateCw size={11} color="var(--chakra-colors-line)" />
        <Box flex="1" />
        <Text fontSize="9px" color="textFaint" whiteSpace="nowrap">
          {modeHint[mode].label}
        </Text>
      </Flex>
    </Panel>
  );
}

function StepTable({ settled = false }: { settled?: boolean }) {
  const { data: stepRows = [] } = useQuery(stepsQuery);
  const displaySteps = settled
    ? stepRows.map((step) => ({ ...step, status: 'done' as StepStatus }))
    : stepRows;
  return (
    <Panel width="696px" height="510px" flexShrink={0} overflow="hidden">
      <Flex direction="column" height="full">
        <Flex
          align="center"
          gap="12px"
          height="39px"
          px="18px"
          borderBottomWidth="1px"
          borderColor="lineSoft"
          flexShrink={0}
        >
          <GoldRule height="12px" />
          <Text fontSize="12px" color="textMain" whiteSpace="nowrap">
            本线步骤
          </Text>
          <Text fontSize="9px" color="textFaint" whiteSpace="nowrap">
            {settled ? '20 / 20 步' : '06 / 12 步'}
          </Text>
          <Box flex="1" />
          <Text fontSize="9px" color="textFaint" whiteSpace="nowrap">
            路线 01 · 环节 {settled ? '04/04' : '02/04'}
          </Text>
        </Flex>
        <Flex
          align="center"
          height="29px"
          px="18px"
          borderBottomWidth="1px"
          borderColor="lineSoft"
          flexShrink={0}
          gap="8px"
        >
          {[
            ['#', '20px'],
            ['类型', '62px'],
            ['步骤', 'auto'],
            ['目标', '150px'],
            ['耗时', '46px'],
            ['状态', '50px'],
          ].map(([label, width]) => (
            <Text
              key={label}
              width={width}
              flexShrink={width === 'auto' ? 1 : 0}
              fontSize="9px"
              color="textFaint"
              whiteSpace="nowrap"
            >
              {label}
            </Text>
          ))}
        </Flex>
        <Box flex="1" minH="0">
          {displaySteps.map((step) => {
            const active = step.status === 'active';
            return (
              <Flex
                key={step.index}
                align="center"
                gap="8px"
                height="37px"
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
                    height="24px"
                    bg="gold"
                  />
                ) : null}
                <MonoText
                  width="20px"
                  flexShrink={0}
                  fontSize="10px"
                  color="textFaint"
                >
                  {step.index}
                </MonoText>
                <MonoText
                  width="62px"
                  flexShrink={0}
                  fontSize="9px"
                  color="goldDim"
                >
                  {step.kind}
                </MonoText>
                <Text
                  flex="1"
                  minW="0"
                  fontSize="11.5px"
                  color="textMain"
                  truncate
                >
                  {step.name}
                </Text>
                <Text
                  width="150px"
                  flexShrink={0}
                  fontSize="9.5px"
                  color="textFaint"
                  truncate
                >
                  {step.target}
                </Text>
                <MonoText
                  width="46px"
                  flexShrink={0}
                  fontSize="9.5px"
                  color="textSub"
                >
                  {step.duration}
                </MonoText>
                <Flex width="50px" flexShrink={0} align="center">
                  {step.status === 'done' ? (
                    <Check size={12} color="var(--chakra-colors-jade)" />
                  ) : (
                    <Text fontSize="10px" color={active ? 'gold' : 'textFaint'}>
                      {stepStatusText[step.status]}
                    </Text>
                  )}
                </Flex>
              </Flex>
            );
          })}
        </Box>
        <Flex
          align="center"
          height="34px"
          px="18px"
          borderTopWidth="1px"
          borderColor="lineSoft"
          gap="8px"
          flexShrink={0}
        >
          <CircleAlert size={10} color="var(--chakra-colors-text-faint)" />
          <Text fontSize="9.5px" color="textFaint">
            {settled
              ? '本轮执行记录只读 · 下一轮将按环节 01 重新开始'
              : '步骤由环节 F2 定义，实例中只读展示当前执行位置'}
          </Text>
          <Box flex="1" />
          <Text fontSize="9.5px" color="gold" cursor="pointer">
            前往方案设置 →
          </Text>
        </Flex>
      </Flex>
    </Panel>
  );
}

function HudPanel() {
  const { data: hud } = useQuery(hudQuery);
  const rows = hud?.rows ?? [];
  return (
    <Panel height="221px" flexShrink={0}>
      <SectionHeader
        title="角色状态"
        action={
          <MonoText fontSize="9px" color="textFaint">
            HUD · READ
          </MonoText>
        }
      />
      <Flex direction="column" gap="9px" px="14px" py="10px">
        {[
          ['HP', rows[0]?.value ?? '—', 'red', 100],
          ['MP', rows[1]?.value ?? '—', 'jade', 100],
        ].map(([label, value, tone, percent]) => (
          <Box key={label}>
            <Flex align="center" gap="8px">
              <MonoText fontSize="9px" color="textFaint">
                {label}
              </MonoText>
              <Box flex="1" />
              <MonoText fontSize="9.5px" color="textSub">
                {value}
              </MonoText>
            </Flex>
            <Box mt="4px">
              <ProgressBar
                value={Number(percent)}
                tone={tone as 'red' | 'jade'}
              />
            </Box>
          </Box>
        ))}
        {[rows.slice(2, 5), rows.slice(5, 8)].map((row, index) => (
          <Flex key={index} gap="8px">
            {row.map((item) => (
              <Box key={item.label} flex="1" minW="0">
                <Text
                  fontSize="9.5px"
                  color="textFaint"
                  lineHeight="14px"
                  truncate
                >
                  {item.label}
                </Text>
                <Text
                  fontSize="11px"
                  color={item.label === '复活状态' ? 'jade' : 'textMain'}
                  lineHeight="15px"
                  mt="2px"
                  fontFamily="mono"
                >
                  {item.value}
                </Text>
              </Box>
            ))}
          </Flex>
        ))}
        <Flex align="center" gap="8px" pt="2px">
          <Text fontSize="9.5px" color="textFaint" whiteSpace="nowrap">
            当前地图
          </Text>
          <Box flex="1" />
          <Text fontSize="10px" color="textSub" whiteSpace="nowrap">
            {hud?.map ?? '—'}
          </Text>
        </Flex>
      </Flex>
    </Panel>
  );
}

function EventPanel({ settled = false }: { settled?: boolean }) {
  const { data: eventRows = [] } = useQuery(eventsQuery);
  return (
    <Panel height="273px" flexShrink={0} overflow="hidden">
      <SectionHeader
        title="事件流"
        action={
          <Text fontSize="8.5px" color="textFaint">
            {settled ? '50 条 · 已结束' : '50 条 · 自动滚动'}
          </Text>
        }
      />
      <Flex direction="column" gap="6px" px="14px" py="10px" overflowY="auto">
        {eventRows.map((event) => (
          <Flex key={`${event.time}-${event.text}`} gap="8px" minH="13px">
            <MonoText
              width="46px"
              flexShrink={0}
              fontSize="8.5px"
              color="textFaint"
            >
              {event.time}
            </MonoText>
            <Text fontSize="9.5px" color="textFaint" lineHeight="1.4" truncate>
              {event.text}
            </Text>
          </Flex>
        ))}
      </Flex>
    </Panel>
  );
}

function RoundBanner({
  mode,
  settled = false,
}: {
  mode?: WorkbenchMode;
  settled?: boolean;
}) {
  const hint = mode ? modeHint[mode].next : undefined;
  return (
    <Flex
      align="center"
      height="49px"
      px="18px"
      py="11px"
      gap="12px"
      bg="goldWash"
      borderWidth="1px"
      borderColor="goldDim"
      flexShrink={0}
    >
      <Text fontSize="11.5px" color="gold" whiteSpace="nowrap">
        {settled
          ? '第 03 轮完成 · 路线 01 白天刷图 · 00:42 后切到路线 02 回城补给'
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
      >
        暂停本轮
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
      >
        查看日志
      </chakra.button>
    </Flex>
  );
}

function LiveWorkbench({
  serviceRunning,
  mode,
}: {
  serviceRunning: boolean;
  mode: WorkbenchMode;
}) {
  const { data: instanceRows = [] } = useQuery(instancesQuery);
  const [selectedId, setSelectedId] = useState(instanceRows[0]?.id ?? '01');
  const selected =
    instanceRows.find((instance) => instance.id === selectedId) ??
    instanceRows[0];
  if (!selected) return null;
  return (
    <Flex flex="1" minW="0" minH="0">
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
        p="30px 40px"
        gap="20px"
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
              >
                {serviceRunning ? <Pause size={12} /> : <Play size={12} />}
                {serviceRunning ? '暂停全部' : '继续全部'}
              </KButton>
            </>
          }
        />
        <Flex direction="column" gap="16px" flex="1" minH="0">
          <StatusPanel mode={mode} />
          <Flex gap="16px" height="510px" flexShrink={0}>
            <StepTable />
            <Flex direction="column" gap="16px" width="344px" flexShrink={0}>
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
    <Flex flex="1" minW="0" minH="0">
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
        p="30px 40px"
        gap="20px"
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
          minH="92px"
          justify="space-between"
          align="flex-end"
          flexShrink={0}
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
          <Flex gap="9px" pb="3px">
            <KButton size="lg">重新扫描</KButton>
            <KButton size="lg" disabled>
              开始运行
            </KButton>
          </Flex>
        </Flex>

        <Panel
          height="616px"
          flexShrink={0}
          display="flex"
          flexDirection="column"
          alignItems="center"
        >
          <Box flex="1" />
          <Flex
            boxSize="72px"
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
            mt="18px"
            fontFamily="mono"
            fontSize="9.5px"
            color="gold"
            letterSpacing="1px"
          >
            NO PLAN · INSTANCES 0 / 5
          </Text>
          <Text
            mt="18px"
            fontFamily="heading"
            fontSize="26px"
            fontWeight="600"
            color="textMain"
            lineHeight="37px"
          >
            还没有分配方案或者匹配不到窗口
          </Text>
          <Text
            mt="18px"
            width="420px"
            fontSize="12.5px"
            color="textSub"
            textAlign="center"
            lineHeight="1.7"
          >
            先新建方案并配置匹配规则，再启动游戏；命中的窗口会自动接管并分配到方案。
          </Text>
          <Flex gap="10px" mt="18px">
            {[
              ['01', '新建方案', '配置路线与规则'],
              ['02', '启动游戏客户端', 'game.exe 运行中'],
              ['03', '命中规则并接管', '自动分配方案'],
            ].map(([index, title, desc]) => (
              <Flex
                key={index}
                direction="column"
                gap="6px"
                width="196px"
                height="79px"
                bg="ink"
                borderWidth="1px"
                borderColor="lineSoft"
                px="14px"
                py="12px"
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
          <KButton variant="primary" size="xl" mt="18px" px="18px">
            新建方案
          </KButton>
          <Flex align="center" gap="8px" mt="12px">
            <Dot tone="amber" />
            <Text fontSize="9.5px" color="textFaint">
              AUTO-BIND 待启用 · 新建方案并配置规则后开始每 60 秒扫描
            </Text>
          </Flex>
          <Box flex="1" />
        </Panel>

        <Flex gap="16px" height="78px" flexShrink={0}>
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
    <Flex flex="1" minW="0" minH="0">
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
        p="30px 40px"
        gap="20px"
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
          <Flex gap="16px" height="510px" flexShrink={0}>
            <StepTable settled />
            <Flex direction="column" gap="16px" width="344px" flexShrink={0}>
              <HudPanel />
              <EventPanel settled />
            </Flex>
          </Flex>
          <RoundBanner settled />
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
  if (mode === 'unbound') {
    return <UnboundWorkbench />;
  }
  if (mode === 'settled') {
    return <SettledWorkbench />;
  }
  return <LiveWorkbench serviceRunning={serviceRunning} mode={mode} />;
}
