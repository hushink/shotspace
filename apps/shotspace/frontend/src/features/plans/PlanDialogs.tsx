import { Box, chakra, Flex, Popover, Portal, Text } from '@chakra-ui/react';
import {
  getKeyStateTracker,
  useHeldKeys,
  useHotkey,
} from '@tanstack/react-hotkeys';
import {
  Check,
  ChevronDown,
  CircleAlert,
  CircleCheck,
  CircleDot,
  Clock3,
  Crosshair,
  Keyboard,
  Link2,
  Map as MapIcon,
  Plus,
  RotateCcw,
  Square,
  SquareCheckBig,
  X,
} from 'lucide-react';
import {
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react';
import {
  displayKeyName,
  formatDelay,
  hasKeyMouseInput,
  keyEventsAt,
  mouseButtonFromEvent,
  recordedDelay,
  summarizeInput,
  summarizeInputActions,
  type TimedInputEvent,
} from '../../app/inputRecording';
import { planApi } from '../../app/planApi';
import type {
  InputEvent,
  MapTemplate,
  Plan,
  Stage,
  StageKind,
  Step,
} from '../../app/planTypes';
import {
  COORDINATE_RESULT_EVENT,
  type CoordinateSelectionResult,
  openCoordinateOverlay,
  openCoordinateOverlayWithResult,
  ROI_BASE_HEIGHT,
  ROI_BASE_WIDTH,
} from '../../app/roiOverlay';
import { resolveTemplateConfig } from '../../app/templateDraft';
import type { RouteRow } from '../../app/types';
import { isTauriWindow } from '../../app/windowControls';
import {
  KButton,
  Modal,
  MonoText,
  Switch,
  Tag,
  TextField,
} from '../../components/ui/Primitives';
import { useToast } from '../../components/ui/Toast';

export type PlanDialogMode = 'new' | 'rename' | 'copy' | 'delete';

export type PlanCopyOptions = {
  routes: boolean;
  matchRules: boolean;
};

const copySuffix = ' · 副本';

function copyName(name: string) {
  return `${name.slice(0, 12 - copySuffix.length)}${copySuffix}`;
}

function CopyContentRow({
  name,
  meta,
  checked,
  onChange,
}: {
  name: string;
  meta: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <chakra.button
      type="button"
      role="checkbox"
      aria-checked={checked}
      aria-label={name}
      display="flex"
      alignItems="center"
      gap="9px"
      width="full"
      px="0"
      py="2px"
      textAlign="left"
      cursor="pointer"
      onClick={() => onChange(!checked)}
    >
      {checked ? (
        <SquareCheckBig size={12} color="var(--chakra-colors-gold)" />
      ) : (
        <Square size={12} color="var(--chakra-colors-text-faint)" />
      )}
      <Text fontSize="11px" color="textMain">
        {name}
      </Text>
      <Box flex="1" />
      <MonoText fontSize="9px" color="textFaint">
        {meta}
      </MonoText>
    </chakra.button>
  );
}

export function PlanDialog({
  mode,
  planName = '主号日常',
  sourcePlan,
  templates = [],
  onClose,
  onConfirm,
}: {
  mode: PlanDialogMode;
  planName?: string;
  sourcePlan?: Plan;
  templates?: MapTemplate[];
  onClose: () => void;
  onConfirm: (name: string, copyOptions?: PlanCopyOptions, templateIds?: string[]) => void;
}) {
  const [name, setName] = useState(() => {
    if (mode === 'new') return '';
    if (mode === 'copy') return copyName(planName);
    return planName;
  });
  const [error, setError] = useState<string | null>(null);
  const [copyOptions, setCopyOptions] = useState<PlanCopyOptions>({
    routes: true,
    matchRules: true,
  });
  const [selectedTemplateIds, setSelectedTemplateIds] = useState<string[]>(() => {
    const defaultTemplate = templates.find((item) => item.isDefault) ?? templates[0];
    return defaultTemplate ? [defaultTemplate.id] : [];
  });
  useEffect(() => {
    if (mode !== 'new' || templates.length === 0) return;
    setSelectedTemplateIds((current) => current.length > 0
      ? current
      : [(templates.find((item) => item.isDefault) ?? templates[0]).id]);
  }, [mode, templates]);
  const title =
    mode === 'new'
      ? '新建方案'
      : mode === 'rename'
        ? '重命名方案'
        : mode === 'copy'
          ? '复制方案'
          : '删除方案';
  const nameLength = name.trim().length;
  const validName = nameLength >= 2 && nameLength <= 12;
  const routeCount = sourcePlan?.routePlan.routes.length ?? 0;
  const stageCount =
    sourcePlan?.routePlan.routes.reduce(
      (total, route) => total + route.stages.length,
      0,
    ) ?? 0;
  const groupCount = sourcePlan?.windowBinding.matchRules.groups.length ?? 0;
  const conditionCount =
    sourcePlan?.windowBinding.matchRules.groups.reduce(
      (total, group) => total + group.conditions.length,
      0,
    ) ?? 0;

  const submit = () => {
    if (mode === 'delete') {
      onConfirm(planName);
      onClose();
      return;
    }
    if (!validName) {
      setError('方案名称需为 2–12 个字符');
      return;
    }
    onConfirm(name.trim(), mode === 'copy' ? copyOptions : undefined, mode === 'new' ? selectedTemplateIds : undefined);
    onClose();
  };

  return (
    <Modal
      title={title}
      eyebrow={
        mode === 'new'
          ? 'NEW PLAN'
          : mode === 'rename'
            ? 'RENAME'
            : mode === 'copy'
              ? 'DUPLICATE'
              : 'DELETE'
      }
      tone={mode === 'delete' ? 'danger' : 'default'}
      onClose={onClose}
      footer={
        <>
          <Text fontSize="8.5px" color="textFaint" mr="auto">
            {mode === 'new'
              ? 'ENTER 创建 · ESC 取消'
              : mode === 'copy'
                ? 'ENTER 复制 · ESC 取消'
                : mode === 'rename'
                  ? 'ENTER 保存 · ESC 取消'
                  : 'ESC 取消'}
          </Text>
          <KButton variant="secondary" size="md" onClick={onClose}>
            取消
          </KButton>
          <KButton
            variant={mode === 'delete' ? 'danger' : 'primary'}
            size="md"
            disabled={mode !== 'delete' && (!validName || (mode === 'new' && selectedTemplateIds.length === 0))}
            onClick={submit}
          >
            {mode === 'new'
              ? '创建方案'
              : mode === 'rename'
                ? '保存'
                : mode === 'copy'
                  ? '复制方案'
                  : '删除'}
          </KButton>
        </>
      }
    >
      {mode === 'delete' ? (
        <Box>
          <Flex
            align="center"
            gap="8px"
            bg="redWash"
            borderWidth="1px"
            borderColor="red"
            p="10px 12px"
          >
            <Text fontFamily="heading" fontSize="15px" color="red">
              {planName}
            </Text>
            <Tag tone="red">危险操作</Tag>
          </Flex>
          <Text mt="12px" fontSize="10.5px" color="textSub" lineHeight="1.7">
            删除后该方案的窗口绑定、路线与模板配置都会移除；被窗口占用时需先解除绑定。
          </Text>
        </Box>
      ) : (
        <Flex direction="column" gap="14px">
          <Box>
            <TextField
              label="方案名称"
              value={name}
              maxLength={12}
              hint={`${name.length} / 12`}
              onChange={(event) => {
                setName(event.currentTarget.value);
                setError(null);
              }}
            />
            <Flex align="center" gap="6px" mt="6px" minH="14px">
              {error ? (
                <>
                  <CircleAlert size={10} color="var(--chakra-colors-red)" />
                  <Text fontSize="9.5px" color="red">
                    {error}
                  </Text>
                </>
              ) : mode === 'copy' ? (
                <>
                  <CircleCheck size={10} color="var(--chakra-colors-jade)" />
                  <Text fontSize="9.5px" color="textFaint">
                    复制后两边改动互不影响
                  </Text>
                </>
              ) : null}
              <Box flex="1" />
              {mode !== 'copy' ? (
                <Text fontSize="9px" color="textFaint">
                  2–12 字
                </Text>
              ) : null}
            </Flex>
          </Box>
          {mode === 'copy' ? (
            <>
              <Box>
                <Text fontSize="10.5px" color="textFaint" mb="8px">
                  复制内容
                </Text>
                <Flex direction="column" gap="8px">
                  <CopyContentRow
                    name="进图方案"
                    meta={
                      sourcePlan
                        ? `${routeCount} 条 · ${stageCount} 个环节`
                        : '—'
                    }
                    checked={copyOptions.routes}
                    onChange={(checked) =>
                      setCopyOptions((current) => ({
                        ...current,
                        routes: checked,
                      }))
                    }
                  />
                  <CopyContentRow
                    name="匹配规则"
                    meta={
                      sourcePlan
                        ? `${groupCount} 组 · ${conditionCount} 条`
                        : '—'
                    }
                    checked={copyOptions.matchRules}
                    onChange={(checked) =>
                      setCopyOptions((current) => ({
                        ...current,
                        matchRules: checked,
                      }))
                    }
                  />
                </Flex>
              </Box>
              <Text fontSize="10px" color="textFaint" lineHeight="1.7">
                窗口与运行状态不复制；复制后到「窗口绑定」指定。最多 20 个方案。
              </Text>
            </>
          ) : null}
          {mode === 'new' ? (
            <Box>
              <Text fontSize="11px" color="textMain" mb="7px">选择地图模板</Text>
              <Text fontSize="9.5px" color="textFaint" mb="8px">首个选中的模板作为本方案默认模板；以后可调整。</Text>
              <Flex direction="column" gap="5px" maxH="155px" overflowY="auto">
                {templates.map((template) => {
                  const selected = selectedTemplateIds.includes(template.id);
                  return <chakra.button key={template.id} type="button" role="checkbox" aria-checked={selected}
                    onClick={() => setSelectedTemplateIds((current) => selected
                      ? current.filter((id) => id !== template.id)
                      : [...current, template.id])}
                    display="flex" alignItems="center" gap="8px" px="9px" py="7px"
                    bg={selected ? 'goldWash' : 'ink'} borderWidth="1px" borderColor={selected ? 'goldDim' : 'line'}
                    textAlign="left" color="textMain" fontSize="10.5px">
                    {selected ? <SquareCheckBig size={12} /> : <Square size={12} />}{template.name}
                  </chakra.button>;
                })}
              </Flex>
              <Text mt="10px" fontSize="10px" color="textFaint" lineHeight="1.7">
                创建后配置窗口绑定与进图方案；每个路线环节可改选其他地图模板。
              </Text>
            </Box>
          ) : null}
        </Flex>
      )}
    </Modal>
  );
}

export function RouteDialog({
  mode,
  route,
  templates = [],
  templateId,
  onClose,
  onConfirm,
}: {
  mode: 'new' | 'edit';
  route?: RouteRow;
  templates?: MapTemplate[];
  templateId?: string | null;
  onClose: () => void;
  onConfirm: (value: {
    name: string;
    enabled: boolean;
    templateId: string;
    start: string;
    end: string;
  }) => void;
}) {
  const [name, setName] = useState(route?.name ?? '');
  const [enabled, setEnabled] = useState(route?.enabled ?? true);
  const [selectedTemplateId, setSelectedTemplateId] = useState(templateId ?? '');
  const [start, setStart] = useState(
    route && !route.time.startsWith('不限')
      ? (route.time.split(' – ')[0] ?? '')
      : '',
  );
  const [end, setEnd] = useState(
    route && !route.time.startsWith('不限')
      ? (route.time.split(' – ')[1] ?? '')
      : '',
  );
  const [error, setError] = useState<string | null>(null);

  const submit = () => {
    if (!name.trim() || name.trim().length > 16) {
      setError('路线名称需为 1–16 个字符');
      return;
    }
    if (!selectedTemplateId) {
      setError('请先选择地图模板');
      return;
    }
    onConfirm({ name: name.trim(), enabled, templateId: selectedTemplateId, start, end });
  };

  return (
    <Modal
      title={mode === 'new' ? '新建路线' : '编辑路线'}
      eyebrow={mode === 'new' ? 'NEW GROUP' : 'EDIT GROUP'}
      onClose={onClose}
      width="820px"
      footer={
        <>
          <Text fontSize="9px" color="textFaint" mr="auto">
            ENTER 保存 · ESC 取消
          </Text>
          <KButton size="md" onClick={onClose}>
            取消
          </KButton>
          <KButton size="md" variant="primary" onClick={submit}>
            {mode === 'new' ? '创建路线' : '保存'}
          </KButton>
        </>
      }
    >
      <Flex direction="column" gap="16px">
        <TextField
          label="路线名称"
          value={name}
          placeholder="例如：白天刷图"
          hint={`${name.length} / 16`}
          onChange={(event) => {
            setName(event.currentTarget.value);
            setError(null);
          }}
        />
        <Box>
          <Text fontSize="12px" fontWeight="600" color="gold" mb="7px">
            地图模板 · 路线内所有环节统一使用
          </Text>
          <chakra.select
            aria-label="路线地图模板"
            value={selectedTemplateId}
            onChange={(event) => {
              setSelectedTemplateId(event.currentTarget.value);
              setError(null);
            }}
            width="full"
            height="38px"
            px="10px"
            bg="goldWash"
            borderWidth="1px"
            borderColor="goldDim"
            color="gold"
            fontSize="12px"
          >
            <option value="" disabled>请选择地图模板</option>
            {templates.map((template) => (
              <option key={template.id} value={template.id}>
                地图模板 · {template.name}
              </option>
            ))}
          </chakra.select>
        </Box>
        {error ? (
          <Text fontSize="9.5px" color="red">
            {error}
          </Text>
        ) : null}
        <Flex gap="16px" align="flex-end">
          <Box width="150px">
            <Text fontSize="10.5px" color="textFaint" mb="6px">
              启用
            </Text>
            <Flex
              align="center"
              height="36px"
              px="12px"
              bg="ink"
              borderWidth="1px"
              borderColor="line"
              gap="8px"
            >
              <Text fontSize="11.5px" color="textMain" flex="1">
                {enabled ? '启用' : '关闭'}
              </Text>
              <Switch checked={enabled} onChange={setEnabled} label="启用" />
            </Flex>
          </Box>
          <Box flex="1">
            <Flex justify="space-between" align="center" mb="6px">
              <Text fontSize="10.5px" color="textFaint">
                生效时段 · 留空即不限
              </Text>
              <Text fontSize="9px" color="textFaint">
                设置
              </Text>
            </Flex>
            <Flex gap="8px">
              <Box flex="1">
                <TextField
                  label="开始时间"
                  value={start}
                  placeholder="不限时段"
                  onChange={(event) => setStart(event.currentTarget.value)}
                />
              </Box>
              <Text color="textFaint" alignSelf="center" mt="16px">
                –
              </Text>
              <Box flex="1">
                <TextField
                  label="结束时间"
                  value={end}
                  placeholder="22:00"
                  onChange={(event) => setEnd(event.currentTarget.value)}
                />
              </Box>
            </Flex>
          </Box>
        </Flex>
        <Flex
          align="center"
          gap="8px"
          bg="goldWash"
          borderWidth="1px"
          borderColor="goldDim"
          p="10px 12px"
        >
          <Text fontSize="9px" color="gold">
            !
          </Text>
          <Text fontSize="10.5px" color="gold" lineHeight="1.5">
            新建路线时选择地图模板，路线内环节统一使用；线内环节在「进图方案」页添加。
          </Text>
        </Flex>
      </Flex>
    </Modal>
  );
}

const stageKinds: { value: StageKind; label: string }[] = [
  { value: 'transfer', label: '传送' },
  { value: 'grind', label: '挂机' },
  { value: 'purchase', label: '购物' },
  { value: 'loot', label: '拾物' },
  { value: 'return', label: '回城' },
  { value: 'other', label: '其他' },
];

function StepStatPill({
  axis,
  value,
  onRemove,
}: {
  axis: string;
  value: string;
  onRemove: () => void;
}) {
  return (
    <Flex
      width="56px"
      height="22px"
      align="center"
      gap="4px"
      px="6px"
      bg="panelHi"
      borderWidth="1px"
      borderColor="lineSoft"
      borderRadius="2px"
      flexShrink={0}
      cursor="pointer"
      title="双击移除坐标"
      onDoubleClick={(event) => {
        event.stopPropagation();
        onRemove();
      }}
    >
      <MonoText fontSize="8px" color="textFaint">
        {axis}
      </MonoText>
      <MonoText fontSize="9.5px" color="textMain" truncate>
        {value}
      </MonoText>
    </Flex>
  );
}

function StepMetaPill({
  label,
  value,
  onRemove,
}: {
  label: string;
  value: string;
  onRemove: () => void;
}) {
  return (
    <Flex
      height="22px"
      maxW="240px"
      align="center"
      gap="4px"
      px="6px"
      title={`${value} · 双击移除`}
      bg="panelHi"
      borderWidth="1px"
      borderColor="lineSoft"
      borderRadius="2px"
      flexShrink={0}
      cursor="pointer"
      onDoubleClick={(event) => {
        event.stopPropagation();
        onRemove();
      }}
    >
      <Text fontSize="8px" color="textFaint" flexShrink={0}>
        {label}
      </Text>
      <MonoText fontSize="9.5px" color="textMain" truncate>
        {value}
      </MonoText>
    </Flex>
  );
}

function StepDelayPill({
  milliseconds,
  onRemove,
}: {
  milliseconds: number;
  onRemove: () => void;
}) {
  return (
    <Flex
      height="22px"
      align="center"
      gap="4px"
      px="6px"
      bg="panelHi"
      borderWidth="1px"
      borderColor="lineSoft"
      borderRadius="2px"
      flexShrink={0}
      cursor="pointer"
      title="双击移除延迟"
      onDoubleClick={(event) => {
        event.stopPropagation();
        onRemove();
      }}
    >
      <Clock3 size={9} color="var(--chakra-colors-textFaint)" />
      <MonoText fontSize="9.5px" color="textMain">
        {formatDelay(milliseconds)}
      </MonoText>
    </Flex>
  );
}

function isAutoDelayName(name: string) {
  return /^等待 \d+ ms 后继续$/.test(name);
}

export function TemplateMenu({
  templates,
  value,
  onChange,
}: {
  templates: MapTemplate[];
  value: string;
  onChange: (value: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const selected = templates.find((template) => template.id === value);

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
          aria-label="选择地图模板"
          display="flex"
          alignItems="center"
          gap="6px"
          height="26px"
          px="8px"
          bg="goldWash"
          borderWidth="1px"
          borderColor="goldDim"
          borderRadius="2px"
          cursor="pointer"
          flexShrink={0}
          _hover={{ borderColor: 'gold' }}
          _expanded={{ borderColor: 'gold' }}
        >
          <Link2 size={9} color="var(--chakra-colors-gold)" />
          <Text
            fontSize="9px"
            color="gold"
            whiteSpace="nowrap"
            maxW="150px"
            overflow="hidden"
            textOverflow="ellipsis"
          >
            {selected ? `地图模板 · ${selected.name}` : '选择地图模板'}
          </Text>
          <ChevronDown size={9} color="var(--chakra-colors-gold)" />
        </chakra.button>
      </Popover.Trigger>
      <Portal>
        <Popover.Positioner>
          <Popover.Content
            width="220px"
            p="4px 0"
            bg="panelHi"
            borderWidth="1px"
            borderColor="goldDim"
            borderRadius="0"
            boxShadow="0 12px 32px rgba(0, 0, 0, 0.45)"
            zIndex="1600"
          >
            <Box role="listbox" aria-label="地图模板">
              {templates.length === 0 ? (
                <Text px="12px" py="8px" fontSize="9.5px" color="textFaint">
                  暂无地图模板
                </Text>
              ) : (
                templates.map((template) => {
                  const active = template.id === value;
                  return (
                    <chakra.button
                      key={template.id}
                      type="button"
                      role="option"
                      aria-selected={active}
                      display="flex"
                      alignItems="center"
                      gap="8px"
                      width="full"
                      height="32px"
                      px="12px"
                      bg={active ? 'goldWash' : 'transparent'}
                      cursor="pointer"
                      textAlign="left"
                      _hover={{ bg: active ? 'goldWash' : 'ink' }}
                      onClick={() => {
                        onChange(template.id);
                        setOpen(false);
                      }}
                    >
                      <Text
                        flex="1"
                        minW="0"
                        fontSize="10.5px"
                        lineHeight="15px"
                        color={active ? 'gold' : 'textMain'}
                        whiteSpace="nowrap"
                        overflow="hidden"
                        textOverflow="ellipsis"
                      >
                        地图模板 · {template.name}
                      </Text>
                      {template.isDefault ? (
                        <Text fontSize="8px" color="textFaint" flexShrink={0}>
                          默认
                        </Text>
                      ) : null}
                    </chakra.button>
                  );
                })
              )}
            </Box>
          </Popover.Content>
        </Popover.Positioner>
      </Portal>
    </Popover.Root>
  );
}

type StepActionTone = 'gold' | 'jade' | 'blue';

const stepActionTone: Record<
  StepActionTone,
  { border: string; bg: string; color: string }
> = {
  gold: { border: 'goldDim', bg: 'goldWash', color: 'gold' },
  jade: { border: 'jade', bg: 'jadeWash', color: 'jade' },
  blue: { border: 'blue', bg: 'blueWash', color: 'blue' },
};

function StepActionChip({
  active,
  label,
  tone,
  icon,
  onClick,
  disabled = false,
}: {
  active: boolean;
  label: string;
  tone: StepActionTone;
  icon: ReactNode;
  onClick: () => void;
  disabled?: boolean;
}) {
  const colors = stepActionTone[tone];
  return (
    <chakra.button
      type="button"
      aria-label={label}
      disabled={disabled}
      aria-disabled={disabled}
      onClick={() => {
        if (!disabled) onClick();
      }}
      display="flex"
      alignItems="center"
      gap="4px"
      height="22px"
      px="7px"
      borderWidth="1px"
      borderColor={colors.border}
      bg={active ? colors.bg : 'transparent'}
      borderRadius="2px"
      color={colors.color}
      cursor={disabled ? 'not-allowed' : 'pointer'}
      opacity={disabled ? 0.45 : 1}
      flexShrink={0}
    >
      {icon}
      <Text fontSize="9.5px" whiteSpace="nowrap">
        {label}
      </Text>
    </chakra.button>
  );
}

function StepUiToggle({
  checked,
  requiresCoordinate,
  disabled,
  onToggle,
}: {
  checked: boolean;
  requiresCoordinate: boolean;
  disabled: boolean;
  onToggle: () => void;
}) {
  const muted = requiresCoordinate || disabled;
  return (
    <chakra.button
      type="button"
      role="checkbox"
      aria-checked={checked && !requiresCoordinate}
      aria-label={requiresCoordinate ? 'UI 操作 · 需坐标' : 'UI 操作'}
      disabled={disabled || requiresCoordinate}
      title={
        requiresCoordinate
          ? '需先录制坐标才能勾选 UI 操作'
          : 'UI 操作：直接换算屏幕坐标执行键鼠，不向目标附近移动'
      }
      onClick={(event) => {
        event.stopPropagation();
        if (!disabled && !requiresCoordinate) onToggle();
      }}
      display="flex"
      alignItems="center"
      gap="4px"
      height="18px"
      px="6px"
      bg={checked && !requiresCoordinate ? 'goldWash' : 'transparent'}
      borderWidth="1px"
      borderColor={checked && !requiresCoordinate ? 'goldDim' : 'lineSoft'}
      borderRadius="2px"
      color={muted ? 'textFaint' : checked ? 'gold' : 'textSub'}
      cursor={muted ? 'not-allowed' : 'pointer'}
      opacity={disabled && !requiresCoordinate ? 0.45 : 1}
      flexShrink={0}
    >
      <Check size={9} />
      <Text fontSize="9px" whiteSpace="nowrap">
        {requiresCoordinate ? 'UI 操作 · 需坐标' : 'UI 操作'}
      </Text>
    </chakra.button>
  );
}

export function StageDialog({
  mode,
  stage,
  planId = '',
  templates,
  routeTemplateId,
  onClose,
  onConfirm,
}: {
  mode: 'new' | 'edit';
  stage?: Stage;
  planId?: string;
  templates?: MapTemplate[];
  routeTemplateId?: string | null;
  onClose: () => void;
  onConfirm: (value: {
    name: string;
    kind: StageKind;
    map: string;
    templateId: string | null;
    steps: Step[];
  }) => void;
}) {
  const { pushToast } = useToast();
  const heldKeys = useHeldKeys();
  const [inputRecording, setInputRecording] = useState<{
    targetId: string | null;
  } | null>(null);
  const [recordedInput, setRecordedInput] = useState<TimedInputEvent[]>([]);
  const recordedInputRef = useRef<TimedInputEvent[]>([]);
  const inputRecordingRef = useRef(false);
  const previousHeldRef = useRef<string[]>([]);
  const recordedMouseButtonsRef = useRef<Set<number>>(new Set());
  const defaultTemplate = templates?.find((template) => template.isDefault);
  const initialTemplate = routeTemplateId || (stage?.templateId
    ? templates?.some((template) => template.id === stage.templateId)
      ? stage.templateId
      : (defaultTemplate?.id ?? '')
    : (defaultTemplate?.id ?? ''));
  const [name, setName] = useState(stage?.name ?? '新环节');
  const nameEditedRef = useRef(false);
  const [kind, setKind] = useState<StageKind>(stage?.kind ?? 'transfer');
  const [map, setMap] = useState(stage?.mapName ?? '');
  const mapEditedRef = useRef(false);
  const [templateId] = useState(initialTemplate);
  const templateIdRef = useRef(initialTemplate);
  const autoReadStartedRef = useRef(false);
  const [steps, setSteps] = useState<Step[]>(stage?.steps ?? []);
  const [selectedStepId, setSelectedStepId] = useState<string | null>(null);
  const [delayEditor, setDelayEditor] = useState<{
    stepId: string | null;
  } | null>(null);
  const [delayDraft, setDelayDraft] = useState('300');
  const [delayError, setDelayError] = useState<string | null>(null);
  const recordingTargetRef = useRef<string | null>(null);
  const coordinateCount = steps.filter((step) => step.coordinate).length;
  const inputCount = steps.filter((step) =>
    hasKeyMouseInput(step.input),
  ).length;
  const delayCount = steps.filter((step) => (step.delayMs ?? 0) > 0).length;
  const uiOperationCount = steps.filter((step) =>
    Boolean(step.isUiOperation),
  ).length;
  const readyStepCount = steps.filter(
    (step) =>
      Boolean(step.coordinate) ||
      hasKeyMouseInput(step.input) ||
      (step.delayMs ?? 0) > 0,
  ).length;
  const allStepsReady = steps.length > 0 && readyStepCount === steps.length;
  const delayEditorStep = delayEditor?.stepId
    ? steps.find((step) => step.id === delayEditor.stepId)
    : undefined;
  const delayEditorHasDelay = (delayEditorStep?.delayMs ?? 0) > 0;

  const updateStepName = (stepId: string, nextName: string) => {
    setSteps((current) =>
      current.map((step) =>
        step.id === stepId ? { ...step, name: nextName } : step,
      ),
    );
  };

  const toggleUiOperation = (stepId: string) => {
    setSteps((current) =>
      current.map((step) =>
        step.id === stepId && step.coordinate
          ? { ...step, isUiOperation: !step.isUiOperation }
          : step,
      ),
    );
  };

  const removeStepPart = (
    stepId: string,
    part: 'coordinate' | 'input' | 'delay',
  ) => {
    setSteps((current) =>
      current.flatMap((step) => {
        if (step.id !== stepId) return [step];
        const coordinate = part === 'coordinate' ? null : step.coordinate;
        const rawInput =
          part === 'input'
            ? null
            : step.input && step.input.length > 0
              ? step.input
              : null;
        const delayMs = part === 'delay' ? null : (step.delayMs ?? null);
        if (!coordinate && !rawInput && !(delayMs && delayMs > 0)) return [];
        return [
          {
            ...step,
            coordinate,
            screenPoint: coordinate ? (step.screenPoint ?? null) : null,
            input: rawInput,
            delayMs,
            isUiOperation: coordinate ? Boolean(step.isUiOperation) : false,
            name:
              part === 'delay' && isAutoDelayName(step.name)
                ? rawInput
                  ? summarizeInput(rawInput)
                  : '点击地图坐标'
                : step.name,
          },
        ];
      }),
    );
  };

  const openDelayEditor = (stepId?: string) => {
    if (inputRecordingRef.current) {
      pushToast('请先结束键鼠录制', { tone: 'amber' });
      return;
    }
    const targetId = stepId ?? selectedStepId ?? null;
    const step = steps.find((item) => item.id === targetId);
    const current = step?.delayMs ?? 0;
    setDelayDraft(String(current > 0 ? current : 300));
    setDelayError(null);
    setDelayEditor({ stepId: targetId });
  };

  const saveDelay = () => {
    const milliseconds = Math.round(Number(delayDraft));
    if (
      !Number.isFinite(milliseconds) ||
      milliseconds <= 0 ||
      milliseconds > 600_000
    ) {
      setDelayError('请输入 1–600000 之间的毫秒数');
      return;
    }
    const targetId = delayEditor?.stepId ?? null;
    if (targetId) {
      setSteps((current) =>
        current.map((step) => {
          if (step.id !== targetId) return step;
          return {
            ...step,
            delayMs: milliseconds,
            name: isAutoDelayName(step.name)
              ? `等待 ${milliseconds} ms 后继续`
              : step.name,
          };
        }),
      );
      setSelectedStepId(targetId);
      pushToast('已更新步骤延迟', { description: `${milliseconds} ms` });
    } else {
      const id = `step-${Date.now().toString(36)}`;
      setSteps((current) => [
        ...current,
        {
          id,
          name: `等待 ${milliseconds} ms 后继续`,
          isUiOperation: false,
          coordinate: null,
          delayMs: milliseconds,
          input: null,
        },
      ]);
      setSelectedStepId(id);
      pushToast('已添加延迟步骤', { description: `${milliseconds} ms` });
    }
    setDelayEditor(null);
  };

  const clearDelay = () => {
    const targetId = delayEditor?.stepId;
    if (targetId) {
      setSteps((current) =>
        current.flatMap((step) => {
          if (step.id !== targetId) return [step];
          const nextInput =
            step.input && step.input.length > 0 ? step.input : null;
          if (!step.coordinate && !nextInput) return [];
          return [
            {
              ...step,
              delayMs: null,
              name: isAutoDelayName(step.name)
                ? nextInput
                  ? summarizeInput(nextInput)
                  : '点击地图坐标'
                : step.name,
            },
          ];
        }),
      );
      pushToast('已清除步骤延迟');
    }
    setDelayEditor(null);
  };

  const cancelInputRecording = useCallback(() => {
    if (!inputRecordingRef.current) return;
    inputRecordingRef.current = false;
    previousHeldRef.current = [];
    recordedInputRef.current = [];
    recordedMouseButtonsRef.current = new Set();
    setRecordedInput([]);
    setInputRecording(null);
    pushToast('已取消键鼠录制');
  }, [pushToast]);

  const startInputRecording = (stepId?: string) => {
    if (inputRecordingRef.current) return;
    inputRecordingRef.current = true;
    previousHeldRef.current = getKeyStateTracker().getHeldKeys();
    recordedInputRef.current = [];
    recordedMouseButtonsRef.current = new Set();
    setRecordedInput([]);
    setInputRecording({ targetId: stepId ?? null });
  };

  const finishInputRecording = useCallback(() => {
    if (!inputRecordingRef.current) return;
    const targetId = inputRecording?.targetId ?? null;
    const timed = recordedInputRef.current;
    const recorded = timed.map((item) => item.event);
    const measuredDelay = recordedDelay(timed);
    inputRecordingRef.current = false;
    previousHeldRef.current = [];
    recordedInputRef.current = [];
    recordedMouseButtonsRef.current = new Set();
    setRecordedInput([]);
    setInputRecording(null);
    if (!hasKeyMouseInput(recorded)) {
      pushToast('未录到键鼠事件', { tone: 'red' });
      return;
    }
    const newStepId = `step-${Date.now().toString(36)}`;
    setSteps((current) =>
      targetId
        ? current.map((step) => {
            if (step.id !== targetId) return step;
            return {
              ...step,
              input: recorded,
              delayMs:
                step.delayMs && step.delayMs > 0
                  ? step.delayMs
                  : measuredDelay > 0
                    ? measuredDelay
                    : null,
              name: isAutoDelayName(step.name)
                ? summarizeInput(recorded)
                : step.name,
            };
          })
        : [
            ...current,
            {
              id: newStepId,
              name: summarizeInput(recorded),
              isUiOperation: false,
              coordinate: null,
              delayMs: measuredDelay > 0 ? measuredDelay : null,
              input: recorded,
            },
          ],
    );
    setSelectedStepId(targetId ?? newStepId);
    pushToast('已录制键鼠', {
      description:
        measuredDelay > 0
          ? `${recorded.length} 个操作 · 间隔 ${formatDelay(measuredDelay)}`
          : `${recorded.length} 个操作 · 无间隔延迟`,
    });
  }, [inputRecording, pushToast]);

  useEffect(() => {
    if (!inputRecording) return;
    const tracker = getKeyStateTracker();
    previousHeldRef.current = tracker.getHeldKeys();
    const subscription = tracker.store.subscribe(() => {
      if (!inputRecordingRef.current) return;
      const next = tracker.getHeldKeys();
      const events = keyEventsAt(
        previousHeldRef.current,
        next,
        performance.now(),
      );
      previousHeldRef.current = next;
      if (events.length === 0) return;
      recordedInputRef.current = [...recordedInputRef.current, ...events];
      setRecordedInput(recordedInputRef.current);
    });
    return () => subscription.unsubscribe();
  }, [inputRecording, cancelInputRecording]);

  useEffect(() => {
    if (!inputRecording) return;
    const isRecorderControl = (event: MouseEvent) => {
      const target = event.target;
      return (
        target instanceof Element &&
        Boolean(target.closest('[data-recording-control]'))
      );
    };
    const append = (event: InputEvent) => {
      recordedInputRef.current = [
        ...recordedInputRef.current,
        { at: performance.now(), event },
      ];
      setRecordedInput(recordedInputRef.current);
    };
    const onMouseDown = (event: MouseEvent) => {
      if (isRecorderControl(event)) return;
      event.preventDefault();
      event.stopPropagation();
      const button = mouseButtonFromEvent(event.button);
      if (!button) return;
      recordedMouseButtonsRef.current.add(event.button);
      append({ kind: 'mouseButton', button, pressed: true });
    };
    const onMouseUp = (event: MouseEvent) => {
      if (!recordedMouseButtonsRef.current.has(event.button)) return;
      recordedMouseButtonsRef.current.delete(event.button);
      if (!isRecorderControl(event)) {
        event.preventDefault();
        event.stopPropagation();
      }
      const button = mouseButtonFromEvent(event.button);
      if (button) append({ kind: 'mouseButton', button, pressed: false });
    };
    const onContextMenu = (event: MouseEvent) => {
      if (isRecorderControl(event)) return;
      event.preventDefault();
      event.stopPropagation();
    };
    window.addEventListener('mousedown', onMouseDown, true);
    window.addEventListener('mouseup', onMouseUp, true);
    window.addEventListener('contextmenu', onContextMenu, true);
    return () => {
      window.removeEventListener('mousedown', onMouseDown, true);
      window.removeEventListener('mouseup', onMouseUp, true);
      window.removeEventListener('contextmenu', onContextMenu, true);
    };
  }, [inputRecording, cancelInputRecording]);

  // 录制中拦截 ESC，避免关闭环节对话框；ESC 本身仍由 KeyStateTracker 录入。
  useHotkey('Escape', () => undefined, {
    enabled: inputRecording !== null,
    capture: true,
    preventDefault: true,
    stopPropagation: true,
  });

  useEffect(() => {
    if (!isTauriWindow()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        const { listen } = await import('@tauri-apps/api/event');
        const restoreMain = () => {
          void (async () => {
            try {
              const { getCurrentWindow } = await import(
                '@tauri-apps/api/window'
              );
              const main = getCurrentWindow();
              await main.show();
              await main.setFocus();
            } catch {
              // 预览环境中没有原生窗口。
            }
          })();
        };
        const off = await listen<CoordinateSelectionResult>(
          COORDINATE_RESULT_EVENT,
          (event) => {
            void (async () => {
              const targetId = recordingTargetRef.current;
              recordingTargetRef.current = null;
              const { point, ratio } = event.payload;
              if (!point) {
                pushToast('已取消坐标录制');
                restoreMain();
                return;
              }
              if (!ratio) {
                pushToast('未取得坐标比例，请重新录制', { tone: 'red' });
                restoreMain();
                return;
              }
              try {
                const map = await planApi.resolveStepCoordinate(
                  planId,
                  templateId,
                  ratio.x,
                  ratio.y,
                );
                const newStepId = `step-${Date.now().toString(36)}-${steps.length}`;
                const screenPoint = {
                  x: Math.round(
                    Math.min(1, Math.max(0, ratio.x)) * ROI_BASE_WIDTH,
                  ),
                  y: Math.round(
                    Math.min(1, Math.max(0, ratio.y)) * ROI_BASE_HEIGHT,
                  ),
                };
                setSteps((current) => {
                  if (targetId) {
                    return current.map((item) =>
                      item.id === targetId
                        ? {
                            ...item,
                            coordinate: { x: map.x, y: map.y },
                            screenPoint,
                          }
                        : item,
                    );
                  }
                  return [
                    ...current,
                    {
                      id: newStepId,
                      name: '点击地图坐标',
                      isUiOperation: false,
                      coordinate: { x: map.x, y: map.y },
                      screenPoint,
                      input: null,
                    },
                  ];
                });
                setSelectedStepId(targetId ?? newStepId);
                pushToast(`已录制地图坐标 X ${map.x} · Y ${map.y}`);
              } catch (cause) {
                pushToast(
                  cause instanceof Error ? cause.message : String(cause),
                  { tone: 'red' },
                );
              }
              restoreMain();
            })();
          },
        );
        if (disposed) off();
        else unlisten = off;
      } catch {
        // 预览环境中没有 Tauri 事件通道。
      }
    })();
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [planId, pushToast, templateId]);

  const selectedTemplate = templates?.find(
    (template) => template.id === templateId,
  );
  const templateHint = selectedTemplate
    ? `路线统一使用「${selectedTemplate.name}」`
    : '请先选择地图模板';

  const readCurrentMap = async (automatic = false) => {
    if (!templateId) {
      pushToast('请先选择地图模板', { tone: 'red' });
      return;
    }
    if (!planId) {
      pushToast('当前环境无法读取地图', { tone: 'red' });
      return;
    }
    const config = resolveTemplateConfig(templates, templateId, 'currentMap');
    if (!config) {
      pushToast('所选模板未配置「当前地图」识别项', { tone: 'red' });
      return;
    }
    let focused = false;
    try {
      const target = await planApi.focusMatchedWindow(planId);
      if (!target) {
        throw new Error('未找到匹配窗口，请先启动游戏并检查匹配规则');
      }
      focused = true;
      const rawText = await planApi.ocrRegion(planId, config.roi);
      const result = await planApi.evaluateRecognition(config, rawText);
      if (!result.value.trim()) {
        throw new Error(`未解析出当前地图（原始文本：${result.rawText}）`);
      }
      if (
        templateIdRef.current === templateId &&
        (!automatic || !mapEditedRef.current)
      ) {
        setMap(result.value);
        if (mode === 'new' && !nameEditedRef.current) setName(result.value);
      }
      pushToast(`已读取当前地图：${result.value}`);
    } catch (cause) {
      pushToast(cause instanceof Error ? cause.message : String(cause), {
        tone: 'red',
      });
    } finally {
      if (focused) {
        void (async () => {
          try {
            const { getCurrentWindow } = await import('@tauri-apps/api/window');
            const main = getCurrentWindow();
            await main.show();
            await main.setFocus();
          } catch {
            // 预览环境中没有原生窗口。
          }
        })();
      }
    }
  };

  useEffect(() => {
    if (mode !== 'new' || !planId || !templateId || autoReadStartedRef.current)
      return;
    autoReadStartedRef.current = true;
    void readCurrentMap(true);
  }, [mode, planId, templateId, readCurrentMap]);

  const requestCoordinate = async (stepId?: string) => {
    if (inputRecordingRef.current) {
      pushToast('请先结束键鼠录制', { tone: 'amber' });
      return;
    }
    if (!templateId) {
      pushToast('请先选择地图模板', { tone: 'red' });
      return;
    }
    if (!resolveTemplateConfig(templates, templateId, 'characterPosition')) {
      pushToast('所选模板未配置「人物坐标」识别项', { tone: 'red' });
      return;
    }
    recordingTargetRef.current = stepId ?? null;
    if (!isTauriWindow()) {
      const opened = await openCoordinateOverlay({
        label: name,
        template: '复古通用',
      });
      if (!opened) {
        recordingTargetRef.current = null;
        pushToast('请在游戏实例窗口中移动鼠标并左键取坐标（Esc 取消）');
      }
      return;
    }
    try {
      const target = await planApi.focusMatchedWindow(planId);
      if (!target) {
        recordingTargetRef.current = null;
        pushToast('未找到匹配窗口，请先启动游戏并检查匹配规则', {
          tone: 'red',
        });
        return;
      }
      let anchor: { x: number; y: number };
      try {
        const current = await planApi.readPlayerAnchor(planId, templateId);
        anchor = { x: current.x, y: current.y };
      } catch (cause) {
        recordingTargetRef.current = null;
        pushToast(cause instanceof Error ? cause.message : String(cause), {
          tone: 'red',
        });
        return;
      }
      const opened = await openCoordinateOverlayWithResult(
        {
          label: name,
          template: '复古通用',
          instanceInfo: `实例 · ${target.title} · ${target.width} × ${target.height} · 窗口坐标 (0,0) = 左上角`,
          anchor,
          clientWidth: target.width,
          clientHeight: target.height,
        },
        {
          x: target.x,
          y: target.y,
          width: target.width,
          height: target.height,
        },
      );
      if (!opened.ok) {
        recordingTargetRef.current = null;
        pushToast(`无法打开坐标录制叠加窗口：${opened.error}`, {
          tone: 'red',
        });
      }
    } catch (cause) {
      recordingTargetRef.current = null;
      pushToast(cause instanceof Error ? cause.message : String(cause), {
        tone: 'red',
      });
    }
  };

  return (
    <>
      <Modal
        title={mode === 'new' ? '新建环节' : '编辑环节'}
        eyebrow={mode === 'new' ? 'NEW FLOW' : 'EDIT FLOW'}
        onClose={() => {
          if (!delayEditor) onClose();
        }}
        width="820px"
        footer={
          <>
            <Text fontSize="9px" color="textFaint" mr="auto">
              按 ESC 取消
            </Text>
            <Flex align="center" gap="6px">
              {allStepsReady ? (
                <Check size={11} color="var(--chakra-colors-jade)" />
              ) : (
                <CircleAlert size={11} color="var(--chakra-colors-amber)" />
              )}
              <Text fontSize="9.5px" color="textFaint" whiteSpace="nowrap">
                {allStepsReady
                  ? `每条至少含坐标 / 键鼠 / 延迟之一 · 已满足（${readyStepCount}）`
                  : steps.length === 0
                    ? '每条至少含坐标 / 键鼠 / 延迟之一 · 未添加步骤'
                    : `每条至少含坐标 / 键鼠 / 延迟之一 · 还有 ${steps.length - readyStepCount} 条未满足`}
              </Text>
            </Flex>
            <KButton size="md" onClick={onClose}>
              取消
            </KButton>
            <KButton
              size="md"
              variant="primary"
              disabled={!allStepsReady}
              onClick={() => {
                onConfirm({
                  name,
                  kind,
                  map,
                  templateId: templateId || null,
                  steps,
                });
                onClose();
              }}
            >
              {mode === 'new' ? '创建环节' : '保存'}
            </KButton>
          </>
        }
        showClose={false}
        bodyPadding="14px 20px"
      >
        <Flex direction="column" gap="10px">
          <Box>
            <Text fontSize="10.5px" color="textFaint" mb="6px">
              环节名称
            </Text>
            <Flex
              height="36px"
              align="center"
              gap="8px"
              px="12px"
              bg="ink"
              borderWidth="1px"
              borderColor="line"
            >
              <chakra.input
                aria-label="环节名称"
                value={name}
                placeholder="环节 02 · 传送 · 2 个坐标"
                onChange={(event) => {
                  nameEditedRef.current = true;
                  setName(event.currentTarget.value);
                }}
                flex="1"
                minW="0"
                bg="transparent"
                border="none"
                p="0"
                fontSize="11.5px"
                color="textMain"
                _focusVisible={{ outline: 'none' }}
              />
              <Text fontSize="8.5px" color="textFaint" whiteSpace="nowrap">
                自动生成 · 可改
              </Text>
            </Flex>
          </Box>
          <Box>
            <Text fontSize="10.5px" color="textFaint" mb="6px">
              环节类型
            </Text>
            <Flex gap="8px">
              {stageKinds.map((option) => (
                <Flex
                  key={option.value}
                  align="center"
                  justify="center"
                  height="29px"
                  px="11px"
                  bg={kind === option.value ? 'goldWash' : 'ink'}
                  borderWidth="1px"
                  borderColor={kind === option.value ? 'goldDim' : 'line'}
                  borderRadius="2px"
                  cursor="pointer"
                  onClick={() => setKind(option.value)}
                >
                  <Text
                    fontSize="11px"
                    color={kind === option.value ? 'gold' : 'textSub'}
                  >
                    {option.label}
                  </Text>
                </Flex>
              ))}
            </Flex>
          </Box>
          <Box>
            <Flex align="center" gap="10px" mb="6px">
              <Text fontSize="10.5px" color="textFaint">
                当前地图
              </Text>
              <Box flex="1" />
              <Text fontSize="11px" fontWeight="600" color="gold" whiteSpace="nowrap">
                {templateHint}
              </Text>
              <chakra.button
                type="button"
                aria-label="读取当前"
                bg="transparent"
                border="none"
                p="0"
                fontSize="10px"
                color={templateId ? 'gold' : 'textFaint'}
                whiteSpace="nowrap"
                cursor="pointer"
                onClick={() => void readCurrentMap()}
              >
                读取当前
              </chakra.button>
            </Flex>
            <Flex
              height="38px"
              align="center"
              gap="8px"
              px="12px"
              bg="ink"
              borderWidth="1px"
              borderColor="line"
            >
              <MapIcon size={12} color="var(--chakra-colors-text-faint)" />
              <chakra.input
                aria-label="当前地图"
                value={map}
                placeholder="★元素王座★"
                onChange={(event) => {
                  mapEditedRef.current = true;
                  setMap(event.currentTarget.value);
                }}
                flex="1"
                minW="0"
                bg="transparent"
                border="none"
                p="0"
                fontSize="11.5px"
                color="textMain"
                _focusVisible={{ outline: 'none' }}
              />
              <Text
                fontSize="11px"
                color="gold"
                bg="goldWash"
                borderWidth="1px"
                borderColor="goldDim"
                px="8px"
                py="4px"
                whiteSpace="nowrap"
              >
                地图模板 · {selectedTemplate?.name ?? '未选择'}
              </Text>
            </Flex>
          </Box>
          <Flex direction="column" gap="6px">
            <Flex align="center" gap="8px">
              <Text fontSize="10.5px" color="textFaint">
                步骤
              </Text>
              <Text
                data-testid="stage-step-summary"
                fontSize="8.5px"
                color="textFaint"
              >
                {steps.length} 步 · 坐标 {coordinateCount} · 键鼠 {inputCount} ·
                延迟 {delayCount} · UI 操作 {uiOperationCount}
              </Text>
              <Box flex="1" />
              <Text fontSize="8.5px" color="goldDim">
                拖动排序
              </Text>
              <Text fontSize="8.5px" color="textFaint">
                双击重录可移除
              </Text>
              <KButton
                size="xs"
                variant="goldGhost"
                bg="blueWash"
                borderColor="blue"
                color="blue"
                _hover={{ bg: 'blueWash' }}
                disabled={Boolean(inputRecording)}
                onClick={() => openDelayEditor()}
              >
                <Clock3 size={9} />
                设置延迟
              </KButton>
              <KButton
                size="xs"
                variant="goldGhost"
                bg="goldWash"
                disabled={Boolean(inputRecording)}
                onClick={() => void requestCoordinate()}
              >
                <Crosshair size={9} />
                录制坐标
              </KButton>
              <KButton
                size="xs"
                variant="goldGhost"
                bg="jadeWash"
                borderColor="jade"
                color="jade"
                _hover={{ bg: 'jadeWash' }}
                disabled={Boolean(inputRecording)}
                onClick={() => startInputRecording()}
              >
                <Keyboard size={9} />
                录制键鼠
              </KButton>
            </Flex>
            {inputRecording ? (
              <Flex
                data-testid="input-recorder"
                data-recording-control
                align="center"
                gap="9px"
                minH="34px"
                px="12px"
                bg="redWash"
                borderWidth="1px"
                borderColor="red"
                flexShrink={0}
              >
                <Box boxSize="5px" borderRadius="full" bg="red" />
                <Text fontSize="10.5px" color="textMain" whiteSpace="nowrap">
                  正在录制键鼠
                </Text>
                <Text fontSize="9px" color="textFaint" whiteSpace="nowrap">
                  {recordedInput.length} 个操作 · 延迟{' '}
                  {formatDelay(recordedDelay(recordedInput))}
                  {heldKeys.length > 0
                    ? ` · 按住 ${heldKeys.map(displayKeyName).join(' + ')}`
                    : ''}
                </Text>
                <Box flex="1" />
                <Text fontSize="9px" color="textFaint" whiteSpace="nowrap">
                  ESC / 右键均会录入
                </Text>
                <KButton
                  size="xs"
                  variant="ghost"
                  onClick={cancelInputRecording}
                >
                  取消录制
                </KButton>
                <KButton
                  size="xs"
                  variant="danger"
                  onClick={finishInputRecording}
                >
                  结束录制
                </KButton>
              </Flex>
            ) : null}
            <Flex direction="column" gap="6px">
              {steps.map((step, index) => {
                const actions = summarizeInputActions(step.input);
                const hasCoordinate = Boolean(step.coordinate);
                const hasInput = hasKeyMouseInput(step.input);
                const delay = step.delayMs ?? 0;
                const selected = selectedStepId === step.id;
                return (
                  <Flex
                    key={step.id}
                    data-testid={`stage-step-${index + 1}`}
                    position="relative"
                    align="center"
                    gap="6px"
                    height="33px"
                    px="10px"
                    bg="ink"
                    borderWidth="1px"
                    borderColor={selected ? 'gold' : 'line'}
                    cursor="pointer"
                    onClick={() => setSelectedStepId(step.id)}
                  >
                    {selected ? (
                      <Box
                        position="absolute"
                        left="0"
                        top="1px"
                        width="2px"
                        height="31px"
                        bg="gold"
                      />
                    ) : null}
                    <MonoText
                      width="16px"
                      fontSize="9px"
                      color={selected ? 'gold' : 'goldDim'}
                    >
                      {String(index + 1).padStart(2, '0')}
                    </MonoText>
                    <StepUiToggle
                      checked={Boolean(step.isUiOperation)}
                      requiresCoordinate={!hasCoordinate}
                      disabled={Boolean(inputRecording)}
                      onToggle={() => toggleUiOperation(step.id)}
                    />
                    {selected ? (
                      <chakra.input
                        aria-label={`步骤 ${index + 1} 动作`}
                        value={step.name}
                        onChange={(event) =>
                          updateStepName(step.id, event.currentTarget.value)
                        }
                        onClick={(event) => event.stopPropagation()}
                        flex="1"
                        minW="0"
                        height="22px"
                        px="6px"
                        bg="panelHi"
                        borderWidth="1px"
                        borderColor="lineSoft"
                        borderRadius="2px"
                        fontSize="10.5px"
                        color="textMain"
                        _focusVisible={{
                          outline: '1px solid',
                          outlineColor: 'goldDim',
                        }}
                      />
                    ) : (
                      <Text
                        flex="1"
                        minW="0"
                        fontSize="10.5px"
                        color="textSub"
                        truncate
                      >
                        {step.name}
                      </Text>
                    )}
                    {step.coordinate ? (
                      <Flex gap="6px" flexShrink={0}>
                        <StepStatPill
                          axis="X"
                          value={String(step.coordinate.x)}
                          onRemove={() => removeStepPart(step.id, 'coordinate')}
                        />
                        <StepStatPill
                          axis="Y"
                          value={String(step.coordinate.y)}
                          onRemove={() => removeStepPart(step.id, 'coordinate')}
                        />
                      </Flex>
                    ) : null}
                    {actions ? (
                      <StepMetaPill
                        label={actions.label}
                        value={actions.value}
                        onRemove={() => removeStepPart(step.id, 'input')}
                      />
                    ) : null}
                    {delay > 0 ? (
                      <StepDelayPill
                        milliseconds={delay}
                        onRemove={() => removeStepPart(step.id, 'delay')}
                      />
                    ) : null}
                    <StepActionChip
                      active={delay > 0}
                      label={delay > 0 ? '改延迟' : '设置延迟'}
                      tone="blue"
                      icon={<Clock3 size={8} />}
                      disabled={Boolean(inputRecording)}
                      onClick={() => openDelayEditor(step.id)}
                    />
                    <StepActionChip
                      active={hasCoordinate}
                      label={hasCoordinate ? '重录坐标' : '录制坐标'}
                      tone="gold"
                      icon={
                        hasCoordinate ? (
                          <RotateCcw size={8} />
                        ) : (
                          <CircleDot size={8} />
                        )
                      }
                      disabled={Boolean(inputRecording)}
                      onClick={() => void requestCoordinate(step.id)}
                    />
                    <StepActionChip
                      active={hasInput}
                      label={hasInput ? '重录键鼠' : '录制键鼠'}
                      tone="jade"
                      icon={
                        hasInput ? (
                          <RotateCcw size={8} />
                        ) : (
                          <Keyboard size={8} />
                        )
                      }
                      disabled={Boolean(inputRecording)}
                      onClick={() => startInputRecording(step.id)}
                    />
                    <chakra.button
                      type="button"
                      aria-label={`删除步骤 ${index + 1}`}
                      display="flex"
                      alignItems="center"
                      justifyContent="center"
                      boxSize="18px"
                      bg="transparent"
                      border="none"
                      p="0"
                      cursor="pointer"
                      onClick={() =>
                        setSteps((current) =>
                          current.filter((item) => item.id !== step.id),
                        )
                      }
                    >
                      <X size={10} color="var(--chakra-colors-text-faint)" />
                    </chakra.button>
                  </Flex>
                );
              })}
            </Flex>
            <chakra.button
              type="button"
              aria-label="添加步骤"
              display="flex"
              alignItems="center"
              justifyContent="center"
              gap="6px"
              width="full"
              height="28px"
              borderWidth="1px"
              borderStyle="dashed"
              borderColor="line"
              bg="transparent"
              cursor="pointer"
              onClick={() => void requestCoordinate()}
            >
              <Plus size={10} color="var(--chakra-colors-text-faint)" />
              <Text fontSize="10px" color="textSub">
                添加步骤
              </Text>
            </chakra.button>
          </Flex>
          <Text fontSize="10px" color="textFaint" lineHeight="1.7">
            点「录制坐标」「录制键鼠」开始录制，结束后自动新增一条步骤并填入数据；录制中
            ESC
            与鼠标右键会作为普通输入记录，点「取消录制」放弃本次录制。一个步骤可同时有坐标、键鼠与
            延迟，三者至少留一项；「设置延迟」给当前步骤加时间，「重录…」「改延迟」覆盖已有值，在标签上双击即移除该项。「UI
            操作」为确认项，不参与录制；勾选表示该步骤作用于游戏界面控件（按钮 /
            对话框 /
            选项），运行时直接换算屏幕坐标执行键鼠，不向目标附近移动；未勾选的步骤必须先向目标附近移动。无坐标的步骤不可勾选。
          </Text>
        </Flex>
      </Modal>
      {delayEditor ? (
        <Modal
          title="设置延迟"
          eyebrow="STEP DELAY"
          width="440px"
          onClose={() => setDelayEditor(null)}
          footer={
            <>
              {delayEditorHasDelay ? (
                <KButton
                  size="md"
                  variant="ghost"
                  mr="auto"
                  onClick={clearDelay}
                >
                  清除延迟
                </KButton>
              ) : null}
              <KButton size="md" onClick={() => setDelayEditor(null)}>
                取消
              </KButton>
              <KButton size="md" variant="primary" onClick={saveDelay}>
                保存延迟
              </KButton>
            </>
          }
        >
          <TextField
            label="延迟时间（毫秒）"
            value={delayDraft}
            inputMode="numeric"
            hint="步骤执行后等待"
            onChange={(event) => {
              setDelayDraft(event.currentTarget.value);
              setDelayError(null);
            }}
          />
          <Flex gap="6px" mt="10px" wrap="wrap">
            {[100, 300, 500, 1000, 2000].map((ms) => (
              <KButton
                key={ms}
                size="xs"
                onClick={() => setDelayDraft(String(ms))}
              >
                {ms} ms
              </KButton>
            ))}
          </Flex>
          {delayError ? (
            <Text mt="8px" fontSize="9.5px" color="red">
              {delayError}
            </Text>
          ) : null}
          <Text mt="10px" fontSize="9.5px" color="textFaint" lineHeight="1.7">
            延迟与坐标、键鼠可同时存在；「重录…」「改延迟」会覆盖已有值，三者至少保留一项。
          </Text>
        </Modal>
      ) : null}
    </>
  );
}
