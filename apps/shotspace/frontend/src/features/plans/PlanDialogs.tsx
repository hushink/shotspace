import { Box, Flex, Text } from '@chakra-ui/react';
import { Plus } from 'lucide-react';
import { useEffect, useState } from 'react';
import {
  COORDINATE_RESULT_EVENT,
  type CoordinateSelectionResult,
  openCoordinateOverlay,
} from '../../app/roiOverlay';
import type { PurchaseRow, RouteRow, RouteStageRow } from '../../app/types';
import { isTauriWindow } from '../../app/windowControls';
import {
  KButton,
  Modal,
  MonoText,
  SelectField,
  Switch,
  Tag,
  TextField,
} from '../../components/ui/Primitives';
import { useToast } from '../../components/ui/Toast';

export type PlanDialogMode = 'new' | 'rename' | 'copy' | 'delete';

export function PlanDialog({
  mode,
  planName = '主号日常',
  onClose,
  onConfirm,
}: {
  mode: PlanDialogMode;
  planName?: string;
  onClose: () => void;
  onConfirm: (name: string) => void;
}) {
  const [name, setName] = useState(
    mode === 'new' ? '' : mode === 'copy' ? `${planName} 2` : planName,
  );
  const [error, setError] = useState<string | null>(null);
  const title =
    mode === 'new'
      ? '新建方案'
      : mode === 'rename'
        ? '重命名方案'
        : mode === 'copy'
          ? '复制方案'
          : '删除方案';

  const submit = () => {
    if (mode === 'delete') {
      onConfirm(planName);
      onClose();
      return;
    }
    const value = name.trim();
    if (value.length < 2 || value.length > 12) {
      setError('方案名称需为 2–12 个字符');
      return;
    }
    onConfirm(value);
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
            ENTER 创建 · ESC 取消
          </Text>
          <KButton variant="secondary" size="md" onClick={onClose}>
            取消
          </KButton>
          <KButton
            variant={mode === 'delete' ? 'danger' : 'primary'}
            size="md"
            onClick={submit}
          >
            {mode === 'new'
              ? '创建方案'
              : mode === 'rename'
                ? '保存'
                : mode === 'copy'
                  ? '复制'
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
          {error ? (
            <Text fontSize="9.5px" color="red">
              {error}
            </Text>
          ) : null}
          {mode === 'new' ? (
            <>
              <Box>
                <Text fontSize="10.5px" color="textFaint" mb="6px">
                  起点
                </Text>
                <Flex gap="10px">
                  {['空白方案', '复制「主号日常」'].map((option, index) => (
                    <Flex
                      key={option}
                      align="center"
                      gap="8px"
                      flex="1"
                      height="36px"
                      px="12px"
                      bg={index === 0 ? 'goldWash' : 'ink'}
                      borderWidth="1px"
                      borderColor={index === 0 ? 'goldDim' : 'line'}
                    >
                      <Text
                        fontSize="11px"
                        color={index === 0 ? 'gold' : 'textSub'}
                      >
                        {option}
                      </Text>
                      <Box flex="1" />
                      {index === 0 ? (
                        <Text fontSize="11px" color="gold">
                          ✓
                        </Text>
                      ) : null}
                    </Flex>
                  ))}
                </Flex>
              </Box>
              <SelectField
                label="分配窗口"
                options={['命中规则 main · 3 个候选', '稍后手动分配']}
                defaultValue="命中规则 main · 3 个候选"
              />
              <Text fontSize="10px" color="textFaint" lineHeight="1.7">
                新建后立刻可编辑；未绑定的窗口可稍后在「窗口绑定」指定。新建方案默认含
                1 条路线，最多 20 个方案。
              </Text>
            </>
          ) : null}
          {mode === 'copy' ? (
            <Text fontSize="10px" color="textFaint" lineHeight="1.7">
              复制会深拷贝路线、模板与购买清单；两边改动互不影响。
            </Text>
          ) : null}
        </Flex>
      )}
    </Modal>
  );
}

export function RouteDialog({
  mode,
  route,
  onClose,
  onConfirm,
}: {
  mode: 'new' | 'edit';
  route?: RouteRow;
  onClose: () => void;
  onConfirm: (value: {
    name: string;
    enabled: boolean;
    start: string;
    end: string;
  }) => void;
}) {
  const [name, setName] = useState(route?.name ?? '');
  const [enabled, setEnabled] = useState(route?.enabled ?? true);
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
    onConfirm({ name: name.trim(), enabled, start, end });
    onClose();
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
            路线只定义「是否启用」与「何时轮转」；线内环节在「进图路线」页按路线添加与排序。
          </Text>
        </Flex>
      </Flex>
    </Modal>
  );
}

