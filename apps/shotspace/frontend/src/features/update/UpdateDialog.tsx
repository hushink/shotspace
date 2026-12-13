import { Box, Flex, Text } from '@chakra-ui/react';
import { Download, ShieldCheck } from 'lucide-react';
import { updateNotes } from '../../app/uxData';
import {
  GoldRule,
  KButton,
  Modal,
  MonoText,
  Panel,
  Tag,
} from '../../components/ui/Primitives';

export function UpdateDialog({
  open,
  onClose,
  onUpdate,
}: {
  open: boolean;
  onClose: () => void;
  onUpdate: () => void;
}) {
  if (!open) return null;

  return (
    <Modal
      title="发现新版本"
      eyebrow="UPDATE · v1.5.0 · STABLE"
      onClose={onClose}
      width="704px"
      footer={
        <>
          <Text
            fontSize="11px"
            color="textFaint"
            mr="auto"
            cursor="pointer"
            onClick={onClose}
          >
            跳过此版本
          </Text>
          <KButton size="md" onClick={onClose}>
            稍后提醒
          </KButton>
          <KButton size="md" variant="primary" onClick={onUpdate}>
            立即更新
          </KButton>
        </>
      }
    >
      <Flex direction="column" gap="14px">
        <Text fontSize="13px" color="textSub" lineHeight="19px">
          稳定版 · 2025-11-26 发布 · 更新前自动备份配置、环节与授权缓存。
        </Text>

        <Flex gap="1px" bg="lineSoft" borderWidth="1px" borderColor="lineSoft">
          {[
            ['当前版本', 'v1.4.0', 'textMain'],
            ['最新版本', 'v1.5.0', 'gold'],
            ['需要磁盘', '240 MB', 'textMain'],
            ['更新通道', '稳定 stable', 'jade'],
          ].map(([label, value, color]) => (
            <Box key={label} bg="panel" flex="1" px="14px" py="10px">
              <Text fontSize="9px" color="textFaint">
                {label}
              </Text>
              <Text
                fontSize="11px"
                color={color}
                mt="5px"
                fontFamily={
                  label === '最新版本' || label === '当前版本' ? 'mono' : 'body'
                }
              >
                {value}
              </Text>
            </Box>
          ))}
        </Flex>

        <Box bg="panel" borderWidth="1px" borderColor="line">
          <Flex
            align="center"
            gap="8px"
            height="34px"
            px="14px"
            borderBottomWidth="1px"
            borderColor="lineSoft"
          >
            <GoldRule height="11px" />
            <Text fontSize="10.5px" color="textMain">
              更新内容
            </Text>
            <Box flex="1" />
            <MonoText fontSize="8.5px" color="textFaint">
              5 条
            </MonoText>
          </Flex>
          <Flex direction="column" gap="8px" p="12px 14px">
            {updateNotes.map((note) => (
              <Flex key={note.text} align="flex-start" gap="9px">
                <Tag
                  tone={
                    note.tag === 'FIX'
                      ? 'amber'
                      : note.tag === 'OPT'
                        ? 'jade'
                        : 'gold'
                  }
                >
                  {note.tag}
                </Tag>
                <Text fontSize="9.5px" color="textSub" lineHeight="1.6">
                  {note.text}
                </Text>
              </Flex>
            ))}
          </Flex>
        </Box>

        <Flex align="center" gap="16px">
          <Flex align="center" gap="6px">
            <ShieldCheck size={11} color="var(--chakra-colors-jade)" />
            <Text fontSize="9px" color="textFaint">
              版本基线 v1.4.0 · 匹配
            </Text>
          </Flex>
          <Text fontSize="9px" color="textFaint">
            磁盘空间 82 GB 可用
          </Text>
          <Text fontSize="9px" color="textFaint">
            签名密钥 k-2025-11-A7 · 有效
          </Text>
        </Flex>

        <Flex
          align="center"
          gap="10px"
          bg="amberWash"
          borderWidth="1px"
          borderColor="#5A4222"
          px="14px"
          py="11px"
        >
          <Text fontSize="9.5px" color="amber">
            运行提示
          </Text>
          <Text fontSize="10px" color="textSub" lineHeight="1.5">
            3 个窗口运行中 · 更新将在本轮结束后自动安装，进度与日志不会丢失。
          </Text>
        </Flex>
      </Flex>
    </Modal>
  );
}

export function DownloadNotification({ onClose }: { onClose: () => void }) {
  return (
    <Panel
      position="fixed"
      right="40px"
      bottom="40px"
      zIndex="110"
      width="380px"
      borderColor="line"
      boxShadow="0 18px 48px rgba(0,0,0,0.5)"
    >
      <Flex
        align="center"
        gap="10px"
        height="44px"
        px="13px"
        borderBottomWidth="1px"
        borderColor="lineSoft"
      >
        <Flex
          boxSize="22px"
          bg="goldWash"
          borderWidth="1px"
          borderColor="goldDim"
          align="center"
          justify="center"
        >
          <Download size={11} color="var(--chakra-colors-gold)" />
        </Flex>
        <Text fontSize="11.5px" color="textMain">
          正在下载 v1.5.0
        </Text>
        <Box flex="1" />
        <MonoText fontSize="10.5px" color="gold">
          62%
        </MonoText>
      </Flex>
      <Flex direction="column" gap="9px" px="13px" py="11px">
        <Box height="3px" bg="line">
          <Box height="3px" width="62%" bg="gold" />
        </Box>
        <Text fontSize="10px" color="textFaint">
          增量包 12.3 / 19.8 MB · 8.4 MB/s · 剩余约 1 分钟
        </Text>
        <Flex gap="8px">
          <KButton size="xs">暂停</KButton>
          <KButton size="xs" variant="ghost" onClick={onClose}>
            后台下载
          </KButton>
        </Flex>
      </Flex>
    </Panel>
  );
}
