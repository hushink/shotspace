import {
  Box,
  chakra,
  Flex,
  Input,
  Popover,
  Portal,
  Text,
} from '@chakra-ui/react';
import { useQuery } from '@tanstack/react-query';
import {
  Check,
  ChevronDown,
  ChevronRight,
  Clock3,
  Copy,
  Edit3,
  PackagePlus,
  Pencil,
  Plus,
  ScanLine,
  Trash2,
  Upload,
} from 'lucide-react';
import { Fragment, useEffect, useState } from 'react';
import {
  candidateWindows,
  hitDistribution,
  matchGroups,
  secondaryChecks,
} from '../../app/planData';
import {
  planLibraryQuery,
  purchaseRowsQuery,
  routeRowsQuery,
} from '../../app/queries';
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
  MonoText,
  PageHeader,
  Panel,
  ProgressBar,
  SectionHeader,
  Switch,
} from '../../components/ui/Primitives';
import { useToast } from '../../components/ui/Toast';
import { TemplatesSection } from '../templates/TemplatesPage';
import {
  PlanDialog,
  type PlanDialogMode,
  RouteDialog,
  StageDialog,
} from './PlanDialogs';

const PlanCardButton = chakra('button');
const TabButton = chakra('button');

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
}: {
  compact?: boolean;
  hint?: string;
}) {
  const [checked, setChecked] = useState(true);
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
      <Switch checked={checked} onChange={setChecked} label="方案启用" />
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
        方案
      </Text>
      <Flex align="center" justify="space-between" height="20px">
        <Flex align="center" gap="8px">
          <GoldRule height="13px" />
          <Text fontSize="13.5px" color="textMain" lineHeight="20px">
            方案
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
                {plan.id}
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
  { path: string; title: string; note?: string; subtitle: string; hint: string }
> = {
  binding: {
    path: '方案 / 主号日常 / 窗口绑定 · PLAN',
    title: '窗口绑定',
    note: '第 01 号窗口',
    subtitle: '方案 01 · 5 个实例共享 · 含 3 条路线 · 改动即时生效',
    hint: '5 个实例 · 改动即时生效',
  },
  rules: {
    path: '方案 / 主号日常 / 窗口绑定 / 匹配规则',
    title: '匹配规则',
    subtitle: '方案 01 · 命中即自动接管 · 规则变化实时重算',
    hint: '9 个实例 · 改动即时生效',
  },
  templates: {
    path: '方案 / 主号日常 / 地图模板 · MAP ROI',
    title: '地图模板',
    note: '地图 · 比奇省',
    subtitle:
      '方案 01 · 16 个识别项 · 必录 4 项 · 当前模板覆盖 1 项，其余继承「默认模板」',
    hint: '3 个实例 · 改动即时生效',
  },
  routes: {
    path: '方案 / 主号日常 / 进图路线 · ROUTES × STAGES',
    title: '进图路线',
    subtitle:
      '白天刷图 → 回城补给 → 打宝专线 · 夜间挂机（关闭） · 路线间顺序轮转 · 线内环节固定顺序',
    hint: '3 个实例 · 改动即时生效',
  },
  purchase: {
    path: '方案 / 主号日常 / 购买物品 · PLAN',
    title: '购买物品',
    subtitle: '方案 01 · 3 个实例共用补货规则',
    hint: '3 个实例 · 改动即时生效',
  },
  settings: {
    path: '方案 / 主号日常 / 其他设置 · PLAN',
    title: '其他设置',
    subtitle: '方案 01 · 3 个实例共用回城与周期参数',
    hint: '3 个实例 · 改动即时生效',
  },
};

function BindingSection({
  onNavigate,
}: {
  onNavigate: (section: PlanSection) => void;
}) {
  const { pushToast } = useToast();
  return (
    <Flex direction="column" gap="16px" height="646px" flexShrink={0}>
      <Flex align="center" gap="24px" height="37px" flexShrink={0}>
        {[
          ['匹配规则 →', 'main', 'textMain'],
          ['条件', '2 组 · 5 条 · AND/OR', 'textSub'],
          ['命中', '5 个实例', 'gold'],
          ['路线', '3 条 · 顺序', 'gold'],
          ['扫描', '9 进程 · 18 ms', 'textSub'],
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

      <Panel
        height="498px"
        flexShrink={0}
        display="flex"
        flexDirection="column"
      >
        <Flex
          align="center"
          gap="12px"
          height="43px"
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
            5 个命中窗口 · 4 个已自动接管 · 无需手动加入
          </Text>
          <Box flex="1" />
          <MonoText fontSize="9px" color="textFaint">
            RULE main · AUTO REBIND
          </MonoText>
        </Flex>
        <Flex
          align="center"
          gap="0"
          height="31px"
          px="18px"
          borderBottomWidth="1px"
          borderColor="lineSoft"
          flexShrink={0}
        >
          {[
            ['序号', '30px'],
            ['进程 / 句柄', '100px'],
            ['窗口标题', '160px'],
            ['尺寸', '90px'],
            ['区服', '90px'],
            ['指纹', '100px'],
            ['状态 / 操作', 'auto'],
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
        {candidateWindows.map((window) => (
          <Flex
            key={window.seq}
            align="center"
            height="33px"
            px="18px"
            borderBottomWidth="1px"
            borderColor="lineSoft"
            flexShrink={0}
          >
            <MonoText width="30px" fontSize="10px" color="gold">
              {window.seq}
            </MonoText>
            <MonoText
              width="100px"
              fontSize="10.5px"
              color="textFaint"
              truncate
            >
              {window.process}
            </MonoText>
            <Text width="160px" fontSize="12px" color="textMain" truncate>
              {window.title}
            </Text>
            <MonoText width="90px" fontSize="10px" color="textFaint">
              {window.size}
            </MonoText>
            <MonoText width="90px" fontSize="10px" color="textFaint">
              {window.server}
            </MonoText>
            <MonoText width="100px" fontSize="9.5px" color="textFaint">
              {window.fingerprint}
            </MonoText>
            <Flex flex="1" align="center" gap="10px" minW="0">
              {window.status === '已接管' ? (
                <>
                  <Dot tone="jade" size="4px" />
                  <Text fontSize="10.5px" color="jade" whiteSpace="nowrap">
                    已接管
                  </Text>
                </>
              ) : (
                <>
                  <Dot tone="amber" size="4px" />
                  <Text fontSize="10px" color="gold" whiteSpace="nowrap">
                    分配方案 →
                  </Text>
                </>
              )}
              <Text fontSize="9px" color="textFaint" cursor="pointer" ml="auto">
                排除
              </Text>
            </Flex>
          </Flex>
        ))}
        <Box flex="1" />
        <Flex
          align="center"
          gap="10px"
          height="24px"
          px="18px"
          pt="10px"
          flexShrink={0}
        >
          <Text fontSize="9px" color="textFaint">
            仅显示命中规则 main 的窗口 · 命中即自动接管 ·
            加入排除名单后立即停止控制
          </Text>
          <Box flex="1" />
          <Text
            fontSize="10px"
            color="gold"
            cursor="pointer"
            onClick={() => pushToast('已重新扫描 9 个窗口 · 命中 5 个')}
          >
            重新扫描
          </Text>
        </Flex>
      </Panel>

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
              顺序 · 无限循环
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
            <MonoText fontSize="9px" color="jade">
              EXISTS · 2 SUBDIR
            </MonoText>
          </Flex>
          <Flex align="center" gap="8px" mt="8px">
            <Text fontSize="11px" color="textMain">
              E:\wu4游戏\传奇客户端
            </Text>
            <Box flex="1" />
            <Text fontSize="11px" color="gold" cursor="pointer">
              选择目录
            </Text>
          </Flex>
        </Panel>
      </Flex>
    </Flex>
  );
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
      positioning={{
        placement: 'bottom-start',
        offset: { mainAxis: 6, crossAxis: 0 },
      }}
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
          _focusVisible={{ outline: '1px solid', outlineColor: 'gold' }}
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
            boxShadow="0 12px 32px rgba(0, 0, 0, 0.45)"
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
                    _hover={{ bg: selected ? 'goldWash' : 'ink' }}
                    onClick={() => {
                      onChange(option.value);
                      setOpen(false);
                    }}
                  >
                    <Box
                      flex="1"
                      minW="0"
                      display="flex"
                      flexDirection="column"
                      gap="2px"
                    >
                      <Text
                        fontSize="10.5px"
                        lineHeight="15px"
                        color={selected ? 'gold' : 'textMain'}
                      >
                        {option.value}
                      </Text>
                      <Text
                        fontSize="8.5px"
                        lineHeight="12px"
                        color="textFaint"
                      >
                        {option.hint}
                      </Text>
                    </Box>
                    {selected ? (
                      <Check size={11} color="var(--chakra-colors-gold)" />
                    ) : null}
                  </chakra.button>
                );
              })}
            </Box>
            <Flex
              height="26px"
              px="12px"
              align="center"
              borderTopWidth="1px"
              borderColor="lineSoft"
            >
              <Text fontSize="8.5px" color="textFaint">
                切换后表达式实时重算
              </Text>
            </Flex>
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
  const { pushToast } = useToast();
  const [tab] = useState<'binding'>('binding');
  const [groups, setGroups] = useState(matchGroups);
  const expression = groups
    .map(
      (group) =>
        `( ${group.conditions
          .map(
            (condition) =>
              `${condition.field} ${condition.operator} "${condition.value}"`,
          )
          .join(` ${group.logic} `)} )`,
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
          <Eyebrow mt="9px">方案 / 主号日常 / 窗口绑定 / 匹配规则</Eyebrow>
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
              第 01 号窗口
            </Text>
          </Flex>
          <Text fontSize="12px" color="textSub" mt="9px">
            方案 01 · 命中即自动接管 · 规则变化实时重算
          </Text>
        </Box>
        <Flex gap="9px" align="center" pb="3px">
          <PlanSwitch />
          <Box width="1px" height="22px" bg="line" />
          <KButton size="lg" onClick={() => pushToast('测试匹配 · 命中 3 / 9')}>
            测试匹配
          </KButton>
          <KButton
            size="lg"
            variant="primary"
            onClick={() => pushToast('匹配规则已保存并应用')}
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
        hint="9 个实例 · 改动即时生效"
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
            2 组 · 5 条条件
          </Text>
          <Box width="1px" height="16px" bg="line" />
          <Text fontSize="10.5px" color="textFaint">
            线内全部满足（AND），路线间任一满足（OR）
          </Text>
          <Box flex="1" />
          <Text fontSize="11px" color="jade">
            本次命中 3 / 9
          </Text>
          <KButton size="sm">添加规则组</KButton>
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
                    logic={group.logic}
                    onChange={(logic) =>
                      setGroups((current) =>
                        current.map((item) =>
                          item.id === group.id ? { ...item, logic } : item,
                        ),
                      )
                    }
                  />
                  <Text fontSize="10px" color="textFaint">
                    {group.description}
                  </Text>
                  <Box flex="1" />
                  <MonoText fontSize="9.5px" color="jade">
                    {group.hits}
                  </MonoText>
                  <Text fontSize="10px" color="textFaint" cursor="pointer">
                    删除
                  </Text>
                </Flex>
                {group.conditions.map((condition, index) => (
                  <Flex
                    key={`${group.id}-${condition.field}`}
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
                    <Flex
                      width="124px"
                      height="30px"
                      bg="ink"
                      px="10px"
                      align="center"
                      gap="6px"
                    >
                      <Text fontSize="10.5px" color="textSub" flex="1" truncate>
                        {condition.field}
                      </Text>
                      <Text fontSize="8px" color="textFaint">
                        ▾
                      </Text>
                    </Flex>
                    <Flex
                      width="86px"
                      height="30px"
                      bg="ink"
                      px="10px"
                      align="center"
                      gap="6px"
                    >
                      <Text fontSize="10.5px" color="textSub" flex="1" truncate>
                        {condition.operator}
                      </Text>
                      <Text fontSize="8px" color="textFaint">
                        ▾
                      </Text>
                    </Flex>
                    <Flex
                      flex="1"
                      height="30px"
                      bg="ink"
                      px="10px"
                      align="center"
                    >
                      <MonoText fontSize="10.5px" color="textMain" truncate>
                        {condition.value}
                      </MonoText>
                    </Flex>
                    <MonoText
                      width="36px"
                      fontSize="9px"
                      color="textFaint"
                      textAlign="right"
                    >
                      {condition.hits}
                    </MonoText>
                    <Trash2 size={11} color="var(--chakra-colors-text-faint)" />
                  </Flex>
                ))}
                <chakra.button
                  type="button"
                  display="flex"
                  alignItems="center"
                  gap="7px"
                  height="33px"
                  px="16px"
                  color="gold"
                  cursor="pointer"
                  borderTopWidth="1px"
                  borderColor="lineSoft"
                  width="full"
                >
                  <Plus size={11} />
                  <Text fontSize="10.5px">添加条件</Text>
                </chakra.button>
              </Panel>
            ))}
            <Panel height="80px" flexShrink={0} px="16px" py="11px">
              <Flex align="center" gap="8px">
                <GoldRule height="11px" />
                <Text fontSize="11px" color="textMain">
                  表达式预览
                </Text>
                <Text fontSize="8.5px" color="textFaint">
                  方案 01 · 命中即自动接管 · 规则变化实时重算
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
                {hitDistribution.map((row) => (
                  <Box key={row.name}>
                    <Flex justify="space-between" align="center">
                      <Text fontSize="10px" color="textFaint">
                        {row.name}
                      </Text>
                      <MonoText fontSize="9px" color="textSub">
                        {row.value}
                      </MonoText>
                    </Flex>
                    <Box mt="5px">
                      <ProgressBar
                        value={Number(row.value.split(' / ')[0])}
                        max={Number(row.value.split(' / ')[1])}
                      />
                    </Box>
                  </Box>
                ))}
              </Flex>
            </Panel>

            <Panel height="72px" flexShrink={0} px="14px" py="11px">
              <Text fontSize="9.5px" color="textFaint" lineHeight="1.7">
                规则写入 profile
                持久保存；进程名或标题变化后自动重新匹配，无需重新绑定。
              </Text>
              <Text fontSize="8.5px" color="textFaint" mt="7px">
                扫描 8 窗口 · 18 ms · 命中即接管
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
  const { pushToast } = useToast();
  const { data: routeRows } = useQuery(routeRowsQuery);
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
  const [routeMode, setRouteMode] = useState<'顺序' | '随机' | 'AI 自动'>(
    '顺序',
  );
  const [routeDialog, setRouteDialog] = useState<{
    mode: 'new' | 'edit';
    route?: RouteRow;
  } | null>(null);
  const [stageDialog, setStageDialog] = useState<{
    mode: 'new' | 'edit';
    route: RouteRow;
  } | null>(null);
  return (
    <>
      <Flex minH="92px" justify="space-between" align="flex-end" flexShrink={0}>
        <Box>
          <Eyebrow>方案 / 主号日常 / 进图路线 · ROUTES × STAGES</Eyebrow>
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
              4 条路线 · 10 个环节
            </Text>
          </Flex>
          <Text fontSize="12px" color="textSub" mt="9px">
            白天刷图 → 回城补给 → 打宝专线 · 夜间挂机（关闭） · 路线间顺序轮转 ·
            线内环节固定顺序
          </Text>
        </Box>
        <Flex gap="9px" align="center" pb="3px">
          <PlanSwitch />
          <Box width="1px" height="22px" bg="line" />
          <Flex align="center" gap="7px">
            <Dot tone="jade" />
            <Text fontSize="9px" color="textFaint" whiteSpace="nowrap">
              已自动保存 · 21:04:33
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
        hint="3 个实例 · 改动即时生效"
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
                onClick={() => setRouteMode(mode)}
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
            {routeRows.map((route) => {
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
                      <Clock3 size={9} color="var(--chakra-colors-text-sub)" />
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
                        onClick={() => setStageDialog({ mode: 'new', route })}
                      />
                      <Edit3
                        size={11}
                        color="var(--chakra-colors-text-sub)"
                        cursor="pointer"
                        onClick={() => setRouteDialog({ mode: 'edit', route })}
                      />
                      <Trash2
                        size={11}
                        color="var(--chakra-colors-text-faint)"
                        cursor="pointer"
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
                        onChange={() => undefined}
                        label={`${route.name}启用`}
                      />
                    </Flex>
                  </Flex>
                  {collapsed
                    ? null
                    : route.stages.map((stage) => (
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
                            />
                            <Trash2
                              size={11}
                              color="var(--chakra-colors-text-faint)"
                              cursor="pointer"
                            />
                          </Flex>
                        </Flex>
                      ))}
                </Box>
              );
            })}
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
          onConfirm={() => {
            pushToast(routeDialog.mode === 'new' ? '路线已创建' : '路线已保存');
          }}
        />
      ) : null}
      {stageDialog ? (
        <StageDialog
          mode={stageDialog.mode}
          onClose={() => setStageDialog(null)}
          onConfirm={() => pushToast('环节已保存')}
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
  const { pushToast } = useToast();
  const { data: purchaseData } = useQuery(purchaseRowsQuery);
  const [rows, setRows] = useState<PurchaseRow[]>(purchaseData);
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
    const next: PurchaseRow = {
      id: String(rows.length + 1).padStart(2, '0'),
      name: value.name || '未命名物品',
      rule: value.rule,
      trigger: value.trigger,
      target: value.target,
      stock: 0,
      enabled: true,
    };
    setRows((items) => [...items, next]);
    pushToast('物品已加入清单');
  };
  return (
    <>
      <Flex minH="92px" justify="space-between" align="flex-end" flexShrink={0}>
        <Box>
          <Eyebrow>方案 / 主号日常 / 购买物品 · PLAN</Eyebrow>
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
              第 01 号窗口
            </Text>
          </Flex>
          <Text fontSize="12px" color="textSub" mt="9px">
            方案 01 · 3 个实例共用补货规则
          </Text>
        </Box>
        <Flex gap="9px" align="center" pb="3px">
          <PlanSwitch />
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
        hint="3 个实例 · 改动即时生效"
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
            ['自动购买', '开启', 'jade'],
            ['刷新周期', '30 s', 'main'],
            ['补货阈值', '库存 < 2', 'gold'],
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
                    {item.stock} / {item.target}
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
  const [autoReturn, setAutoReturn] = useState(true);
  const [cleanRed, setCleanRed] = useState(true);
  const [detailLog, setDetailLog] = useState(true);
  const [resumeAfterReconnect, setResumeAfterReconnect] = useState(true);
  const [notifyRefillFail, setNotifyRefillFail] = useState(true);
  return (
    <>
      <Flex minH="92px" justify="space-between" align="flex-end" flexShrink={0}>
        <Box>
          <Eyebrow>方案 / 主号日常 / 其他设置 · PLAN</Eyebrow>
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
              方案级 · 3 个实例共用
            </Text>
          </Flex>
          <Text fontSize="12px" color="textSub" mt="9px">
            方案 01 · 3 个实例共用回城与周期参数
          </Text>
        </Box>
        <Flex align="center" pb="3px">
          <PlanSwitch />
        </Flex>
      </Flex>

      <PlanTabs
        active="settings"
        onChange={onSectionChange}
        includeTemplates={false}
        hint="3 个实例 · 改动即时生效"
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
                  ['回城物品', '回城石'],
                  ['随机传送', '随机传送石'],
                  ['红名清洗', '红名清洗卡'],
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
                  ['连续无怪', '60 秒'],
                  ['停留上限', '10 分钟'],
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
                    checked={autoReturn}
                    onChange={setAutoReturn}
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
                  {['无怪 60 秒', '回城', '补给', '返回挂机 ≤10min'].map(
                    (step, index) => (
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
                    ),
                  )}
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
                    checked={cleanRed}
                    onChange={setCleanRed}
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
                      1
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
                  ['连续运行', '90', '分钟'],
                  ['休息', '10', '分钟'],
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
                    8h 12m
                  </Text>
                </Flex>
                <Box mt="6px">
                  <ProgressBar value={68} />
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
                  ['NPC 接近范围', '6 – 8', '格'],
                  ['回城等待', '30 – 60', '秒'],
                  ['中转地图等待', '3 – 8', '秒'],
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
                    checked={detailLog}
                    onChange={setDetailLog}
                    label="异常时记录详细日志"
                  />
                </Flex>
                {[
                  [
                    '断线重连后继续原环节',
                    resumeAfterReconnect,
                    setResumeAfterReconnect,
                  ],
                  ['补货失败时推送通知', notifyRefillFail, setNotifyRefillFail],
                ].map(([label, checked, setter]) => (
                  <Flex
                    key={String(label)}
                    align="center"
                    gap="10px"
                    height="32px"
                  >
                    <Text flex="1" fontSize="10.5px" color="textMain">
                      {String(label)}
                    </Text>
                    <Switch
                      checked={Boolean(checked)}
                      onChange={(next) =>
                        (setter as (value: boolean) => void)(next)
                      }
                      label={String(label)}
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
                      7
                    </MonoText>
                    <Text fontSize="9px" color="textFaint">
                      天
                    </Text>
                  </Flex>
                </Flex>
                <Text fontSize="9.5px" color="textFaint" lineHeight="1.5">
                  日志写入 logs/desk_01.log，单文件上限 20 MB。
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
            logs/desk_01.log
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

export function PlanPage({
  planId = '01',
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
  const { data: planData } = useQuery(planLibraryQuery);
  const [plans, setPlans] = useState(planData);
  const [selectedPlan, setSelectedPlan] = useState(planId);
  useEffect(() => {
    setSelectedPlan(planId);
  }, [planId]);
  const [planMenu, setPlanMenu] = useState<{
    plan: PlanDetail;
    x: number;
    y: number;
  } | null>(null);
  const [planDialog, setPlanDialog] = useState<{
    mode: PlanDialogMode;
    plan?: PlanDetail;
  } | null>(null);
  const selectedPlanInfo =
    plans.find((plan) => plan.id === selectedPlan) ?? plans[0];
  const baseMeta = sectionMeta[section];
  const meta = selectedPlanInfo
    ? {
        ...baseMeta,
        path: baseMeta.path
          .replace('主号日常', selectedPlanInfo.name)
          .replace('方案 01', `方案 ${selectedPlanInfo.id}`),
        subtitle: baseMeta.subtitle
          .replace('方案 01', `方案 ${selectedPlanInfo.id}`)
          .replace('主号日常', selectedPlanInfo.name),
      }
    : baseMeta;
  const rules = section === 'rules';

  const handlePlanAction = (type: 'rename' | 'copy' | 'export' | 'delete') => {
    const plan = planMenu?.plan;
    setPlanMenu(null);
    if (!plan) return;
    if (type === 'export') {
      pushToast(`方案「${plan.name}」已导出（示例）`);
      return;
    }
    setPlanDialog({ mode: type, plan });
  };

  return (
    <>
      <Flex flex="1" minW="0" minH="0">
        <PlanSidebar
          plans={plans}
          selectedId={selectedPlan}
          onSelect={(next) => {
            setSelectedPlan(next);
            onPlanSelect?.(next);
          }}
          onNew={() => setPlanDialog({ mode: 'new' })}
          onContextMenu={(plan, x, y) => setPlanMenu({ plan, x, y })}
          scopeLabel="5 个实例"
          description={
            section === 'binding'
              ? '一个实例只绑定一个方案；方案内的 3 条路线按顺序轮转。'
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
                      hint={
                        section === 'templates'
                          ? '名称自定 · 现有 4 个模板，按「地图 + 客户端」区分即可'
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
                        <KButton size="lg" variant="primary">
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
                  <BindingSection onNavigate={onSectionChange} />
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
          onClose={() => setPlanDialog(null)}
          onConfirm={(name) => {
            if (planDialog.mode === 'new') {
              const id = String(plans.length + 1).padStart(2, '0');
              setPlans((rows) => [
                ...rows,
                {
                  id,
                  name,
                  instances: 0,
                  routes: 1,
                  enabled: true,
                  updatedAt: '刚刚',
                },
              ]);
              setSelectedPlan(id);
              onPlanSelect?.(id);
              pushToast('方案已创建');
            } else if (planDialog.mode === 'rename') {
              setPlans((rows) =>
                rows.map((row) =>
                  row.id === planDialog.plan?.id ? { ...row, name } : row,
                ),
              );
              pushToast('方案已重命名');
            } else if (planDialog.mode === 'copy') {
              const id = String(plans.length + 1).padStart(2, '0');
              setPlans((rows) => [
                ...rows,
                {
                  ...(planDialog.plan as PlanDetail),
                  id,
                  name,
                  updatedAt: '刚刚',
                },
              ]);
              pushToast('方案已复制');
            } else {
              const remaining = plans.filter(
                (row) => row.id !== planDialog.plan?.id,
              );
              if (!remaining.length) {
                pushToast('至少保留一个方案', { tone: 'red' });
                setPlanDialog(null);
                return;
              }
              setPlans(remaining);
              if (planDialog.plan?.id === selectedPlan) {
                setSelectedPlan(remaining[0].id);
                onPlanSelect?.(remaining[0].id);
              }
              pushToast('方案已删除');
            }
            setPlanDialog(null);
          }}
        />
      ) : null}
    </>
  );
}
