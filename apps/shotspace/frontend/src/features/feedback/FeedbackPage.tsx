import { Box, chakra, Flex, Text } from '@chakra-ui/react';
import { TriangleAlert } from 'lucide-react';
import { useState } from 'react';
import { dangerDialog, statusMatrix, toastExamples } from '../../app/uxData';
import {
  KButton,
  Modal,
  MonoText,
  PageHeader,
  Panel,
  Tag,
  type TagTone,
} from '../../components/ui/Primitives';
import { useToast } from '../../components/ui/Toast';
import { RouteDialog, StageDialog } from '../plans/PlanDialogs';

const statusTone: Record<string, TagTone> = {
  jade: 'jade',
  amber: 'amber',
  red: 'red',
  faint: 'neutral',
};

export function FeedbackPage() {
  const { pushToast } = useToast();
  const [dialog, setDialog] = useState<'route' | 'stage' | 'danger' | null>(
    null,
  );

  return (
    <Flex flex="1" minW="0" minH="0" overflowY="auto" justify="center">
      <Flex
        width="1440px"
        minH="1340px"
        direction="column"
        p="48px"
        gap="28px"
        flexShrink={0}
      >
        <PageHeader
          path="INTERACTION · 弹窗 · 确认 · 反馈"
          title="弹窗与反馈"
          titleSize="30px"
          subtitle="所有环节变更都有对应弹窗与提示；危险操作二次确认，成功操作可撤销。"
        />

        <Flex gap="22px" height="510px" flexShrink={0}>
          <Panel width="452px" height="508px" p="18px" flexShrink={0}>
            <Flex align="center" justify="space-between">
              <Text fontSize="11.5px" color="textMain">
                对话框一览
              </Text>
              <MonoText fontSize="8.5px" color="textFaint">
                DIALOGS · 820 / 660 W
              </MonoText>
            </Flex>
            <Text fontSize="9.5px" color="textFaint" mt="8px" lineHeight="1.7">
              表单类弹窗统一 820 宽，状态与确认类 660
              宽；主要字段不折行，避免竖长比例。
            </Text>

            <Flex direction="column" gap="18px" mt="18px">
              {[
                ['路线 · 新建 / 编辑', '抽屉B', 'route'],
                ['环节 · 新建 / 编辑', '抽屉C', 'stage'],
              ].map(([label, action, type]) => (
                <Flex key={label} justify="space-between" align="center">
                  <Text fontSize="10.5px" color="textSub">
                    {label}
                  </Text>
                  <Text
                    fontSize="10px"
                    color="gold"
                    cursor="pointer"
                    onClick={() => setDialog(type as 'route' | 'stage')}
                  >
                    {action}
                  </Text>
                </Flex>
              ))}
              <Flex justify="space-between" align="center">
                <Text fontSize="10.5px" color="textSub">
                  危险操作二次确认
                </Text>
                <Text fontSize="10px" color="textFaint">
                  本页右侧
                </Text>
              </Flex>
            </Flex>

            <Box flex="1" />
            <Flex gap="8px">
              <KButton size="sm" onClick={() => setDialog('route')}>
                抽屉B · 路线
              </KButton>
              <KButton size="sm" onClick={() => setDialog('stage')}>
                抽屉C · 环节
              </KButton>
            </Flex>
          </Panel>

          <Flex direction="column" gap="10px" width="666px" flexShrink={0}>
            <Flex align="center" justify="space-between" height="16px">
              <MonoText fontSize="9px" color="textFaint">
                TOAST · 操作反馈
              </MonoText>
              <chakra.button
                type="button"
                fontSize="9px"
                color="gold"
                cursor="pointer"
                onClick={() =>
                  pushToast(toastExamples[0].message, { action: '撤销' })
                }
              >
                触发示例 Toast
              </chakra.button>
            </Flex>
            {toastExamples.slice(0, 3).map((toast) => (
              <Flex
                key={toast.message}
                justify="space-between"
                align="center"
                gap="10px"
                minH="46px"
                px="12px"
                py="8px"
                bg="ink"
                borderWidth="1px"
                borderColor="line"
              >
                <Flex align="center" gap="8px" minW="0">
                  <Box boxSize="5px" borderRadius="full" bg="jade" />
                  <Box minW="0">
                    <Text fontSize="10px" color="textMain" truncate>
                      {toast.message}
                    </Text>
                    <MonoText fontSize="8.5px" color="textFaint">
                      {toast.time}
                    </MonoText>
                  </Box>
                </Flex>
                {toast.action ? <Tag tone="gold">{toast.action}</Tag> : null}
              </Flex>
            ))}

            <Flex align="center" gap="8px" height="20px" mt="2px">
              <MonoText fontSize="8.5px" color="textFaint">
                STATES · 状态徽章
              </MonoText>
              <Flex gap="6px" ml="4px">
                {statusMatrix.slice(0, 3).map((status) => (
                  <Tag key={status.name} tone={statusTone[status.tone]}>
                    {status.name}
                  </Tag>
                ))}
              </Flex>
            </Flex>
          </Flex>
        </Flex>

        <Panel width="660px" minH="271px" flexShrink={0}>
          <Flex
            align="center"
            gap="10px"
            height="52px"
            px="20px"
            borderBottomWidth="1px"
            borderColor="lineSoft"
          >
            <Text fontSize="2px" color="red">
              |
            </Text>
            <Text fontSize="13.5px" color="textMain">
              危险操作确认
            </Text>
            <Box flex="1" />
            <MonoText fontSize="9px" color="textFaint">
              DANGER
            </MonoText>
          </Flex>
          <Flex direction="column" gap="13px" p="20px">
            <Flex align="center" gap="12px">
              <Flex
                boxSize="34px"
                bg="redWash"
                borderWidth="1px"
                borderColor="red"
                align="center"
                justify="center"
              >
                <TriangleAlert size={17} color="var(--chakra-colors-red)" />
              </Flex>
              <Text fontFamily="heading" fontSize="18px" color="textMain">
                {dangerDialog.title}
              </Text>
            </Flex>
            <Text fontSize="11px" color="textSub" lineHeight="1.7">
              {dangerDialog.description}
            </Text>
            <Flex
              height="27px"
              bg="ink"
              borderWidth="1px"
              borderColor="lineSoft"
              px="10px"
              align="center"
            >
              <MonoText fontSize="9.5px" color="textFaint" truncate>
                {dangerDialog.item}
              </MonoText>
            </Flex>
          </Flex>
          <Flex
            align="center"
            justify="flex-end"
            gap="10px"
            height="61px"
            px="20px"
            borderTopWidth="1px"
            borderColor="lineSoft"
          >
            <KButton size="md" onClick={() => setDialog(null)}>
              取消
            </KButton>
            <KButton
              size="md"
              variant="danger"
              onClick={() => setDialog('danger')}
            >
              删除步骤 2
            </KButton>
          </Flex>
        </Panel>

        <Panel width="1344px" minH="294px" flexShrink={0}>
          <Flex
            align="center"
            gap="10px"
            height="43px"
            px="18px"
            borderBottomWidth="1px"
            borderColor="lineSoft"
          >
            <Box width="2px" height="13px" bg="gold" />
            <Text fontSize="13px" color="textMain">
              状态对照
            </Text>
            <Text fontSize="9px" color="textFaint">
              5 个运行状态 · 图标色、托盘色与提示语一致
            </Text>
            <Box flex="1" />
            <MonoText fontSize="9px" color="textFaint">
              STATUS MATRIX
            </MonoText>
          </Flex>
          <Flex gap="1px" bg="lineSoft" height="251px">
            {statusMatrix.map((status) => (
              <Flex
                key={status.name}
                flex="1"
                direction="column"
                gap="9px"
                bg="panel"
                p="16px"
              >
                <Flex align="center" gap="7px">
                  <Box
                    boxSize="5px"
                    borderRadius="full"
                    bg={status.tone === 'faint' ? 'textFaint' : status.tone}
                  />
                  <Text fontSize="11.5px" color="textMain">
                    {status.name}
                  </Text>
                  <Tag tone={statusTone[status.tone]}>{status.name}</Tag>
                </Flex>
                <Text fontSize="9.5px" color="textFaint" lineHeight="1.6">
                  {status.trigger}
                </Text>
                <Text fontSize="9.5px" color="textSub" lineHeight="1.6">
                  {status.feedback}
                </Text>
              </Flex>
            ))}
          </Flex>
        </Panel>
      </Flex>

      {dialog === 'route' ? (
        <RouteDialog
          mode="new"
          onClose={() => setDialog(null)}
          onConfirm={() => pushToast('路线已创建')}
        />
      ) : null}
      {dialog === 'stage' ? (
        <StageDialog
          mode="new"
          onClose={() => setDialog(null)}
          onConfirm={() => pushToast('环节已创建')}
        />
      ) : null}
      {dialog === 'danger' ? (
        <Modal
          title={dangerDialog.title}
          tone="danger"
          onClose={() => setDialog(null)}
          footer={
            <>
              <KButton
                variant="secondary"
                size="md"
                onClick={() => setDialog(null)}
              >
                取消
              </KButton>
              <KButton
                variant="danger"
                size="md"
                onClick={() => {
                  setDialog(null);
                  pushToast('步骤已删除', { tone: 'red', action: '撤销' });
                }}
              >
                删除
              </KButton>
            </>
          }
        >
          <Text fontSize="10.5px" color="textSub" lineHeight="1.8">
            {dangerDialog.description}
          </Text>
          <MonoText display="block" mt="12px" fontSize="9.5px" color="textMain">
            {dangerDialog.item}
          </MonoText>
        </Modal>
      ) : null}
    </Flex>
  );
}
