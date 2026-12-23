import {
  Box,
  ColorPicker,
  chakra,
  Flex,
  Popover,
  Portal,
  parseColor,
  Text,
} from '@chakra-ui/react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Crosshair,
  Pipette,
  Plus,
  Scan,
  Square,
} from 'lucide-react';
import { type ReactElement, useEffect, useMemo, useRef, useState } from 'react';
import { parseOptionsByType } from '../../app/parseOptions';
import { planApi } from '../../app/planApi';
import { globalTemplatesQuery, planLibraryQuery } from '../../app/planQueries';
import type {
  BooleanParseRule,
  BooleanRecognitionMethod,
  MapTemplate,
  NumberParseRule,
  Plan,
  RecognitionConfig,
  RecognitionItemId,
  RecognitionTestResult,
  Rect,
  TextParseRule,
  WindowBinding,
  WindowScanResult,
} from '../../app/planTypes';
import {
  PlanWorkspaceContext,
  usePlanWorkspace,
} from '../../app/planWorkspace';
import {
  COLOR_PICK_RESULT_EVENT,
  type ColorPickResult,
  openColorPickOverlay,
  openRoiOverlay,
  ROI_RESULT_EVENT,
  type RoiSelectionResult,
} from '../../app/roiOverlay';
import {
  booleanMethodFor,
  booleanParseFor,
  configFromDraft,
  type DraftTestOutcome,
  draftFromItem,
  evaluateDraftText,
  numberParseFor,
  ocrBatchRequests,
  type RecognitionDraft,
  recognitionItemTypes,
  snapshotTemplateRecognitionItems,
  templateWithConfig,
  textParseFor,
  withDraftRoi,
} from '../../app/templateDraft';
import type {
  RecognitionItemRow,
  RecognitionType,
  TemplateRow,
} from '../../app/types';
import { isTauriWindow } from '../../app/windowControls';
import {
  Dot,
  KButton,
  Modal,
  MonoText,
  Switch,
  Tag,
  TextField,
} from '../../components/ui/Primitives';
import { useToast } from '../../components/ui/Toast';

const ItemButton = chakra('button');
const TemplateButton = chakra('button');
const MenuItem = chakra('button');

type TemplateMenuState = {
  template: TemplateRow;
  x: number;
  y: number;
} | null;

type TemplateDialogState = {
  type: 'rename' | 'copy' | 'delete' | 'create';
  template?: TemplateRow;
} | null;

const typeLabel: Record<RecognitionType, string> = {
  number: '数值',
  text: '文本',
  boolean: '布尔',
};

const recognitionItemOrder: RecognitionItemId[] = [
  'currentMap',
  'characterPosition',
  'autoGrind',
  'autoLoot',
  'hp',
  'maxHp',
  'mp',
  'maxMp',
  'level',
  'reviveAvailable',
  'isDead',
];

const recognitionLabels: Record<RecognitionItemId, string> = {
  currentMap: '当前地图',
  characterPosition: '人物坐标',
  autoGrind: '自动挂机',
  autoLoot: '自动捡物',
  hp: 'HP',
  maxHp: '总HP',
  mp: 'MP',
  maxMp: '总MP',
  level: '等级',
  reviveAvailable: '复活可用状态',
  isDead: '是否死亡',
};

const requiredRecognitionItems = new Set<RecognitionItemId>([
  'currentMap',
  'characterPosition',
  'autoGrind',
  'autoLoot',
]);

function describeParse(config: RecognitionConfig) {
  if (config.dataType === 'number') {
    const parse = config.parse;
    if (parse.method === 'segment') return `分段取值 · 第 ${parse.segment} 段`;
    if (parse.method === 'regex') return `正则提取 · 组 ${parse.captureGroup}`;
    if (parse.method === 'nthNumber') return `第 ${parse.index} 个数字`;
    return '整段文本';
  }
  if (config.dataType === 'text') {
    const parse = config.parse;
    if (parse.method === 'whole') return '整段文本';
    if (parse.method === 'regex') return `正则提取 · 组 ${parse.captureGroup}`;
    if (parse.method === 'segment') return `分段取值 · 第 ${parse.segment} 段`;
    return `关键词 · ${parse.keyword}`;
  }
  const method = config.method;
  if (method.kind === 'templateMatch') return '模板匹配';
  if (method.parse.condition === 'contains') return '判为真 · 包含';
  if (method.parse.condition === 'equals') return '判为真 · 等于';
  if (method.parse.condition === 'regex') return '判为真 · 正则';
  return '判为真 · 非空';
}

function roiLabel(roi: Rect) {
  return `X ${roi.x} · Y ${roi.y} · W ${roi.width} · H ${roi.height}`;
}

function buildRecognitionRows(
  template: MapTemplate | undefined,
): RecognitionItemRow[] {
  return recognitionItemOrder.map((item) => {
    const own = template?.recognitionItems.find(
      (config) => config.item === item,
    );
    const disabled = (template?.disabledItems ?? []).includes(item);
    const config = own?.config;
    const type = recognitionItemTypes[item];
    return {
      id: item,
      label: recognitionLabels[item],
      type,
      required: requiredRecognitionItems.has(item),
      source: disabled ? '已禁用' : own ? '本模板' : '未配置',
      method: config
        ? config.dataType === 'boolean' &&
          config.method.kind === 'templateMatch'
          ? '模板匹配'
          : 'OCR'
        : type === 'boolean'
          ? '—'
          : 'OCR',
      parse: config ? describeParse(config) : '未配置',
      roi: config ? roiLabel(config.roi) : '未圈选',
      status: disabled ? '已禁用' : config ? '已就绪' : '未配置',
      config,
    };
  });
}

function TemplateContextMenu({
  state,
  onClose,
  onAction,
}: {
  state: TemplateMenuState;
  onClose: () => void;
  onAction: (type: 'rename' | 'copy' | 'delete') => void;
}) {
  if (!state) return null;
  const { template, x, y } = state;
  return (
    <>
      <Box position="fixed" inset="0" zIndex="140" onClick={onClose} />
      <Flex
        role="menu"
        aria-label={template.name}
        position="fixed"
        left={`${x}px`}
        top={`${y}px`}
        width="200px"
        bg="panel"
        borderWidth="1px"
        borderColor="line"
        direction="column"
        py="5px"
        zIndex="150"
        boxShadow="0 18px 40px rgba(0,0,0,0.45)"
      >
        <MenuItem
          type="button"
          role="menuitem"
          textAlign="left"
          height="32px"
          px="12px"
          color="textMain"
          _hover={{ bg: 'panelHi' }}
          onClick={() => onAction('rename')}
        >
          <Text fontSize="10.5px">重命名</Text>
        </MenuItem>
        <MenuItem
          type="button"
          role="menuitem"
          textAlign="left"
          height="32px"
          px="12px"
          color="textMain"
          _hover={{ bg: 'panelHi' }}
          onClick={() => onAction('copy')}
        >
          <Text fontSize="10.5px">复制模板</Text>
        </MenuItem>
        <Box height="1px" bg="lineSoft" />
        <MenuItem
          type="button"
          role="menuitem"
          textAlign="left"
          height="32px"
          px="12px"
          color="red"
          cursor="pointer"
          _hover={{ bg: 'panelHi' }}
          onClick={() => onAction('delete')}
        >
          <Text fontSize="10.5px">删除模板</Text>
        </MenuItem>
      </Flex>
    </>
  );
}

function TemplateDialog({
  state,
  templates,
  onClose,
  onConfirm,
}: {
  state: TemplateDialogState;
  templates: TemplateRow[];
  onClose: () => void;
  onConfirm: (name: string, sourceTemplateId: string) => void;
}) {
  const [name, setName] = useState(
    state?.template ? state.template.name : '新模板',
  );
  const [sourceTemplateId, setSourceTemplateId] = useState('');
  if (!state) return null;
  const isDelete = state.type === 'delete';
  const title =
    state.type === 'rename'
      ? '重命名模板'
      : state.type === 'copy'
        ? '复制模板'
        : state.type === 'delete'
          ? '删除模板'
          : '新建模板';
  return (
    <Modal
      title={title}
      eyebrow={
        state.type === 'rename'
          ? 'RENAME'
          : state.type === 'copy'
            ? 'DUPLICATE'
            : state.type === 'delete'
              ? 'DELETE'
              : 'NEW'
      }
      tone={isDelete ? 'danger' : 'default'}
      width="424px"
      onClose={onClose}
      footer={
        <>
          <KButton size="sm" onClick={onClose}>
            取消
          </KButton>
          <KButton
            size="sm"
            variant={isDelete ? 'danger' : 'primary'}
            onClick={() => {
              if (isDelete) {
                onConfirm(state.template?.name ?? '', sourceTemplateId);
                return;
              }
              if (name.trim()) onConfirm(name.trim(), sourceTemplateId);
            }}
          >
            {state.type === 'delete'
              ? '删除'
              : state.type === 'copy'
                ? '复制'
                : '保存'}
          </KButton>
        </>
      }
    >
      {isDelete ? (
        <Flex direction="column" gap="12px">
          <Flex
            align="center"
            gap="8px"
            bg="redWash"
            borderWidth="1px"
            borderColor="red"
            p="10px 12px"
          >
            <Square size={12} color="var(--chakra-colors-red)" />
            <Text fontSize="10.5px" color="red">
              删除后不可撤销；已被方案或路线使用的模板无法删除。
            </Text>
          </Flex>
        </Flex>
      ) : (
        <Flex direction="column" gap="12px">
          <Text fontSize="10.5px" color="textSub" lineHeight="1.7">
            {state.type === 'create'
              ? '选择已有地图模板可复制其当前生效的识别规则；不选择则从空白配置。新模板创建后可独立修改。'
              : state.type === 'copy'
                ? `复制「${state.template?.name}」为一份独立模板，包含它覆盖的区域与解析规则。`
                : '只改显示名，引用它的环节不用重新绑定。'}
          </Text>
          {state.type === 'create' ? (
            <Flex direction="column" gap="6px">
              <chakra.label
                htmlFor="new-template-source"
                fontSize="11px"
                color="textMain"
              >
                基于地图模板
              </chakra.label>
              <chakra.select
                id="new-template-source"
                value={sourceTemplateId}
                onChange={(event) =>
                  setSourceTemplateId(event.currentTarget.value)
                }
                width="full"
                height="38px"
                px="10px"
                bg="inkRaise"
                borderWidth="1px"
                borderColor="line"
                color="textMain"
                fontSize="12px"
              >
                <option value="">不选择模板 · 从空白创建</option>
                {templates.map((template) => (
                  <option key={template.id} value={template.id}>
                    地图模板 · {template.name}
                  </option>
                ))}
              </chakra.select>
            </Flex>
          ) : null}
          <TextField
            label="模板名称"
            value={name}
            onChange={(event) => setName(event.currentTarget.value)}
          />
        </Flex>
      )}
    </Modal>
  );
}

function TypePills({ active }: { active: RecognitionType }) {
  return (
    <>
      {(['number', 'text', 'boolean'] as const).map((type) => (
        <Flex
          key={type}
          px="9px"
          py="3px"
          bg={active === type ? 'goldWash' : 'transparent'}
          borderWidth="1px"
          borderColor={active === type ? 'goldDim' : 'lineSoft'}
        >
          <Text fontSize="9px" color={active === type ? 'gold' : 'textFaint'}>
            {typeLabel[type]}
          </Text>
        </Flex>
      ))}
    </>
  );
}

type ParseSpec = {
  desc: string;
  example: string;
  fields: [string, string][];
  result: { value: string; note: string; tone: 'jade' | 'amber' | 'red' };
};