const stageKinds = ['传送', '挂机', '购物', '拾物', '回城', '其他'];

export function StageDialog({
  mode,
  stage,
  onClose,
  onConfirm,
}: {
  mode: 'new' | 'edit';
  stage?: RouteStageRow;
  onClose: () => void;
  onConfirm: (value: { name: string; kind: string; map: string }) => void;
}) {
  const { pushToast } = useToast();
  const [name, setName] = useState(stage?.name ?? '环节 02 · 传送 · 2 个坐标');
  const [kind, setKind] = useState(stage?.kind ?? '传送');
  const [map, setMap] = useState(stage?.map ?? '★元素王座★');
  const [steps, setSteps] = useState([
    { index: '01', action: '点击「传送员」', value: 'X 311 · Y 340' },
    { index: '02', action: '确认「前往」按钮', value: 'X 128 · Y 96' },
    { index: '03', action: '按 F2 打开背包', value: '键 F2' },
  ]);

  useEffect(() => {
    if (!isTauriWindow()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        const { listen } = await import('@tauri-apps/api/event');
        const off = await listen<CoordinateSelectionResult>(
          COORDINATE_RESULT_EVENT,
          (event) => {
            const point = event.payload.point;
            if (point) {
              setSteps((current) => [
                ...current,
                {
                  index: String(current.length + 1).padStart(2, '0'),
                  action: '点击坐标',
                  value: `X ${point.x} · Y ${point.y}`,
                },
              ]);
              pushToast(`已录制坐标 X ${point.x} · Y ${point.y}`);
            } else {
              pushToast('已取消坐标录制');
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
  }, [pushToast]);

  const requestCoordinate = async () => {
    const opened = await openCoordinateOverlay({
      label: name,
      template: '复古通用',
    });
    if (!opened) {
      pushToast('请在游戏实例窗口中移动鼠标并左键取坐标（Esc 取消）');
    }
  };

  return (
    <Modal
      title={mode === 'new' ? '新建环节' : '编辑环节'}
      eyebrow={mode === 'new' ? 'NEW FLOW' : 'EDIT FLOW'}
      onClose={onClose}
      width="820px"
      footer={
        <>
          <Text fontSize="9px" color="textFaint" mr="auto">
            按 ESC 取消
          </Text>
          <Text fontSize="9.5px" color="textFaint" mr="auto">
            至少 1 条坐标或键鼠 · 已满足（{steps.length}）
          </Text>
          <KButton size="md" onClick={onClose}>
            取消
          </KButton>
          <KButton
            size="md"
            variant="primary"
            onClick={() => {
              onConfirm({ name, kind, map });
              onClose();
            }}
          >
            {mode === 'new' ? '创建环节' : '保存'}
          </KButton>
        </>
      }
    >
      <Flex direction="column" gap="12px">
        <TextField
          label="环节名称"
          value={name}
          hint="自动生成 · 可改"
          onChange={(event) => setName(event.currentTarget.value)}
        />
        <Box>
          <Text fontSize="10.5px" color="textFaint" mb="6px">
            环节类型
          </Text>
          <Flex gap="8px">
            {stageKinds.map((option) => (
              <Flex
                key={option}
                align="center"
                justify="center"
                height="29px"
                px="11px"
                bg={kind === option ? 'goldWash' : 'ink'}
                borderWidth="1px"
                borderColor={kind === option ? 'goldDim' : 'line'}
                cursor="pointer"
                onClick={() => setKind(option)}
              >
                <Text
                  fontSize="11px"
                  color={kind === option ? 'gold' : 'textSub'}
                >
                  {option}
                </Text>
              </Flex>
            ))}
          </Flex>
        </Box>
        <Flex gap="12px" align="flex-end">
          <Box flex="1">
            <TextField
              label="当前地图"
              value={map}
              hint="默认用本方案默认模板「复古通用」· 可改绑"
              onChange={(event) => setMap(event.currentTarget.value)}
            />
          </Box>
          <Tag tone="gold" mb="8px">
            模板 · 复古通用
          </Tag>
        </Flex>
        <Flex align="center" gap="8px">
          <Text fontSize="10.5px" color="textFaint">
            步骤
          </Text>
          <MonoText fontSize="8.5px" color="textFaint">
            {steps.length} 步 · 坐标{' '}
            {steps.filter((step) => step.value.startsWith('X ')).length} · 键鼠{' '}
            {steps.filter((step) => !step.value.startsWith('X ')).length}
          </MonoText>
          <Box flex="1" />
          <KButton
            size="xs"
            variant="goldGhost"
            onClick={() => void requestCoordinate()}
          >
            <Plus size={9} />
            录制坐标
          </KButton>
          <KButton
            size="xs"
            variant="goldGhost"
            onClick={() => pushToast('请在游戏实例窗口中录制键鼠（示例）')}
          >
            <Plus size={9} />
            录制键鼠
          </KButton>
        </Flex>
        <Flex direction="column" gap="6px">
          {steps.map((step) => (
            <Flex
              key={step.index}
              align="center"
              gap="8px"
              height="33px"
              px="10px"
              bg="ink"
              borderWidth="1px"
              borderColor="lineSoft"
            >
              <MonoText width="20px" fontSize="9px" color="goldDim">
                {step.index}
              </MonoText>
              <Text flex="1" fontSize="10.5px" color="textSub" truncate>
                {step.action}
              </Text>
              <MonoText fontSize="9.5px" color="textMain">
                {step.value}
              </MonoText>
              <Tag tone="gold">重录坐标</Tag>
              <Tag tone="neutral">录制键鼠</Tag>
            </Flex>
          ))}
        </Flex>
        <Flex
          justify="center"
          align="center"
          gap="6px"
          height="28px"
          cursor="pointer"
        >
          <Plus size={10} color="var(--chakra-colors-text-faint)" />
          <Text fontSize="10px" color="textSub">
            添加步骤
          </Text>
        </Flex>
        <Text fontSize="9.5px" color="textFaint" lineHeight="1.6">
          点「录制坐标」「录制键鼠」开始录制，结束后自动新增一条步骤并填入数据；录制中按
          ESC
          或鼠标右键取消。已录制的行可点「重录…」覆盖，双击标签即移除该项，至少保留
          1 条。
        </Text>
      </Flex>
    </Modal>
  );
}

export function PurchaseDialog({
  item,
  onClose,
  onConfirm,
}: {
  item?: PurchaseRow;
  onClose: () => void;
  onConfirm: (value: {
    name: string;
    trigger: number;
    target: number;
    rule: '系统联动' | '手动';
  }) => void;
}) {
  const [name, setName] = useState(item?.name ?? '金创药（大）');
  const [trigger, setTrigger] = useState(String(item?.trigger ?? 2));
  const [target, setTarget] = useState(String(item?.target ?? 20));
  const [rule, setRule] = useState<'系统联动' | '手动'>(item?.rule ?? '手动');

  return (
    <Modal
      title="添加物品"
      eyebrow="ADD ITEM"
      onClose={onClose}
      width="660px"
      footer={
        <>
          <KButton variant="secondary" size="md" onClick={onClose}>
            取消
          </KButton>
          <KButton
            variant="primary"
            size="md"
            onClick={() => {
              onConfirm({
                name,
                trigger: Number(trigger) || 0,
                target: Number(target) || 0,
                rule,
              });
              onClose();
            }}
          >
            {item ? '保存' : '添加到清单'}
          </KButton>
        </>
      }
    >
      <Flex direction="column" gap="14px">
        <Flex align="flex-end" gap="10px">
          <Box flex="1">
            <TextField
              label="物品名称"
              value={name}
              onChange={(event) => setName(event.currentTarget.value)}
            />
          </Box>
          <KButton size="sm" variant="ghost">
            扫描背包
          </KButton>
        </Flex>
        <Flex gap="12px">
          <Box flex="1">
            <TextField
              label="库存低于"
              value={trigger}
              onChange={(event) => setTrigger(event.currentTarget.value)}
            />
          </Box>
          <Box flex="1">
            <TextField
              label="补充到"
              value={target}
              onChange={(event) => setTarget(event.currentTarget.value)}
            />
          </Box>
        </Flex>
        <SelectField
          label="执行规则"
          options={['手动补货', '系统联动']}
          value={rule === '手动' ? '手动补货' : '系统联动'}
          onChange={(event) =>
            setRule(
              event.currentTarget.value === '系统联动' ? '系统联动' : '手动',
            )
          }
        />
        <Text fontSize="9.5px" color="textFaint">
          名称需与背包中文字完全一致；清单最多 5 项，低于阈值时按顺序补货。
        </Text>
      </Flex>
    </Modal>
  );
}