const numericParseSpecs: Record<string, ParseSpec> = {
  分段取值: {
    desc: '按分隔符切段后取其中一段，段序从 1 开始。',
    example: 'HP: 21139406/21139406',
    fields: [
      ['分隔符', '/'],
      ['段序', '2'],
      ['去前缀', 'HP:'],
    ],
    result: { value: '21139406', note: '第 2 段 · ✓ 解析成功', tone: 'jade' },
  },
  正则提取: {
    desc: '用正则捕获组精确抠出目标。',
    example: 'HP: 21139406/21139406',
    fields: [
      ['正则', '([\\d,]+)'],
      ['捕获组', '1'],
      ['去千分位', '开'],
    ],
    result: { value: '21139406', note: '✓ 匹配 1 处', tone: 'jade' },
  },
  第几个数字: {
    desc: '从左到右数第 N 个数字。',
    example: 'HP 21139406 / 21139406',
    fields: [
      ['序位', '2'],
      ['忽略小数', '开'],
      ['忽略千分位', '开'],
    ],
    result: { value: '21139406', note: '✓ 第 2 个数字', tone: 'jade' },
  },
  整段文本: {
    desc: '整段只保留数字再转数值。',
    example: 'HP: 21139406/21139406',
    fields: [
      ['保留', '仅数字'],
      ['小数位', '0'],
      ['空值时', '沿用上次'],
    ],
    result: {
      value: '2113940621139406',
      note: '⚠ 两个数被拼在一起，慎用',
      tone: 'amber',
    },
  },
};

const textParseSpecs: Record<string, ParseSpec> = {
  整段文本: {
    desc: '整段保留，仅做去空白与前后缀清理。',
    example: '★元素王座★',
    fields: [
      ['去空白', '开'],
      ['去前后缀', '★'],
      ['输出长度', '24 字'],
    ],
    result: { value: '元素王座', note: '已去 ★ · ✓ 解析成功', tone: 'jade' },
  },
  正则提取: {
    desc: '用正则抠出被包裹的内容。',
    example: '★元素王座★',
    fields: [
      ['正则', '★(.+?)★'],
      ['捕获组', '1'],
      ['去空白', '开'],
    ],
    result: { value: '元素王座', note: '✓ 匹配 1 处', tone: 'jade' },
  },
  分段取值: {
    desc: '按分隔符切段后取一段。',
    example: '★元素王座★ / 盟重',
    fields: [
      ['分隔符', '★'],
      ['段序', '2'],
      ['去空白', '开'],
    ],
    result: { value: '元素王座', note: '✓ 取第 2 段', tone: 'jade' },
  },
  关键词匹配: {
    desc: '命中关键词才取整段。',
    example: '元素王座 · BICHON',
    fields: [
      ['关键词', '王座'],
      ['命中时', '取整段'],
      ['未命中', '置空'],
    ],
    result: {
      value: '元素王座 · BICHON',
      note: '✓ 含「王座」',
      tone: 'jade',
    },
  },
};

const booleanParseSpecs: Record<string, ParseSpec> = {
  包含: {
    desc: '文本里出现该词即为真。',
    example: '复活中',
    fields: [['值', '复活中']],
    result: { value: '真', note: '包含「复活中」 · ✓ 判为真', tone: 'jade' },
  },
  等于: {
    desc: '整段文本相等才为真。',
    example: '复活中',
    fields: [['值', '复活中']],
    result: { value: '真', note: '等于「复活中」 · ✓ 判为真', tone: 'jade' },
  },
  正则: {
    desc: '命中正则即为真。',
    example: '复活中 03s',
    fields: [['值', '复活中\\s*\\d+s']],
    result: { value: '真', note: '正则命中 · ✓ 判为真', tone: 'jade' },
  },
  非空: {
    desc: '区域里有字即为真。',
    example: '复活中',
    fields: [['值', '—']],
    result: { value: '真', note: '非空 · ✓ 判为真', tone: 'jade' },
  },
};

const parseOptionNotes: Record<string, string> = {
  分段取值: '按分隔符切段取一段',
  正则提取: '用捕获组抠出目标',
  第几个数字: '数第 N 个数字',
  整段文本: '整段保留，去空白与前后缀',
  关键词匹配: '含关键词才取整段',
  包含: '文本里出现该词即为真',
  等于: '整段文本相等才为真',
  正则: '命中正则即为真',
  非空: '区域里有字即为真',
};

function ParseDropdown({
  label,
  options,
  value,
  onChange,
  trigger,
}: {
  label: string;
  options: readonly string[];
  value: string;
  onChange: (value: string) => void;
  trigger: ReactElement;
}) {
  const [open, setOpen] = useState(false);
  return (
    <Popover.Root
      open={open}
      onOpenChange={(details) => setOpen(details.open)}
      positioning={{
        placement: 'bottom-start',
        offset: { mainAxis: 7, crossAxis: 0 },
      }}
    >
      <Popover.Trigger asChild>{trigger}</Popover.Trigger>
      <Portal>
        <Popover.Positioner>
          <Popover.Content
            width="240px"
            p="4px 0"
            bg="panelHi"
            borderWidth="1px"
            borderColor="goldDim"
            borderRadius="0"
            boxShadow="0 12px 32px rgba(0, 0, 0, 0.45)"
            zIndex="1600"
          >
            <Box role="listbox" aria-label={label}>
              {options.map((option) => {
                const selected = option === value;
                return (
                  <chakra.button
                    key={option}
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
                      onChange(option);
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
                        {option}
                      </Text>
                      <Text
                        fontSize="8.5px"
                        lineHeight="12px"
                        color="textFaint"
                      >
                        {parseOptionNotes[option]}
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
                切换后卡内参数随之变化
              </Text>
            </Flex>
          </Popover.Content>
        </Popover.Positioner>
      </Portal>
    </Popover.Root>
  );
}

function ParseTextField({
  label,
  value,
  onChange,
  disabled = false,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
}) {
  return (
    <Flex align="center" gap="10px" height="23px">
      <Text width="64px" flexShrink={0} fontSize="11px" color="textFaint">
        {label}
      </Text>
      <chakra.input
        aria-label={label}
        value={value}
        disabled={disabled}
        onChange={(event) => onChange(event.currentTarget.value)}
        flex="1"
        minW="0"
        height="23px"
        bg="panel"
        borderWidth="1px"
        borderColor="line"
        borderRadius="0"
        px="9px"
        fontFamily="mono"
        fontSize="11px"
        color="textMain"
        _disabled={{ color: 'textFaint' }}
        _focusVisible={{ outline: '1px solid', outlineColor: 'goldDim' }}
      />
    </Flex>
  );
}

function ParseNumberField({
  label,
  value,
  onChange,
  min = 0,
}: {
  label: string;
  value: number;
  onChange: (value: number) => void;
  min?: number;
}) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  return (
    <Flex align="center" gap="10px" height="23px">
      <Text width="64px" flexShrink={0} fontSize="11px" color="textFaint">
        {label}
      </Text>
      <chakra.input
        aria-label={label}
        value={text}
        inputMode="numeric"
        onChange={(event) => {
          const raw = event.currentTarget.value;
          setText(raw);
          const next = Number(raw);
          if (raw !== '' && Number.isFinite(next) && next >= min) {
            onChange(next);
          }
        }}
        onBlur={() => {
          const next = Number(text);
          if (text === '' || !Number.isFinite(next) || next < min) {
            setText(String(value));
          }
        }}
        flex="1"
        minW="0"
        height="23px"
        bg="panel"
        borderWidth="1px"
        borderColor="line"
        borderRadius="0"
        px="9px"
        fontFamily="mono"
        fontSize="11px"
        color="textMain"
        _focusVisible={{ outline: '1px solid', outlineColor: 'goldDim' }}
      />
    </Flex>
  );
}

function ParseSwitchRow({
  label,
  checked,
  onChange,
  hint,
}: {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  hint?: string;
}) {
  return (
    <Flex align="center" gap="10px" height="23px">
      <Text width="64px" flexShrink={0} fontSize="11px" color="textFaint">
        {label}
      </Text>
      <Switch checked={checked} onChange={onChange} label={label} />
      {hint ? (
        <Text fontSize="10px" color="textFaint">
          {hint}
        </Text>
      ) : null}
    </Flex>
  );
}

function ParseTestRow({
  value,
  placeholder,
  onChange,
  onRefresh,
  disabled = false,
}: {
  value: string;
  placeholder: string;
  onChange: (value: string) => void;
  onRefresh: () => void;
  disabled?: boolean;
}) {
  return (
    <Flex align="center" gap="10px" height="23px">
      <Text width="64px" flexShrink={0} fontSize="11px" color="textFaint">
        测试值
      </Text>
      <Flex
        flex="1"
        minW="0"
        height="23px"
        bg="panel"
        borderWidth="1px"
        borderColor="goldDim"
        px="9px"
        align="center"
        gap="8px"
      >
        <chakra.input
          aria-label="测试值"
          value={value}
          placeholder={placeholder}
          disabled={disabled}
          onChange={(event) => onChange(event.currentTarget.value)}
          flex="1"
          minW="0"
          height="full"
          bg="transparent"
          border="none"
          p="0"
          fontFamily="mono"
          fontSize="11px"
          color="textMain"
          _disabled={{ color: 'textFaint' }}
          _focusVisible={{ outline: 'none' }}
        />
        <chakra.button
          type="button"
          aria-label="取当前识别"
          disabled={disabled}
          onClick={onRefresh}
          bg="transparent"
          border="none"
          p="0"
          fontSize="10px"
          color={disabled ? 'textFaint' : 'gold'}
          flexShrink={0}
          cursor={disabled ? 'default' : 'pointer'}
        >
          {disabled ? '识别中…' : '取当前识别'}
        </chakra.button>
      </Flex>
    </Flex>
  );
}

function ParseResultRow({ result }: { result: ParseSpec['result'] }) {
  return (
    <Flex
      align="center"
      gap="8px"
      minH="29px"
      bg="panel"
      borderWidth="1px"
      borderColor="lineSoft"
      p="7px 10px"
    >
      <Text fontSize="10px" lineHeight="13px" color="textFaint">
        得到
      </Text>
      <MonoText fontSize="11px" lineHeight="15px" color={result.tone}>
        {result.value}
      </MonoText>
      <Box flex="1" />
      <Text
        fontSize="10px"
        lineHeight="13px"
        color={result.tone}
        textAlign="right"
      >
        {result.note}
      </Text>
    </Flex>
  );
}

type BooleanDraft = Extract<RecognitionDraft, { dataType: 'boolean' }>;

function templatePreviewUrl(bytes: number[]): string | undefined {
  if (bytes.length === 0 || typeof URL.createObjectURL !== 'function') {
    return undefined;
  }
  return URL.createObjectURL(
    new Blob([new Uint8Array(bytes)], { type: 'image/png' }),
  );
}

const templateColorSwatches = [
  '#000000',
  '#FFFFFF',
  '#E8C15A',
  '#78B492',
  '#D94F4F',
  '#4F8FD9',
] as const;

function templateColor(value: string | undefined) {
  try {
    return parseColor(value ?? '#78B492');
  } catch {
    return parseColor('#78B492');
  }
}

function TemplateMatchCard({
  draft,
  testResult,
  testError,
  onChange,
  onToast,
}: {
  draft: BooleanDraft;
  testResult?: RecognitionTestResult;
  testError?: string;
  onChange: (draft: RecognitionDraft) => void;
  onToast: (message: string) => void;
}) {
  const method = draft.method;
  const [preview, setPreview] = useState<string | undefined>(undefined);
  const [uploading, setUploading] = useState(false);
  useEffect(() => {
    const name = method?.kind === 'templateMatch' ? method.templateImage : '';
    if (!name || !isTauriWindow()) {
      setPreview(undefined);
      return;
    }
    let cancelled = false;
    let url: string | undefined;
    void (async () => {
      try {
        const bytes = await planApi.readTemplateImage(name);
        if (cancelled) return;
        url = templatePreviewUrl(bytes);
        setPreview(url);
      } catch {
        if (!cancelled) setPreview(undefined);
      }
    })();
    return () => {
      cancelled = true;
      if (url && typeof URL.revokeObjectURL === 'function') {
        URL.revokeObjectURL(url);
      }
    };
  }, [method?.kind === 'templateMatch' ? method.templateImage : '']);
  const colorStateRef = useRef({
    draft,
    method,
    colorFallback:
      method?.kind === 'templateMatch' ? method.colorFallback : null,
    onChange,
    onToast,
  });
  colorStateRef.current = {
    draft,
    method,
    colorFallback:
      method?.kind === 'templateMatch' ? method.colorFallback : null,
    onChange,
    onToast,
  };
  useEffect(() => {
    if (!isTauriWindow()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        const { listen } = await import('@tauri-apps/api/event');
        const off = await listen<ColorPickResult>(
          COLOR_PICK_RESULT_EVENT,
          (event) => {
            const latest = colorStateRef.current;
            const payload = event.payload;
            if (payload.error) {
              latest.onToast(payload.error);
              return;
            }
            if (
              !payload.color ||
              !latest.colorFallback ||
              latest.method?.kind !== 'templateMatch'
            ) {
              return;
            }
            latest.onChange({
              ...latest.draft,
              method: {
                ...latest.method,
                colorFallback: {
                  ...latest.colorFallback,
                  targetColor: payload.color,
                },
              },
            });
            latest.onToast(`已吸取颜色 ${payload.color}，保存规则后生效`);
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
  }, []);
  if (method?.kind !== 'templateMatch') return null;
  const threshold = method.similarityThreshold;
  const colorFallback = method.colorFallback;
  const update = (next: BooleanRecognitionMethod) =>
    onChange({ ...draft, method: next });

  const uploadTemplate = async () => {
    if (!isTauriWindow()) {
      onToast('预览环境无法选择模板图');
      return;
    }
    setUploading(true);
    try {
      const info = await planApi.chooseTemplateImage();
      if (!info) return;
      update({ ...method, templateImage: info.name });
      onToast(`已上传模板图：${info.name}`);
    } catch (cause) {
      onToast(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setUploading(false);
    }
  };

  const pickScreenColor = async () => {
    if (isTauriWindow()) {
      onToast('正在打开屏幕取色叠层…');
      const opened = await Promise.race([
        openColorPickOverlay(),
        new Promise<boolean>((resolve) =>
          window.setTimeout(() => resolve(false), 4000),
        ),
      ]);
      if (opened) return;
      onToast('取色叠层打开失败，尝试系统吸管');
    }
    const ctor = (
      window as unknown as {
        EyeDropper?: new () => {
          open(): Promise<{ sRGBHex: string }>;
        };
      }
    ).EyeDropper;
    if (ctor) {
      try {
        const result = await new ctor().open();
        changeColor(result.sRGBHex);
        return;
      } catch (cause) {
        const name = cause instanceof DOMException ? cause.name : String(cause);
        if (name === 'AbortError') return;
        onToast('系统吸管不可用');
      }
      return;
    }
    onToast('当前环境不支持屏幕取色');
  };

  const changeColor = (value: string) => {
    if (!colorFallback) return;
    const normalized = `#${value.replace(/^#/, '').slice(0, 6).toUpperCase()}`;
    update({
      ...method,
      colorFallback: { ...colorFallback, targetColor: normalized },
    });
  };
  return (
    <Box bg="ink" borderWidth="1px" borderColor="line" flexShrink={0}>
      <Flex
        align="center"
        gap="10px"
        height="40px"
        px="14px"
        borderBottomWidth="1px"
        borderColor="lineSoft"
      >
        <Text fontSize="12.5px" color="textMain">
          模板匹配
        </Text>
        <Tag tone="gold">布尔</Tag>
        <Box flex="1" />
        <Text fontSize="9px" color="textFaint">
          相似度 ≥ {threshold} 判为命中
        </Text>
      </Flex>
      <Flex direction="column" gap="9px" p="12px">
        <Flex
          align="center"
          gap="12px"
          minH="60px"
          px="10px"
          py="8px"
          borderWidth="1px"
          borderColor="goldDim"
        >
          <Flex
            boxSize="44px"
            bg="panelHi"
            borderWidth="1px"
            borderColor="line"
            align="center"
            justify="center"
            overflow="hidden"
          >
            {preview ? (
              <chakra.img
                src={preview}
                alt="模板图预览"
                width="100%"
                height="100%"
                objectFit="cover"
              />
            ) : (
              <Scan size={20} color="var(--chakra-colors-gold)" />
            )}
          </Flex>
          <Box
            flex="1"
            minW="0"
            display="flex"
            flexDirection="column"
            gap="3px"
          >
            <MonoText fontSize="10px" lineHeight="13px" color="textMain">
              {method.templateImage || '未上传模板图'}
            </MonoText>
            <Text fontSize="8.5px" lineHeight="12px" color="textFaint">
              {draft.roi
                ? `${draft.roi.width} × ${draft.roi.height}`
                : '未圈选'}{' '}
              · {method.templateImage ? '已上传' : '待上传'} · 拖入可替换
            </Text>
          </Box>
          <KButton
            size="xs"
            disabled={uploading}
            onClick={() => void uploadTemplate()}
          >
            {uploading ? '导入中…' : '替换模板'}
          </KButton>
        </Flex>
        <Flex align="center" gap="10px" height="23px">
          <ParseNumberField
            label="相似度阈值"
            value={threshold}
            onChange={(value) =>
              update({ ...method, similarityThreshold: value })
            }
          />
          <Text fontSize="8.5px" lineHeight="12px" color="textFaint">
            低于阈值视为未命中
          </Text>
        </Flex>
        <Flex align="center" gap="8px" height="22px">
          <Text fontSize="9.5px" color="textFaint">
            颜色取值（可选）
          </Text>
          <Tag tone="gold" px="6px" py="1px" fontSize="8px">
            {colorFallback ? '已启用' : '未启用'}
          </Tag>
          <Box flex="1" />
          <Text fontSize="8.5px" lineHeight="12px" color="textFaint">
            模板相似度不足时，在整个 ROI 内做颜色确认
          </Text>
          <Switch
            checked={Boolean(colorFallback)}
            onChange={(checked) =>
              update({
                ...method,
                colorFallback: checked
                  ? (colorFallback ?? {
                      targetColor: '#78B492',
                      tolerance: 12,
                      minPixelRatio: 0,
                    })
                  : null,
              })
            }
            label="颜色确认"
          />
        </Flex>
        <Flex gap="9px">
          <Flex
            flex="1"
            minW="0"
            direction="column"
            gap="3px"
            bg="panel"
            borderWidth="1px"
            borderColor="line"
            p="6px 9px"
          >
            <Text fontSize="8.5px" lineHeight="12px" color="textFaint">
              扫描范围
            </Text>
            <Text fontSize="9.5px" lineHeight="14px" color="textMain">
              整个 ROI ·{' '}
              {colorFallback
                ? colorFallback.minPixelRatio > 0
                  ? `命中像素至少 ${(colorFallback.minPixelRatio * 100).toFixed(1)}%`
                  : '任意命中像素即可'
                : '未启用'}
            </Text>
          </Flex>
          <Flex
            flex="1"
            minW="0"
            gap="8px"
            bg="panel"
            borderWidth="1px"
            borderColor="line"
            p="6px 9px"
          >
            {colorFallback ? (
              <ColorPicker.Root
                value={templateColor(colorFallback.targetColor)}
                onValueChange={(details) =>
                  changeColor(details.value.toString('hex'))
                }
                closeOnSelect
                size="xs"
              >
                <ColorPicker.HiddenInput />
                <ColorPicker.Control>
                  <ColorPicker.Trigger asChild>
                    <chakra.button
                      type="button"
                      aria-label="选择颜色"
                      boxSize="16px"
                      bg={colorFallback.targetColor}
                      borderWidth="1px"
                      borderColor="lineSoft"
                      flexShrink={0}
                      mt="6px"
                      cursor="pointer"
                    />
                  </ColorPicker.Trigger>
                </ColorPicker.Control>
                <Portal>
                  <ColorPicker.Positioner>
                    <ColorPicker.Content
                      width="220px"
                      p="10px"
                      bg="panelHi"
                      borderWidth="1px"
                      borderColor="goldDim"
                      borderRadius="0"
                      boxShadow="0 12px 32px rgba(0, 0, 0, 0.45)"
                      zIndex="1700"
                    >
                      <ColorPicker.Area />
                      <Flex mt="8px" align="center" gap="8px">
                        <chakra.button
                          type="button"
                          aria-label="屏幕取色"
                          display="flex"
                          alignItems="center"
                          justifyContent="center"
                          boxSize="26px"
                          borderWidth="1px"
                          borderColor="goldDim"
                          bg="transparent"
                          cursor="pointer"
                          _hover={{ bg: 'ink' }}
                          onClick={() => void pickScreenColor()}
                        >
                          <Pipette
                            size={13}
                            color="var(--chakra-colors-gold)"
                          />
                        </chakra.button>
                        <ColorPicker.ValueText fontSize="9px" />
                      </Flex>
                      <ColorPicker.Sliders />
                      <ColorPicker.SwatchGroup mt="8px">
                        {templateColorSwatches.map((swatch) => (
                          <ColorPicker.SwatchTrigger
                            key={swatch}
                            value={swatch}
                            aria-label={`颜色 ${swatch}`}
                          >
                            <ColorPicker.Swatch
                              value={swatch}
                              boxSize="16px"
                              borderWidth="1px"
                              borderColor="lineSoft"
                            >
                              <ColorPicker.SwatchIndicator />
                            </ColorPicker.Swatch>
                          </ColorPicker.SwatchTrigger>
                        ))}
                      </ColorPicker.SwatchGroup>
                    </ColorPicker.Content>
                  </ColorPicker.Positioner>
                </Portal>
              </ColorPicker.Root>
            ) : (
              <chakra.button
                type="button"
                aria-label="选择颜色"
                boxSize="16px"
                bg="jade"
                borderWidth="1px"
                borderColor="lineSoft"
                flexShrink={0}
                mt="6px"
                cursor="not-allowed"
                opacity={0.5}
                disabled
              />
            )}
            <Box minW="0" display="flex" flexDirection="column" gap="3px">
              <Text fontSize="8.5px" lineHeight="12px" color="textFaint">
                目标色 · 容差 ±{colorFallback?.tolerance ?? '—'}
              </Text>
              <MonoText fontSize="9.5px" lineHeight="14px" color="textMain">
                {colorFallback?.targetColor ?? '未配置'}
              </MonoText>
            </Box>
          </Flex>
        </Flex>
        <ParseResultRow
          result={
            testError
              ? { value: '识别失败', note: testError, tone: 'red' }
              : testResult
                ? {
                    value: testResult.value || '未命中',
                    note: `${testResult.parsedText || '—'} · 阈值 ${threshold}`,
                    tone: testResult.matched ? 'jade' : 'amber',
                  }
                : method.templateImage
                  ? {
                      value: '未测试',
                      note: '点击「测试识别」运行模板匹配',
                      tone: 'amber',
                    }
                  : {
                      value: '待上传',
                      note: '请先上传模板图',
                      tone: 'amber',
                    }
          }
        />
      </Flex>
    </Box>
  );
}

const numberParseLabels: Record<NumberParseRule['method'], string> = {
  segment: '分段取值',
  regex: '正则提取',
  nthNumber: '第几个数字',
  wholeText: '整段文本',
};

const textParseLabels: Record<TextParseRule['method'], string> = {
  whole: '整段文本',
  regex: '正则提取',
  segment: '分段取值',
  keyword: '关键词匹配',
};

const booleanConditionLabels: Record<BooleanParseRule['condition'], string> = {
  contains: '包含',
  equals: '等于',
  regex: '正则',
  notEmpty: '非空',
};

const numberMethodByLabel: Record<string, NumberParseRule['method']> = {
  分段取值: 'segment',
  正则提取: 'regex',
  第几个数字: 'nthNumber',
  整段文本: 'wholeText',
};

const textMethodByLabel: Record<string, TextParseRule['method']> = {
  整段文本: 'whole',
  正则提取: 'regex',
  分段取值: 'segment',
  关键词匹配: 'keyword',
};

const booleanConditionByLabel: Record<string, BooleanParseRule['condition']> = {
  包含: 'contains',
  等于: 'equals',
  正则: 'regex',
  非空: 'notEmpty',
};

type NumberDraft = Extract<RecognitionDraft, { dataType: 'number' }>;
type TextDraft = Extract<RecognitionDraft, { dataType: 'text' }>;

function NumberParseFields({
  draft,
  onChange,
}: {
  draft: NumberDraft;
  onChange: (draft: RecognitionDraft) => void;
}) {
  const parse = draft.parse;
  if (!parse) return null;
  const update = (next: NumberParseRule) => onChange({ ...draft, parse: next });
  switch (parse.method) {
    case 'segment':
      return (
        <>
          <ParseTextField
            label="分隔符"
            value={parse.delimiter}
            onChange={(delimiter) => update({ ...parse, delimiter })}
          />
          <ParseNumberField
            label="段序"
            value={parse.segment}
            min={1}
            onChange={(segment) => update({ ...parse, segment })}
          />
          <ParseTextField
            label="去前缀"
            value={parse.stripPrefix ?? ''}
            onChange={(value) =>
              update({ ...parse, stripPrefix: value === '' ? null : value })
            }
          />
        </>
      );
    case 'regex':
      return (
        <>
          <ParseTextField
            label="正则"
            value={parse.pattern}
            onChange={(pattern) => update({ ...parse, pattern })}
          />
          <ParseNumberField
            label="捕获组"
            value={parse.captureGroup}
            onChange={(captureGroup) => update({ ...parse, captureGroup })}
          />
          <ParseSwitchRow
            label="去千分位"
            checked={parse.stripThousands}
            onChange={(stripThousands) => update({ ...parse, stripThousands })}
          />
        </>
      );
    case 'nthNumber':
      return (
        <>
          <ParseNumberField
            label="序位"
            value={parse.index}
            min={1}
            onChange={(index) => update({ ...parse, index })}
          />
          <ParseSwitchRow
            label="忽略小数"
            checked={parse.ignoreDecimals}
            onChange={(ignoreDecimals) => update({ ...parse, ignoreDecimals })}
          />
          <ParseSwitchRow
            label="忽略千分位"
            checked={parse.ignoreThousands}
            onChange={(ignoreThousands) =>
              update({ ...parse, ignoreThousands })
            }
          />
        </>
      );
    case 'wholeText':
      return (
        <>
          <ParseSwitchRow
            label="保留"
            checked={parse.digitsOnly}
            onChange={(digitsOnly) => update({ ...parse, digitsOnly })}
            hint="仅数字"
          />
          <ParseNumberField
            label="小数位"
            value={parse.decimals}
            onChange={(decimals) => update({ ...parse, decimals })}
          />
          <ParseSwitchRow
            label="空值时"
            checked={parse.keepLastOnEmpty}
            onChange={(keepLastOnEmpty) =>
              update({ ...parse, keepLastOnEmpty })
            }
            hint="沿用上次"
          />
        </>
      );
  }
}

function TextParseFields({
  draft,
  onChange,
}: {
  draft: TextDraft;
  onChange: (draft: RecognitionDraft) => void;
}) {
  const parse = draft.parse;
  if (!parse) return null;
  const update = (next: TextParseRule) => onChange({ ...draft, parse: next });
  switch (parse.method) {
    case 'whole':
      return (
        <>
          <ParseSwitchRow
            label="去空白"
            checked={parse.trim}
            onChange={(trim) => update({ ...parse, trim })}
          />
          <ParseTextField
            label="去前后缀"
            value={parse.stripWrapper ?? ''}
            onChange={(value) =>
              update({ ...parse, stripWrapper: value === '' ? null : value })
            }
          />
          <ParseTextField
            label="输出长度"
            value={parse.maxChars == null ? '' : String(parse.maxChars)}
            onChange={(value) => {
              const next = Number(value);
              update({
                ...parse,
                maxChars: value === '' || !Number.isFinite(next) ? null : next,
              });
            }}
          />
        </>
      );
    case 'regex':
      return (
        <>
          <ParseTextField
            label="正则"
            value={parse.pattern}
            onChange={(pattern) => update({ ...parse, pattern })}
          />
          <ParseNumberField
            label="捕获组"
            value={parse.captureGroup}
            onChange={(captureGroup) => update({ ...parse, captureGroup })}
          />
          <ParseSwitchRow
            label="去空白"
            checked={parse.trim}
            onChange={(trim) => update({ ...parse, trim })}
          />
        </>
      );
    case 'segment':
      return (
        <>
          <ParseTextField
            label="分隔符"
            value={parse.delimiter}
            onChange={(delimiter) => update({ ...parse, delimiter })}
          />
          <ParseNumberField
            label="段序"
            value={parse.segment}
            min={1}
            onChange={(segment) => update({ ...parse, segment })}
          />
          <ParseSwitchRow
            label="去空白"
            checked={parse.trim}
            onChange={(trim) => update({ ...parse, trim })}
          />
        </>
      );
    case 'keyword':
      return (
        <>
          <ParseTextField
            label="关键词"
            value={parse.keyword}
            onChange={(keyword) => update({ ...parse, keyword })}
          />
          <ParseSwitchRow
            label="命中时"
            checked={parse.keepWholeOnHit}
            onChange={(keepWholeOnHit) => update({ ...parse, keepWholeOnHit })}
            hint="取整段"
          />
          <ParseSwitchRow
            label="未命中"
            checked={parse.emptyOnMiss}
            onChange={(emptyOnMiss) => update({ ...parse, emptyOnMiss })}
            hint="置空"
          />
        </>
      );
  }
}

function BooleanParseFields({
  draft,
  onChange,
}: {
  draft: BooleanDraft;
  onChange: (draft: RecognitionDraft) => void;
}) {
  const method = draft.method;
  if (method?.kind !== 'ocr') return null;
  const parse = method.parse;
  const condition = booleanConditionLabels[parse.condition];
  const update = (next: BooleanParseRule) =>
    onChange({ ...draft, method: { kind: 'ocr', parse: next } });

  return (
    <>
      <Flex align="center" gap="10px" height="23px">
        <Text width="64px" flexShrink={0} fontSize="9.5px" color="textFaint">
          条件
        </Text>
        <Flex flex="1" minW="0">
          <ParseDropdown
            label="解析条件"
            options={parseOptionsByType.boolean}
            value={condition}
            onChange={(label) => {
              const next = booleanConditionByLabel[label];
              if (next) update(booleanParseFor(next));
            }}
            trigger={
              <chakra.button
                type="button"
                aria-label={`条件：${condition}`}
                display="flex"
                alignItems="center"
                justifyContent="space-between"
                width="full"
                height="23px"
                px="9px"
                bg="panel"
                borderWidth="1px"
                borderColor="line"
                cursor="pointer"
              >
                <MonoText fontSize="10px" color="textMain">
                  {condition}
                </MonoText>
                <ChevronDown size={10} color="var(--chakra-colors-gold)" />
              </chakra.button>
            }
          />
        </Flex>
      </Flex>
      {parse.condition === 'notEmpty' ? (
        <ParseTextField
          label="值"
          value="—"
          onChange={() => undefined}
          disabled
        />
      ) : (
        <ParseTextField
          label="值"
          value={parse.condition === 'regex' ? parse.pattern : parse.value}
          onChange={(value) => {
            if (parse.condition === 'regex') {
              update({ ...parse, pattern: value });
            } else {
              update({ ...parse, value });
            }
          }}
        />
      )}
    </>
  );
}

function ParseMethodPrompt({
  item,
  message,
}: {
  item: RecognitionItemRow;
  message: string;
}) {
  return (
    <Box bg="ink" borderWidth="1px" borderColor="line" flexShrink={0}>
      <Flex
        align="center"
        gap="10px"
        height="40px"
        px="14px"
        borderBottomWidth="1px"
        borderColor="lineSoft"
      >
        <Text fontSize="12.5px" color="textMain">
          解析方式
        </Text>
        <Tag tone="gold">{typeLabel[item.type]}</Tag>
      </Flex>
      <Flex p="12px">
        <Text fontSize="9.5px" color="textFaint" lineHeight="1.5">
          {message}
        </Text>
      </Flex>
    </Box>
  );
}

function ParseMethodChooser({
  item,
  draft,
  onChange,
}: {
  item: RecognitionItemRow;
  draft: NumberDraft | TextDraft;
  onChange: (draft: RecognitionDraft) => void;
}) {
  const options = parseOptionsByType[item.type];
  return (
    <Box bg="ink" borderWidth="1px" borderColor="line" flexShrink={0}>
      <Flex
        align="center"
        gap="10px"
        height="40px"
        px="14px"
        borderBottomWidth="1px"
        borderColor="lineSoft"
      >
        <ParseDropdown
          label="解析方式"
          options={options}
          value="未选择"
          onChange={(label) => {
            if (draft.dataType === 'number') {
              const method = numberMethodByLabel[label];
              if (method) onChange({ ...draft, parse: numberParseFor(method) });
            } else {
              const method = textMethodByLabel[label];
              if (method) onChange({ ...draft, parse: textParseFor(method) });
            }
          }}
          trigger={
            <chakra.button
              type="button"
              aria-label="解析方式：未选择"
              display="flex"
              alignItems="center"
              gap="10px"
              bg="transparent"
              border="none"
              p="0"
              color="textMain"
              fontSize="12.5px"
              cursor="pointer"
              _focusVisible={{ outline: '1px solid', outlineColor: 'gold' }}
            >
              未选择
              <ChevronDown size={11} color="var(--chakra-colors-gold)" />
            </chakra.button>
          }
        />
        <Tag tone="gold">{typeLabel[item.type]}</Tag>
      </Flex>
      <Flex p="12px">
        <Text fontSize="9.5px" color="textFaint" lineHeight="1.5">
          请选择解析方式后填写参数。
        </Text>
      </Flex>
    </Box>
  );
}

function ParseCard({
  item,
  draft,
  result,
  testValue,
  testError,
  testing = false,
  onChange,
  onTestValueChange,
  onRefreshTest,
  onToast,
}: {
  item: RecognitionItemRow;
  draft: RecognitionDraft;
  result?: RecognitionTestResult;
  testValue: string;
  testError?: string;
  testing?: boolean;
  onChange: (draft: RecognitionDraft) => void;
  onTestValueChange: (value: string) => void;
  onRefreshTest: () => void;
  onToast: (message: string) => void;
}) {
  if (draft.dataType === 'boolean') {
    if (!draft.method) {
      return (
        <ParseMethodPrompt
          item={item}
          message="请先选择识别方式（OCR 或模板匹配）。"
        />
      );
    }
    if (draft.method.kind === 'templateMatch') {
      return (
        <TemplateMatchCard
          draft={draft}
          testResult={result}
          testError={testError}
          onChange={onChange}
          onToast={onToast}
        />
      );
    }
  } else if (!draft.parse) {
    return <ParseMethodChooser item={item} draft={draft} onChange={onChange} />;
  }

  const options: readonly string[] = parseOptionsByType[item.type];
  let label: string;
  let spec: ParseSpec;
  if (draft.dataType === 'number') {
    if (!draft.parse) return null;
    label = numberParseLabels[draft.parse.method];
    spec = numericParseSpecs[label] ?? numericParseSpecs.分段取值;
  } else if (draft.dataType === 'text') {
    if (!draft.parse) return null;
    label = textParseLabels[draft.parse.method];
    spec = textParseSpecs[label] ?? textParseSpecs.整段文本;
  } else {
    if (draft.method?.kind !== 'ocr') return null;
    label = booleanConditionLabels[draft.method.parse.condition];
    spec = booleanParseSpecs[label] ?? booleanParseSpecs.包含;
  }

  return (
    <Box bg="ink" borderWidth="1px" borderColor="line" flexShrink={0}>
      <Flex
        align="center"
        gap="10px"
        height="40px"
        px="14px"
        borderBottomWidth="1px"
        borderColor="lineSoft"
      >
        {draft.dataType === 'boolean' ? (
          <Text fontSize="12.5px" color="textMain">
            判为真
          </Text>
        ) : (
          <ParseDropdown
            label="解析方式"
            options={options}
            value={label}
            onChange={(nextLabel) => {
              if (draft.dataType === 'number') {
                const method = numberMethodByLabel[nextLabel];
                if (method)
                  onChange({ ...draft, parse: numberParseFor(method) });
              } else if (draft.dataType === 'text') {
                const method = textMethodByLabel[nextLabel];
                if (method) onChange({ ...draft, parse: textParseFor(method) });
              }
            }}
            trigger={
              <chakra.button
                type="button"
                aria-label={`解析方式：${label}`}
                display="flex"
                alignItems="center"
                gap="10px"
                bg="transparent"
                border="none"
                p="0"
                color="textMain"
                fontSize="12.5px"
                cursor="pointer"
                _focusVisible={{ outline: '1px solid', outlineColor: 'gold' }}
              >
                {label}
                <ChevronDown size={11} color="var(--chakra-colors-gold)" />
              </chakra.button>
            }
          />
        )}
        <Tag tone="gold">{typeLabel[item.type]}</Tag>
        <Box flex="1" />
        <MonoText fontSize="9px" color="textFaint">
          {spec.example}
        </MonoText>
      </Flex>
      <Flex
        key={`${draft.dataType}-${label}`}
        direction="column"
        gap="12px"
        p="12px"
      >
        <Text fontSize="9.5px" color="textFaint" lineHeight="1.5">
          {spec.desc}
        </Text>
        {draft.dataType === 'number' ? (
          <NumberParseFields draft={draft} onChange={onChange} />
        ) : null}
        {draft.dataType === 'text' ? (
          <TextParseFields draft={draft} onChange={onChange} />
        ) : null}
        {draft.dataType === 'boolean' ? (
          <BooleanParseFields draft={draft} onChange={onChange} />
        ) : null}
        <ParseTestRow
          value={testValue}
          placeholder={spec.example}
          onChange={onTestValueChange}
          onRefresh={onRefreshTest}
          disabled={testing}
        />
        <ParseResultRow
          result={
            testError
              ? { value: '识别失败', note: testError, tone: 'red' }
              : result
                ? {
                    value: result.value || '空',
                    note:
                      result.matched == null
                        ? `解析文本：${result.parsedText || '空'} · 原始文本：${result.rawText}`
                        : result.matched
                          ? `判为真 · 解析文本：${result.parsedText || '空'} · 原始文本：${result.rawText}`
                          : `判为假 · 解析文本：${result.parsedText || '空'} · 原始文本：${result.rawText}`,
                    tone: result.matched === false ? 'amber' : 'jade',
                  }
                : {
                    value: '未测试',
                    note: '圈选或点击「取当前识别」后自动解析',
                    tone: 'amber',
                  }
          }
        />
      </Flex>
    </Box>
  );
}

function DetailPanel({
  item,
  draft,
  testResult,
  testValue,
  testError,
  testing = false,
  onDraftChange,
  onTestValueChange,
  onRequestRoi,
  onSave,
  onTest,
  onToast,
}: {
  item: RecognitionItemRow;
  draft: RecognitionDraft;
  testResult?: RecognitionTestResult;
  testValue: string;
  testError?: string;
  testing?: boolean;
  onDraftChange: (draft: RecognitionDraft) => void;
  onTestValueChange: (value: string) => void;
  onRequestRoi: () => void;
  onSave: () => void;
  onTest: () => void;
  onToast: (message: string) => void;
}) {
  return (
    <Flex
      direction="column"
      width={{ base: '100%', md: 'auto', lg: '724px' }}
      flex={{ base: 'none', md: '1', lg: 'none' }}
      minW="0"
      height={{ base: 'auto', lg: '503px' }}
      bg="panel"
      borderWidth="1px"
      borderColor="line"
      flexShrink={0}
      overflow={{ base: 'visible', lg: 'hidden' }}
    >
      <Flex
        align="center"
        gap="10px"
        height="46px"
        px="16px"
        borderBottomWidth="1px"
        borderColor="lineSoft"
        flexShrink={0}
      >
        <Text as="h2" fontSize="15px" fontWeight="600" color="textMain">
          {item.label}
        </Text>
        <Tag>{item.required ? '必录数据项' : '可选数据项'}</Tag>
        <Box flex="1" />
        <Text fontSize="10.5px" color="textFaint">
          来源 · {item.source}
        </Text>
      </Flex>

      <Flex
        direction="column"
        gap="14px"
        p="14px"
        flex="1"
        minH="0"
        overflowY={{ base: 'visible', lg: 'auto' }}
        css={{
          scrollbarWidth: 'none',
          '&::-webkit-scrollbar': { display: 'none' },
        }}
      >
        <Flex align="center" wrap="wrap" gap="8px" minH="24px" flexShrink={0}>
          <Text
            width="56px"
            fontSize="10.5px"
            color="textFaint"
            letterSpacing="0.8px"
          >
            数据类型
          </Text>
          <TypePills active={item.type} />
          <Box flex="1" />
          <Text fontSize="8.5px" color="textFaint">
            由数据项定义，不可修改
          </Text>
        </Flex>
        <Flex align="center" wrap="wrap" gap="8px" minH="24px" flexShrink={0}>
          <Text
            width="56px"
            fontSize="10.5px"
            color="textFaint"
            letterSpacing="0.8px"
          >
            识别方式
          </Text>
          {draft.dataType === 'boolean' ? (
            <>
              <chakra.button
                type="button"
                aria-label="识别方式：OCR"
                aria-pressed={draft.method?.kind === 'ocr'}
                bg="transparent"
                border="none"
                p="0"
                cursor="pointer"
                onClick={() =>
                  onDraftChange({ ...draft, method: booleanMethodFor('ocr') })
                }
              >
                <Tag tone={draft.method?.kind === 'ocr' ? 'gold' : 'neutral'}>
                  OCR
                </Tag>
              </chakra.button>
              <chakra.button
                type="button"
                aria-label="识别方式：模板匹配"
                aria-pressed={draft.method?.kind === 'templateMatch'}
                bg="transparent"
                border="none"
                p="0"
                cursor="pointer"
                onClick={() =>
                  onDraftChange({
                    ...draft,
                    method: booleanMethodFor('templateMatch'),
                  })
                }
              >
                <Tag
                  tone={
                    draft.method?.kind === 'templateMatch' ? 'gold' : 'neutral'
                  }
                >
                  模板匹配
                </Tag>
              </chakra.button>
            </>
          ) : (
            <Tag tone="gold">OCR</Tag>
          )}
        </Flex>
        <Flex
          align="center"
          wrap="wrap"
          gap="10px"
          minH="34px"
          flexShrink={0}
          bg="ink"
          borderWidth="1px"
          borderColor="line"
          px="10px"
        >
          <Text width="56px" fontSize="10.5px" color="textFaint">
            区域 · ROI
          </Text>
          <Crosshair size={11} color="var(--chakra-colors-gold)" />
          <MonoText fontSize="10.5px" color="textMain">
            {draft.roi ? roiLabel(draft.roi) : item.roi}
          </MonoText>
          <Box flex="1" />
          <Text fontSize="10px" color="textFaint">
            仅可叠层圈选 · 存为左上基点
          </Text>
          <KButton
            size="sm"
            variant="primary"
            fontWeight="700"
            onClick={onRequestRoi}
          >
            <Scan size={12} />
            在实例窗口圈选
          </KButton>
        </Flex>
        <ParseCard
          item={item}
          draft={draft}
          result={testResult}
          testValue={testValue}
          testError={testError}
          testing={testing}
          onChange={onDraftChange}
          onTestValueChange={onTestValueChange}
          onRefreshTest={onTest}
          onToast={onToast}
        />
      </Flex>

      <Flex
        align="center"
        gap="8px"
        height="52px"
        px="16px"
        borderTopWidth="1px"
        borderColor="lineSoft"
        flexShrink={0}
        position={{ base: 'fixed', md: 'static' }}
        bottom={{ base: '0', md: 'auto' }}
        left={{ base: '0', md: 'auto' }}
        width={{ base: '100%', md: 'auto' }}
        bg="panel"
        zIndex={{ base: '20', md: 'auto' }}
        boxShadow={{ base: '0 -8px 24px rgba(0, 0, 0, 0.35)', md: 'none' }}
      >
        <KButton size="sm" disabled={testing} onClick={onTest}>
          {testing ? '识别中…' : '测试识别'}
        </KButton>
        <Box flex="1" />
        <KButton size="sm" variant="primary" onClick={onSave}>
          保存规则
        </KButton>
      </Flex>
    </Flex>
  );
}

function TemplateWindowBindingPanel({
  templateName,
  plan,
  plans,
  binding,
  onBindingChange,
  selectedWindowHandle,
  onSelectWindow,
  onSelectPlan,
  onReady,
}: {
  templateName: string;
  plan: Plan;
  plans: Plan[];
  binding: WindowBinding | null;
  onBindingChange: (binding: WindowBinding) => void;
  selectedWindowHandle: string;
  onSelectWindow: (handle: string) => void;
  onSelectPlan: (id: string) => void;
  onReady: () => void;
}) {
  const { pushToast } = useToast();
  const [windowTitle, setWindowTitle] = useState('');
  const scan = useQuery<WindowScanResult>({
    queryKey: ['templateWindowScan', plan.id, binding],
    queryFn: () => planApi.scanWindows(plan.id, binding ?? undefined),
    enabled: Boolean(plan.id && binding?.matchRules.groups.length),
    refetchInterval: 15_000,
  });
  const groups = binding?.matchRules.groups ?? [];
  const matched = scan.data?.matched ?? [];
  const addTitleRule = () => {
    const title = windowTitle.trim();
    if (!plan.id) {
      pushToast(
        plans.length ? '请先选择测试窗口来源方案' : '请先新建进图方案',
        { tone: 'red' },
      );
      return;
    }
    if (!title) {
      pushToast('请输入游戏窗口标题', { tone: 'red' });
      return;
    }
    const base = binding ?? plan.windowBinding;
    if (
      base.matchRules.groups.some((group) =>
        group.conditions.some(
          (condition) =>
            condition.field === 'windowTitle' && condition.value === title,
        ),
      )
    ) {
      pushToast('该窗口标题已添加', { tone: 'red' });
      return;
    }
    onBindingChange({
      ...base,
      gameRoot: null,
      excludedWindowFingerprints: [],
      matchRules: {
        ...base.matchRules,
        secondaryCheck: {
          minWidth: 1,
          minHeight: 1,
          requireVisible: true,
          requireNotMinimized: true,
          requireProcessResponsive: false,
          titleExcludes: [],
        },
        groups: [
          ...base.matchRules.groups,
          {
            id: `temp-${Date.now().toString(36)}`,
            name: title,
            logic: 'and',
            conditions: [
              { field: 'windowTitle', operator: 'contains', value: title },
            ],
          },
        ],
      },
    });
    setWindowTitle('');
    pushToast('已添加临时窗口，本次配置有效');
  };

  return (
    <Flex
      flex="1"
      minW="0"
      minH="0"
      direction="column"
      bg="panel"
      borderWidth="1px"
      borderColor="line"
      overflowY="auto"
    >
      <Flex
        align="center"
        gap="10px"
        minH="48px"
        px="18px"
        borderBottomWidth="1px"
        borderColor="lineSoft"
        flexWrap="wrap"
      >
        <Text fontSize="15px" fontWeight="600" color="textMain">
          临时窗口绑定
        </Text>
        <Text fontSize="11px" color="textSub">
          临时用于地图模板圈选与识别测试
        </Text>
        <Text fontSize="11px" color="gold">
          当前地图模板：{templateName}
        </Text>
        <Box flex="1" />
        <KButton
          size="sm"
          onClick={() => void scan.refetch()}
          disabled={!plan.id || groups.length === 0 || scan.isFetching}
        >
          {scan.isFetching ? '扫描中…' : '重新扫描'}
        </KButton>
      </Flex>
      <Flex direction="column" gap="16px" p={{ base: '14px', lg: '20px' }}>
        <Flex direction="column" gap="6px">
          <chakra.label
            htmlFor="template-test-plan"
            fontSize="12px"
            fontWeight="600"
            color="textMain"
          >
            测试窗口来源方案
          </chakra.label>
          <chakra.select
            id="template-test-plan"
            aria-label="测试窗口来源方案"
            value={plan.id}
            onChange={(event) => onSelectPlan(event.currentTarget.value)}
            bg="inkRaise"
            borderWidth="1px"
            borderColor="line"
            color="textMain"
            fontSize="12px"
            px="10px"
            height="38px"
            maxW="420px"
          >
            <option value="">
              {plans.length === 0 ? '暂无方案' : '请选择测试窗口来源方案'}
            </option>
            {plans.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
          </chakra.select>
          <Text fontSize="11px" color="textFaint">
            这里只借用所选方案的窗口规则寻找游戏窗口，与当前地图模板的名称和归属无关；临时窗口不会修改进图方案。
          </Text>
        </Flex>
        {plan.id ? (
          <>
            <Flex direction="column" gap="8px">
              <Text fontSize="12px" fontWeight="600" color="textMain">
                临时窗口规则 · {groups.length} 组
              </Text>
              {groups.length === 0 ? (
                <Text fontSize="11px" color="amber">
                  尚未选择临时窗口，请先输入窗口标题。
                </Text>
              ) : (
                groups.map((group) => (
                  <Flex
                    key={group.id}
                    align="center"
                    gap="8px"
                    minH="34px"
                    px="10px"
                    bg="inkRaise"
                    borderWidth="1px"
                    borderColor="lineSoft"
                  >
                    <Dot tone="jade" size="5px" />
                    <Text fontSize="11px" color="textMain" truncate>
                      {group.name}
                    </Text>
                    <Text fontSize="10px" color="textFaint" truncate>
                      {group.conditions
                        .map((condition) => condition.value)
                        .join(' · ')}
                    </Text>
                    <KButton
                      size="sm"
                      onClick={() =>
                        onBindingChange({
                          ...binding!,
                          matchRules: {
                            ...binding!.matchRules,
                            groups: groups.filter(
                              (entry) => entry.id !== group.id,
                            ),
                          },
                        })
                      }
                    >
                      移除
                    </KButton>
                  </Flex>
                ))
              )}
            </Flex>
            <Flex direction="column" gap="8px">
              <Text fontSize="12px" fontWeight="600" color="textMain">
                添加临时窗口标题
              </Text>
              <Flex gap="8px" flexWrap="wrap">
                <chakra.input
                  aria-label="游戏窗口标题"
                  value={windowTitle}
                  onChange={(event) =>
                    setWindowTitle(event.currentTarget.value)
                  }
                  onKeyDown={(event) => {
                    if (event.key === 'Enter') addTitleRule();
                  }}
                  placeholder="输入游戏窗口标题中的文字"
                  bg="inkRaise"
                  borderWidth="1px"
                  borderColor="line"
                  color="textMain"
                  fontSize="12px"
                  px="10px"
                  height="38px"
                  flex="1"
                  minW="180px"
                />
                <KButton size="md" variant="primary" onClick={addTitleRule}>
                  添加临时窗口
                </KButton>
                {plan.windowBinding?.matchRules.groups.length ? (
                  <KButton
                    size="md"
                    onClick={() =>
                      onBindingChange(structuredClone(plan.windowBinding))
                    }
                  >
                    使用方案窗口
                  </KButton>
                ) : null}
              </Flex>
            </Flex>
            <Flex direction="column" gap="8px">
              <Text fontSize="12px" fontWeight="600" color="textMain">
                命中的游戏窗口 · {matched.length} 个
              </Text>
              {scan.isError ? (
                <Text fontSize="11px" color="red">
                  扫描失败：{String(scan.error)}
                </Text>
              ) : null}
              {matched.length === 0 ? (
                <Text fontSize="11px" color="textFaint">
                  {scan.isFetching
                    ? '正在扫描…'
                    : '当前没有命中窗口。请启动游戏或检查匹配规则。'}
                </Text>
              ) : (
                matched.map((window) => (
                  <Flex
                    key={window.fingerprint}
                    align="center"
                    gap="8px"
                    minH="38px"
                    px="10px"
                    bg={
                      selectedWindowHandle === window.handle
                        ? 'jadeWash'
                        : 'inkRaise'
                    }
                    borderWidth="1px"
                    borderColor={
                      selectedWindowHandle === window.handle
                        ? 'jade'
                        : 'lineSoft'
                    }
                  >
                    <Dot tone="jade" size="5px" />
                    <Text
                      fontSize="11px"
                      color="textMain"
                      flex="1"
                      minW="0"
                      truncate
                    >
                      {window.title}
                    </Text>
                    <Text fontSize="10px" color="textFaint" flexShrink={0}>
                      {window.width} × {window.height}
                    </Text>
                    <KButton
                      size="sm"
                      onClick={() => onSelectWindow(window.handle)}
                    >
                      {selectedWindowHandle === window.handle
                        ? '当前使用'
                        : '用于圈选/测试'}
                    </KButton>
                  </Flex>
                ))
              )}
            </Flex>
            {groups.length > 0 ? (
              <Flex justify="flex-end">
                <KButton size="md" variant="primary" onClick={onReady}>
                  继续配置识别项 →
                </KButton>
              </Flex>
            ) : null}
          </>
        ) : (
          <Text fontSize="12px" color="amber">
            {plans.length === 0
              ? '请先新建进图方案，再选择识别测试窗口。'
              : '请先选择测试窗口来源方案，再配置临时窗口。'}
          </Text>
        )}
      </Flex>
    </Flex>
  );
}

export function TemplatesSection({
  plans,
  onSelectPlan,
}: {
  plans: Plan[];
  onSelectPlan: (id: string) => void;
}) {
  const { pushToast } = useToast();
  const { plan: boundPlan, run: workspaceRun } = usePlanWorkspace();
  const queryClient = useQueryClient();
  const { data: globalTemplates = [] } = useQuery(globalTemplatesQuery);
  const plan = { ...boundPlan, mapTemplates: globalTemplates };
  const [temporaryBindings, setTemporaryBindings] = useState<
    Record<string, WindowBinding>
  >({});
  const [selectedWindowHandles, setSelectedWindowHandles] = useState<
    Record<string, string>
  >({});
  useEffect(() => {
    setTemporaryBindings({});
    setSelectedWindowHandles({});
  }, [boundPlan.id]);
  const run = async (action: () => Promise<unknown>, success: string) => {
    const saved = await workspaceRun(action, success);
    if (saved)
      await queryClient.invalidateQueries({ queryKey: ['globalTemplates'] });
    return saved;
  };
  const templates: TemplateRow[] = plan.mapTemplates.map((template) => {
    return {
      id: template.id,
      name: template.name,
      isDefault: false,
      overrideCount: template.recognitionItems.length,
      inheritedCount: 0,
      ready: `${template.recognitionItems.length} / ${recognitionItemOrder.length} 项`,
    };
  });
  const [selectedTemplate, setSelectedTemplate] = useState(
    plan.mapTemplates[0]?.id ?? '',
  );
  const pendingTemplateSelection = useRef<string | null>(null);
  const temporaryBinding =
    temporaryBindings[selectedTemplate] ??
    (boundPlan.id ? boundPlan.windowBinding : null);
  const selectedWindowHandle = selectedWindowHandles[selectedTemplate] ?? '';
  const setTemporaryBinding = (binding: WindowBinding) => {
    setTemporaryBindings((current) => ({
      ...current,
      [selectedTemplate]: binding,
    }));
    setSelectedWindowHandles((current) => ({
      ...current,
      [selectedTemplate]: '',
    }));
  };
  const recognitionBinding = useMemo(
    () =>
      temporaryBinding && selectedWindowHandle
        ? {
            ...temporaryBinding,
            matchRules: {
              ...temporaryBinding.matchRules,
              groups: [
                {
                  id: 'temporary-selected-window',
                  name: '当前圈选窗口',
                  logic: 'and' as const,
                  conditions: [
                    {
                      field: 'windowHandle' as const,
                      operator: 'regex' as const,
                      value: `^${selectedWindowHandle.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`,
                    },
                  ],
                },
              ],
            },
          }
        : temporaryBinding,
    [temporaryBinding, selectedWindowHandle],
  );
  useEffect(() => {
    if (
      plan.mapTemplates.some((template) => template.id === selectedTemplate)
    ) {
      if (pendingTemplateSelection.current === selectedTemplate) {
        pendingTemplateSelection.current = null;
      }
      return;
    }
    if (pendingTemplateSelection.current === selectedTemplate) return;
    setSelectedTemplate(plan.mapTemplates[0]?.id ?? '');
  }, [plan.mapTemplates, selectedTemplate]);
  const selectedModel =
    plan.mapTemplates.find((template) => template.id === selectedTemplate) ??
    plan.mapTemplates[0];
  const recognitionItems = buildRecognitionRows(selectedModel);
  const [selectedItemId, setSelectedItemId] = useState('windowBinding');
  const [noWindowOpen, setNoWindowOpen] = useState(false);
  useEffect(() => {
    setSelectedItemId('windowBinding');
  }, [plan.id]);
  useEffect(() => {
    if (
      recognitionItems.length > 0 &&
      selectedItemId !== 'windowBinding' &&
      !recognitionItems.some((item) => item.id === selectedItemId)
    ) {
      setSelectedItemId(recognitionItems[0].id);
    }
  }, [recognitionItems, selectedItemId]);
  const [menu, setMenu] = useState<TemplateMenuState>(null);
  const [dialog, setDialog] = useState<TemplateDialogState>(null);
  const baseItem =
    recognitionItems.find((item) => item.id === selectedItemId) ??
    recognitionItems[0];
  const selectedItem = baseItem;
  const [drafts, setDrafts] = useState<
    Partial<Record<RecognitionItemId, RecognitionDraft>>
  >({});
  const [testResults, setTestResults] = useState<
    Partial<Record<RecognitionItemId, RecognitionTestResult>>
  >({});
  const [testValues, setTestValues] = useState<
    Partial<Record<RecognitionItemId, string>>
  >({});
  const [testErrors, setTestErrors] = useState<
    Partial<Record<RecognitionItemId, string>>
  >({});
  const [ocrBusy, setOcrBusy] = useState<
    Partial<Record<RecognitionItemId, boolean>>
  >({});
  const parseRequestRef = useRef<Partial<Record<RecognitionItemId, number>>>(
    {},
  );
  const selectedDraft = selectedItem
    ? (drafts[selectedItem.id as RecognitionItemId] ??
      draftFromItem(selectedItem.id as RecognitionItemId, selectedItem.config))
    : null;
  const draftsRef = useRef(drafts);
  draftsRef.current = drafts;
  const testValuesRef = useRef(testValues);
  testValuesRef.current = testValues;
  const itemsRef = useRef(recognitionItems);
  itemsRef.current = recognitionItems;
  useEffect(() => {
    setDrafts({});
    setTestResults({});
    setTestValues({});
    setTestErrors({});
    setOcrBusy({});
  }, [selectedTemplate, plan.id]);
  const readyRequired = recognitionItems.filter(
    (item) => item.required && item.status === '已就绪',
  ).length;
  const missingRequired = recognitionItems
    .filter((item) => item.required && item.status !== '已就绪')
    .map((item) => item.label);

  const clearItemResult = (id: RecognitionItemId) => {
    setTestResults((previous) => {
      const updated = { ...previous };
      delete updated[id];
      return updated;
    });
    setTestErrors((previous) => {
      const updated = { ...previous };
      delete updated[id];
      return updated;
    });
  };

  const applyTestOutcome = (
    id: RecognitionItemId,
    outcome: DraftTestOutcome,
  ) => {
    if (outcome.ok) {
      setTestResults((previous) => ({ ...previous, [id]: outcome.result }));
      setTestErrors((previous) => {
        const updated = { ...previous };
        delete updated[id];
        return updated;
      });
    } else {
      setTestErrors((previous) => ({ ...previous, [id]: outcome.error }));
      setTestResults((previous) => {
        const updated = { ...previous };
        delete updated[id];
        return updated;
      });
    }
  };

  const evaluateTestValue = async (
    id: RecognitionItemId,
    draft: RecognitionDraft,
    text: string,
  ): Promise<DraftTestOutcome> => {
    const token = (parseRequestRef.current[id] ?? 0) + 1;
    parseRequestRef.current[id] = token;
    const outcome = await evaluateDraftText(
      draft,
      text,
      planApi.evaluateRecognition,
    );
    if (parseRequestRef.current[id] === token) {
      applyTestOutcome(id, outcome);
    }
    return outcome;
  };

  const runOcrAndEvaluate = async (
    id: RecognitionItemId,
    draft: RecognitionDraft,
  ): Promise<void> => {
    if (!draft.roi) {
      pushToast('请先在实例窗口圈选 ROI', { tone: 'red' });
      return;
    }
    if (
      draft.dataType === 'boolean' &&
      draft.method?.kind === 'templateMatch'
    ) {
      if (!draft.method.templateImage) {
        const message = '请先上传模板图';
        setTestErrors((previous) => ({ ...previous, [id]: message }));
        setTestResults((previous) => {
          const updated = { ...previous };
          delete updated[id];
          return updated;
        });
        pushToast(message, { tone: 'red' });
        return;
      }
      setOcrBusy((previous) => ({ ...previous, [id]: true }));
      pushToast('正在匹配模板…');
      try {
        const result = await planApi.testTemplateMatch(
          plan.id,
          draft.roi,
          draft.method,
          recognitionBinding ?? undefined,
        );
        const matchedBy =
          result.matchedBy ??
          (result.matched
            ? result.similarity >= draft.method.similarityThreshold
              ? 'similarity'
              : 'color'
            : 'none');
        const colorRatio = result.colorRatio;
        const percent = (colorRatio ?? 0) * 100;
        const colorText =
          colorRatio == null
            ? matchedBy === 'color'
              ? '颜色兜底命中'
              : '颜色未启用'
            : colorRatio > 0 && percent < 0.1
              ? '颜色命中（占比 <0.1%）'
              : `颜色占比 ${percent.toFixed(1)}%`;
        const note =
          matchedBy === 'similarity'
            ? `相似度 ${result.similarity.toFixed(3)}`
            : matchedBy === 'color'
              ? colorText
              : `相似度 ${result.similarity.toFixed(3)} · ${colorText}`;
        setTestResults((previous) => ({
          ...previous,
          [id]: {
            rawText: '',
            parsedText: note,
            value: result.matched ? '命中' : '未命中',
            matched: result.matched,
          },
        }));
        setTestErrors((previous) => {
          const updated = { ...previous };
          delete updated[id];
          return updated;
        });
        pushToast(
          `模板匹配${result.matched ? '命中' : '未命中'} · ${note}`,
          result.matched ? undefined : { tone: 'red' },
        );
      } catch (cause) {
        const message = cause instanceof Error ? cause.message : String(cause);
        setTestErrors((previous) => ({ ...previous, [id]: message }));
        setTestResults((previous) => {
          const updated = { ...previous };
          delete updated[id];
          return updated;
        });
        pushToast(message, { tone: 'red' });
      } finally {
        setOcrBusy((previous) => ({ ...previous, [id]: false }));
      }
      return;
    }
    setOcrBusy((previous) => ({ ...previous, [id]: true }));
    pushToast('正在识别 ROI…');
    try {
      const entries = recognitionItems.map((row) => {
        const itemId = row.id as RecognitionItemId;
        return {
          id: itemId,
          draft:
            itemId === id
              ? draft
              : (draftsRef.current[itemId] ??
                draftFromItem(itemId, row.config)),
        };
      });
      const requests = ocrBatchRequests(entries);
      const results = await planApi.recognizeTemplateRois(
        plan.id,
        selectedTemplate,
        requests.map((request) => request.item),
        requests,
        recognitionBinding ?? undefined,
      );
      const result = results[id];
      const text = result?.kind === 'text' ? result.text : '';
      setTestValues((previous) => ({ ...previous, [id]: text }));
      const outcome = await evaluateTestValue(id, draft, text);
      if (outcome.ok) {
        pushToast(`识别成功：${outcome.result.value}`);
      } else {
        pushToast(outcome.error, { tone: 'red' });
      }
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : String(cause);
      setTestErrors((previous) => ({ ...previous, [id]: message }));
      setTestResults((previous) => {
        const updated = { ...previous };
        delete updated[id];
        return updated;
      });
      pushToast(message, { tone: 'red' });
    } finally {
      setOcrBusy((previous) => ({ ...previous, [id]: false }));
    }
  };

  useEffect(() => {
    if (!isTauriWindow()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        const { listen } = await import('@tauri-apps/api/event');
        const off = await listen<RoiSelectionResult>(
          ROI_RESULT_EVENT,
          (event) => {
            const { itemId, rect } = event.payload;
            if (rect) {
              const id = itemId as RecognitionItemId;
              const row = itemsRef.current.find((item) => item.id === id);
              if (!row) return;
              const current =
                draftsRef.current[id] ?? draftFromItem(id, row.config);
              const next = withDraftRoi(current, rect);
              setDrafts((previous) => ({ ...previous, [id]: next }));
              setTestValues((previous) => ({ ...previous, [id]: '' }));
              clearItemResult(id);
              void runOcrAndEvaluate(id, next);
            }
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
  }, [plan.id, pushToast, recognitionBinding]);

  const handleDraftChange = (next: RecognitionDraft) => {
    if (!selectedItem) return;
    const id = selectedItem.id as RecognitionItemId;
    setDrafts((previous) => ({
      ...previous,
      [id]: next,
    }));
    if (next.dataType === 'boolean' && next.method?.kind === 'templateMatch') {
      clearItemResult(id);
      return;
    }
    const text = testValuesRef.current[id] ?? '';
    if (next.roi && text.trim()) {
      void evaluateTestValue(id, next, text);
    } else {
      clearItemResult(id);
    }
  };

  const handleTestValueChange = (value: string) => {
    if (!selectedItem || !selectedDraft) return;
    const id = selectedItem.id as RecognitionItemId;
    setTestValues((previous) => ({ ...previous, [id]: value }));
    if (!value.trim()) {
      clearItemResult(id);
      return;
    }
    void evaluateTestValue(id, selectedDraft, value);
  };

  const handleSaveRules = () => {
    if (!selectedItem || !selectedDraft) return;
    const built = configFromDraft(selectedDraft);
    if (!built.ok) {
      pushToast(built.error, { tone: 'red' });
      return;
    }
    const template = plan.mapTemplates.find(
      (item) => item.id === selectedTemplate,
    );
    if (!template) return;
    const nextTemplate = templateWithConfig(
      template,
      selectedItem.id as RecognitionItemId,
      built.config,
    );
    void run(() => planApi.saveGlobalTemplate(nextTemplate), '识别规则已保存');
  };

  const handleTestRecognition = () => {
    if (!selectedItem || !selectedDraft) return;
    void runOcrAndEvaluate(selectedItem.id as RecognitionItemId, selectedDraft);
  };

  const requestRoi = async (item: RecognitionItemRow) => {
    let target: Awaited<ReturnType<typeof planApi.focusMatchedWindow>>;
    try {
      target = await planApi.focusMatchedWindow(
        plan.id,
        recognitionBinding ?? undefined,
      );
    } catch (cause) {
      pushToast(cause instanceof Error ? cause.message : String(cause), {
        tone: 'red',
      });
      return;
    }
    if (!target) {
      setNoWindowOpen(true);
      return;
    }
    const template =
      templates.find((row) => row.id === selectedTemplate)?.name ?? '';
    const id = item.id as RecognitionItemId;
    const draft = drafts[id] ?? draftFromItem(id, item.config);
    const method =
      draft.dataType === 'boolean'
        ? draft.method
          ? draft.method.kind === 'templateMatch'
            ? '模板匹配'
            : 'OCR'
          : '未选择'
        : 'OCR';
    const opened = await openRoiOverlay(
      {
        itemId: item.id,
        label: item.label,
        template,
        method,
        roi: draft.roi ? roiLabel(draft.roi) : item.roi,
      },
      {
        x: target.x,
        y: target.y,
        width: target.width,
        height: target.height,
      },
    );
    if (!opened) {
      pushToast('请在游戏实例窗口中拖动圈选（松开鼠标完成 · Esc 取消）');
    }
  };

  const handleMenuAction = (type: 'rename' | 'copy' | 'delete') => {
    const template = menu?.template;
    setMenu(null);
    if (!template) return;
    setDialog({ type, template });
  };

  return (
    <Flex
      direction="column"
      gap={{ base: '8px', lg: '14px' }}
      height={{ base: 'auto', lg: '646px' }}
      minW="0"
      flexShrink={0}
      pb={{ base: '60px', md: '0' }}
    >
      <Flex
        align="center"
        gap="10px"
        minH={{ base: '42px', lg: '60px' }}
        flexShrink={0}
        minW="0"
      >
        <Text width="24px" fontSize="10px" color="textFaint">
          模板
        </Text>
        <Flex gap="10px" align="center" flex="1" minW="0" overflowX="auto">
          {templates.map((template) => (
            <TemplateButton
              key={template.id}
              type="button"
              aria-pressed={selectedTemplate === template.id}
              width="160px"
              height={{ base: '36px', lg: '46px' }}
              flexShrink={0}
              textAlign="left"
              px="12px"
              py="7px"
              bg={selectedTemplate === template.id ? 'goldWash' : 'panel'}
              borderWidth="1px"
              borderColor={
                selectedTemplate === template.id ? 'goldDim' : 'line'
              }
              cursor="pointer"
              onClick={() => {
                pendingTemplateSelection.current = null;
                setSelectedTemplate(template.id);
              }}
              onContextMenu={(event) => {
                event.preventDefault();
                setMenu({ template, x: event.clientX, y: event.clientY });
              }}
            >
              <Flex align="center" gap="6px">
                <Text
                  fontSize="11px"
                  color={selectedTemplate === template.id ? 'gold' : 'textMain'}
                  truncate
                >
                  {template.name}
                </Text>
              </Flex>
              <Text fontSize="8.5px" color="textFaint" mt="3px">
                {template.ready}
              </Text>
            </TemplateButton>
          ))}
        </Flex>
        <Flex gap="0" align="center" display={{ base: 'none', lg: 'flex' }}>
          <Flex boxSize="22px" align="center" justify="center" cursor="pointer">
            <ChevronLeft size={11} color="var(--chakra-colors-text-sub)" />
          </Flex>
          <Flex boxSize="22px" align="center" justify="center" cursor="pointer">
            <ChevronRight size={11} color="var(--chakra-colors-text-sub)" />
          </Flex>
        </Flex>
        <chakra.button
          type="button"
          display="flex"
          alignItems="center"
          justifyContent="center"
          gap="8px"
          minW={{ base: '130px', lg: '154px' }}
          height={{ base: '36px', lg: '46px' }}
          px="14px"
          flexShrink={0}
          aria-label="新建地图模板"
          bg="goldWash"
          borderWidth="1px"
          borderColor="gold"
          borderRadius="3px"
          color="gold"
          fontSize="13px"
          fontWeight="700"
          cursor="pointer"
          _hover={{ bg: 'panelHi', borderColor: 'gold' }}
          onClick={() => setDialog({ type: 'create' })}
        >
          <Plus size={17} color="var(--chakra-colors-gold)" />
          新建地图模板
        </chakra.button>
        <Flex
          align="center"
          gap="6px"
          height="26px"
          px="10px"
          bg="panel"
          flex="1"
          minW="0"
          overflow="hidden"
          display={{ base: 'none', lg: 'flex' }}
        >
          <Dot tone="gold" size="4px" />
          <Text fontSize="9px" color="textSub" truncate>
            右键可重命名 / 复制 / 删除 · 可滑动
          </Text>
        </Flex>
      </Flex>

      <Flex
        align="center"
        gap="10px"
        minH="35px"
        px="14px"
        bg="amberWash"
        borderWidth="1px"
        borderColor="#5A4222"
        flexShrink={0}
      >
        <Text fontSize="10.5px" color="amber" minW="0">
          !
        </Text>
        <Text fontSize="10.5px" color="amber" truncate>
          必录 4 项 · 已就绪 {readyRequired} 项
          {missingRequired.length > 0
            ? ` · 本模板缺「${missingRequired.join('、')}」`
            : ' · 必录项全部就绪'}
        </Text>
      </Flex>

      <Flex
        gap={{ base: '8px', lg: '12px' }}
        height={{ base: 'auto', lg: '503px' }}
        direction={{ base: 'column', md: 'row' }}
        minW="0"
        flexShrink={0}
      >
        <Flex
          width={{ base: '100%', md: '208px', lg: '320px' }}
          height={{ base: 'auto', lg: '503px' }}
          direction="column"
          bg="panel"
          borderWidth="1px"
          borderColor="line"
          flexShrink={0}
          overflow="visible"
          position={{ base: 'static', md: 'sticky', lg: 'static' }}
          top={{ base: 'auto', md: '8px', lg: 'auto' }}
          alignSelf={{ base: 'stretch', md: 'flex-start', lg: 'stretch' }}
        >
          <Flex
            align="center"
            gap="8px"
            height="40px"
            px="14px"
            borderBottomWidth="1px"
            borderColor="lineSoft"
          >
            <Text fontSize="14px" fontWeight="600" color="textMain">
              模板配置
            </Text>
            <Box flex="1" />
          </Flex>
          <Box flex="1">
            <ItemButton
              type="button"
              display="flex"
              alignItems="center"
              width="full"
              height="42px"
              px="14px"
              bg={selectedItemId === 'windowBinding' ? 'goldWash' : 'panel'}
              border="none"
              borderBottomWidth="1px"
              borderColor="lineSoft"
              cursor="pointer"
              onClick={() => setSelectedItemId('windowBinding')}
            >
              <Scan size={15} color="var(--chakra-colors-gold)" />
              <Text
                ml="10px"
                flex="1"
                textAlign="left"
                fontSize="13px"
                fontWeight="600"
                color={selectedItemId === 'windowBinding' ? 'gold' : 'textMain'}
              >
                临时窗口绑定
              </Text>
              <Dot
                tone={
                  temporaryBinding?.matchRules.groups.length ? 'jade' : 'amber'
                }
              />
            </ItemButton>
            <ItemButton
              type="button"
              display="flex"
              alignItems="center"
              width="full"
              height="36px"
              px="14px"
              bg={selectedItemId === 'windowBinding' ? 'panel' : 'goldWash'}
              border="none"
              borderBottomWidth="1px"
              borderColor="lineSoft"
              cursor="pointer"
              onClick={() => {
                if (!temporaryBinding?.matchRules.groups.length) {
                  pushToast('请先绑定窗口，再配置识别项', { tone: 'red' });
                  return;
                }
                setSelectedItemId(recognitionItems[0]?.id ?? 'currentMap');
              }}
            >
              <Crosshair size={15} color="var(--chakra-colors-gold)" />
              <Text
                ml="10px"
                flex="1"
                textAlign="left"
                fontSize="13px"
                fontWeight="600"
                color={selectedItemId === 'windowBinding' ? 'textMain' : 'gold'}
              >
                识别项
              </Text>
              <MonoText fontSize="10.5px" color="textFaint">
                {recognitionItemOrder.length} 项
              </MonoText>
            </ItemButton>
            <Flex align="center" height="22px" px="14px">
              <Text fontSize="10px" color="textFaint">
                必录 · 4
              </Text>
            </Flex>
            {recognitionItems
              .filter((item) => item.required)
              .map((item) => (
                <ItemButton
                  key={item.id}
                  type="button"
                  display="flex"
                  alignItems="center"
                  width="full"
                  height="24px"
                  px="14px"
                  bg={selectedItemId === item.id ? 'goldWash' : 'panel'}
                  border="none"
                  cursor="pointer"
                  onClick={() => {
                    if (!temporaryBinding?.matchRules.groups.length) {
                      pushToast('请先绑定窗口，再配置识别项', { tone: 'red' });
                      setSelectedItemId('windowBinding');
                      return;
                    }
                    setSelectedItemId(item.id);
                  }}
                >
                  <MonoText
                    width="24px"
                    fontSize="10px"
                    color={selectedItemId === item.id ? 'gold' : 'textFaint'}
                  >
                    {String(recognitionItems.indexOf(item) + 1).padStart(
                      2,
                      '0',
                    )}
                  </MonoText>
                  <Text
                    flex="1"
                    textAlign="left"
                    fontSize="12.5px"
                    color={selectedItemId === item.id ? 'textMain' : 'textSub'}
                    truncate
                  >
                    {item.label}
                  </Text>
                  <Text
                    width="32px"
                    textAlign="right"
                    fontSize="10px"
                    color="textFaint"
                  >
                    {typeLabel[item.type]}
                  </Text>
                  <Box ml="8px">
                    <Dot tone={item.status === '已就绪' ? 'jade' : 'amber'} />
                  </Box>
                </ItemButton>
              ))}
            <Flex align="center" height="22px" px="14px">
              <Text fontSize="10px" color="textFaint">
                可选 · 12
              </Text>
            </Flex>
            {recognitionItems
              .filter((item) => !item.required)
              .map((item) => (
                <ItemButton
                  key={item.id}
                  type="button"
                  display="flex"
                  alignItems="center"
                  width="full"
                  height="24px"
                  px="14px"
                  bg={selectedItemId === item.id ? 'goldWash' : 'panel'}
                  border="none"
                  cursor="pointer"
                  onClick={() => {
                    if (!temporaryBinding?.matchRules.groups.length) {
                      pushToast('请先绑定窗口，再配置识别项', { tone: 'red' });
                      setSelectedItemId('windowBinding');
                      return;
                    }
                    setSelectedItemId(item.id);
                  }}
                >
                  <MonoText
                    width="24px"
                    fontSize="10px"
                    color={selectedItemId === item.id ? 'gold' : 'textFaint'}
                  >
                    {String(recognitionItems.indexOf(item) + 1).padStart(
                      2,
                      '0',
                    )}
                  </MonoText>
                  <Text
                    flex="1"
                    textAlign="left"
                    fontSize="12.5px"
                    color={selectedItemId === item.id ? 'textMain' : 'textSub'}
                    truncate
                  >
                    {item.label}
                  </Text>
                  <Text
                    width="32px"
                    textAlign="right"
                    fontSize="10px"
                    color="textFaint"
                  >
                    {typeLabel[item.type]}
                  </Text>
                  <Box ml="8px">
                    <Dot tone={item.status === '已就绪' ? 'jade' : 'faint'} />
                  </Box>
                </ItemButton>
              ))}
          </Box>
        </Flex>

        {selectedItemId === 'windowBinding' ? (
          <TemplateWindowBindingPanel
            templateName={selectedModel?.name ?? ''}
            plan={plan}
            plans={plans}
            binding={temporaryBinding}
            onBindingChange={setTemporaryBinding}
            selectedWindowHandle={selectedWindowHandle}
            onSelectWindow={(handle) =>
              setSelectedWindowHandles((current) => ({
                ...current,
                [selectedTemplate]: handle,
              }))
            }
            onSelectPlan={onSelectPlan}
            onReady={() =>
              setSelectedItemId(recognitionItems[0]?.id ?? 'currentMap')
            }
          />
        ) : selectedItem ? (
          <DetailPanel
            key={selectedItem.id}
            item={selectedItem}
            draft={
              selectedDraft ??
              draftFromItem(selectedItem.id as RecognitionItemId)
            }
            testResult={testResults[selectedItem.id as RecognitionItemId]}
            testValue={testValues[selectedItem.id as RecognitionItemId] ?? ''}
            testError={testErrors[selectedItem.id as RecognitionItemId]}
            testing={ocrBusy[selectedItem.id as RecognitionItemId] ?? false}
            onDraftChange={handleDraftChange}
            onTestValueChange={handleTestValueChange}
            onRequestRoi={() => void requestRoi(selectedItem)}
            onSave={handleSaveRules}
            onTest={handleTestRecognition}
            onToast={pushToast}
          />
        ) : null}
      </Flex>

      <TemplateContextMenu
        state={menu}
        onClose={() => setMenu(null)}
        onAction={handleMenuAction}
      />
      <TemplateDialog
        key={`${dialog?.type ?? 'closed'}-${dialog?.template?.id ?? 'new'}`}
        state={dialog}
        templates={templates}
        onClose={() => setDialog(null)}
        onConfirm={(name, sourceTemplateId) => {
          const type = dialog?.type;
          const dialogTemplateId = dialog?.template?.id;
          const model = dialogTemplateId
            ? plan.mapTemplates.find((row) => row.id === dialogTemplateId)
            : undefined;
          if (!type) return;
          if (type === 'create') {
            const source = sourceTemplateId
              ? plan.mapTemplates.find((row) => row.id === sourceTemplateId)
              : undefined;
            if (sourceTemplateId && !source) {
              pushToast('来源地图模板已不存在，请重新选择', { tone: 'red' });
              return;
            }
            setDialog(null);
            const template: MapTemplate = {
              id: `tpl-${Date.now().toString(36)}`,
              name,
              isDefault: false,
              inheritDefault: false,
              recognitionItems: source
                ? snapshotTemplateRecognitionItems(plan.mapTemplates, source)
                : [],
              disabledItems: [],
            };
            void run(
              () => planApi.saveGlobalTemplate(template),
              '模板已创建',
            ).then((saved) => {
              if (saved) {
                pendingTemplateSelection.current = template.id;
                setSelectedTemplate(template.id);
                setSelectedItemId('windowBinding');
                onSelectPlan('');
              }
            });
            return;
          }
          if (!model) return;
          setDialog(null);
          if (type === 'rename') {
            void run(
              () => planApi.saveGlobalTemplate({ ...model, name }),
              `已重命名为「${name}」`,
            );
            return;
          }
          if (type === 'copy') {
            const copy: MapTemplate = {
              ...model,
              id: `tpl-${Date.now().toString(36)}`,
              name,
              isDefault: false,
              inheritDefault: false,
              recognitionItems: snapshotTemplateRecognitionItems(
                plan.mapTemplates,
                model,
              ),
              disabledItems: [],
            };
            void run(
              () => planApi.saveGlobalTemplate(copy),
              `已复制模板「${name}」`,
            ).then((saved) => {
              if (saved) {
                pendingTemplateSelection.current = copy.id;
                setSelectedTemplate(copy.id);
                setSelectedItemId('windowBinding');
                onSelectPlan('');
              }
            });
            return;
          }
          if (type === 'delete') {
            void run(
              () => planApi.deleteGlobalTemplate(model.id),
              `已删除模板「${name}」`,
            );
          }
        }}
      />
      {noWindowOpen ? (
        <Modal
          title="没有匹配的窗口"
          eyebrow="NO MATCHED WINDOW"
          onClose={() => setNoWindowOpen(false)}
          footer={
            <KButton
              size="md"
              variant="primary"
              onClick={() => setNoWindowOpen(false)}
            >
              知道了
            </KButton>
          }
        >
          <Text fontSize="11px" color="textSub" lineHeight="1.8">
            请先启动游戏客户端，并确认匹配规则中的进程名、窗口标题或路径正确。匹配成功后再点击「在实例窗口圈选」。
          </Text>
        </Modal>
      ) : null}
    </Flex>
  );
}

export function GlobalTemplatesPage() {
  const { pushToast } = useToast();
  const queryClient = useQueryClient();
  const { data: plans = [] } = useQuery(planLibraryQuery);
  const [selectedPlanId, setSelectedPlanId] = useState('');
  const boundPlan = plans.find((item) => item.id === selectedPlanId);
  const plan = boundPlan ?? ({ id: '', mapTemplates: [] } as unknown as Plan);
  const refresh = async () => {
    await queryClient.invalidateQueries({ queryKey: ['plans'] });
  };
  const run = async (action: () => Promise<unknown>, success: string) => {
    try {
      await action();
      pushToast(success);
      await refresh();
      return true;
    } catch (error) {
      pushToast(error instanceof Error ? error.message : String(error), {
        tone: 'red',
      });
      return false;
    }
  };
  return (
    <PlanWorkspaceContext.Provider
      value={{
        plan,
        planId: plan.id,
        ordinal: 1,
        refresh,
        run,
        toastError: (message) => pushToast(message, { tone: 'red' }),
      }}
    >
      <Flex
        direction="column"
        flex="1"
        minW="0"
        minH="0"
        p={{ base: '14px', lg: '26px 36px' }}
        gap="14px"
        overflowY="auto"
      >
        <Flex align="center" gap="12px" flexWrap="wrap">
          <Box flex="1" minW="220px">
            <Text fontSize="10px" color="gold" letterSpacing="1.5px">
              MAP TEMPLATES
            </Text>
            <Text as="h1" fontFamily="heading" fontSize="25px" color="textMain">
              地图模板
            </Text>
            <Text fontSize="11px" color="textSub">
              可配置多个模板，进图方案的每个环节可选择不同模板。
            </Text>
          </Box>
        </Flex>
        <TemplatesSection plans={plans} onSelectPlan={setSelectedPlanId} />
      </Flex>
    </PlanWorkspaceContext.Provider>
  );
}
