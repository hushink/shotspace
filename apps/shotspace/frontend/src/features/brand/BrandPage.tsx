import { Box, Flex, Text } from '@chakra-ui/react';
import {
  Dot,
  MonoText,
  PageHeader,
  Panel,
  SectionHeader,
} from '../../components/ui/Primitives';

function Seal({
  size = 96,
  fontSize = 38,
  radius = '22%',
  inner = false,
}: {
  size?: number;
  fontSize?: number;
  radius?: string;
  inner?: boolean;
}) {
  return (
    <Box
      width={`${size}px`}
      height={`${size}px`}
      position="relative"
      borderWidth="1px"
      borderColor="goldDim"
      bg="goldWash"
      display="flex"
      alignItems="center"
      justifyContent="center"
      borderRadius={radius}
      flexShrink={0}
    >
      {inner ? (
        <Box
          position="absolute"
          width={`${size - 95}px`}
          height={`${size - 95}px`}
          borderWidth="1px"
          borderColor="goldDim"
        />
      ) : null}
      <Text
        fontFamily="heading"
        fontSize={`${fontSize}px`}
        fontWeight="600"
        color="gold"
      >
        传
      </Text>
    </Box>
  );
}

export function BrandPage() {
  return (
    <Flex
      width="1440px"
      minH="780px"
      p="36px 44px"
      direction="column"
      gap="24px"
      flexShrink={0}
    >
      <PageHeader
        path="品牌图标 / APP ICON"
        title="墨金印章"
        titleSize="28px"
        titleLineHeight="40px"
        subtitle="以印章为形、墨金为色的应用标识：桌面快捷方式、任务栏、托盘与安装包共用同一套图标"
        actions={
          <MonoText fontSize="9.5px" color="textFaint">
            主标 512 · 导出 256 / 128 / 64 / 32 / 16
          </MonoText>
        }
      />

      <Flex gap="24px" height="595px" flexShrink={0}>
        <Panel
          width="664px"
          flexShrink={0}
          display="flex"
          flexDirection="column"
          alignItems="center"
        >
          <Box flex="1" />
          <Seal size={300} fontSize={138} radius="22%" inner />
          <Flex align="center" gap="6px" mt="22px">
            <MonoText fontSize="9px" color="textFaint">
              512 × 512
            </MonoText>
            <Text fontSize="9px" color="textFaint">
              · 主标 · 圆角 22%
            </Text>
          </Flex>
          <Box flex="1" />
          <Flex align="center" gap="10px" mb="18px">
            <MonoText fontSize="9px" color="textFaint">
              LEGEND ASSIST
            </MonoText>
            <Text fontSize="8.5px" color="textFaint">
              · 墨玉为底 · 鎏金为字
            </Text>
          </Flex>
        </Panel>

        <Flex direction="column" gap="16px" width="664px" flexShrink={0}>
          <Panel height="170px">
            <SectionHeader
              title="尺寸阶梯"
              meta="桌面 256 · 任务栏 32 · 托盘 16"
            />
            <Flex align="flex-end" gap="20px" px="16px" pt="12px">
              {[96, 64, 48, 32, 24, 20, 16].map((size) => (
                <Flex key={size} direction="column" align="center" gap="6px">
                  <Seal
                    size={size}
                    fontSize={Math.max(7, Math.round(size * 0.42))}
                  />
                  <MonoText fontSize="8px" color="textFaint">
                    {size} px
                  </MonoText>
                </Flex>
              ))}
            </Flex>
          </Panel>

          <Panel height="136px">
            <SectionHeader
              title="使用场景"
              meta="SHORTCUT · TASKBAR · PACKAGE"
            />
            <Flex gap="10px" px="16px" pt="10px">
              {[
                ['桌面快捷方式', '传奇助手', '256 px'],
                ['任务栏', '运行中 / 异常', '32 px'],
                ['安装包', 'legend-assist', '86.4 MB'],
              ].map(([scene, label, meta]) => (
                <Flex
                  key={scene}
                  flex="1"
                  align="center"
                  gap="9px"
                  bg="ink"
                  borderWidth="1px"
                  borderColor="line"
                  p="8px"
                >
                  <Seal size={34} fontSize={15} radius="22%" />
                  <Box minW="0" flex="1">
                    <Text fontSize="9.5px" color="textMain" truncate>
                      {label}
                    </Text>
                    <Text fontSize="8px" color="textFaint" mt="2px">
                      {scene}
                    </Text>
                  </Box>
                  <MonoText fontSize="8px" color="textFaint">
                    {meta}
                  </MonoText>
                </Flex>
              ))}
            </Flex>
          </Panel>

          <Panel height="257px">
            <SectionHeader
              title="托盘状态"
              meta="主体不变 · 右上角状态点变色"
            />
            <Flex gap="22px" px="16px" pt="18px">
              {[
                ['运行中', 'jade'],
                ['待运行', 'amber'],
                ['异常', 'red'],
                ['已暂停', 'faint'],
                ['未运行', 'faint'],
              ].map(([name, tone]) => (
                <Flex key={name} direction="column" align="center" gap="7px">
                  <Box position="relative">
                    <Seal size={32} fontSize={14} radius="22%" />
                    <Box position="absolute" right="0" top="0">
                      <Dot
                        tone={tone as 'jade' | 'amber' | 'red' | 'faint'}
                        size="5px"
                      />
                    </Box>
                  </Box>
                  <Text fontSize="8.5px" color="textSub">
                    {name}
                  </Text>
                </Flex>
              ))}
            </Flex>
            <Flex align="center" gap="8px" px="16px" mt="22px">
              <Dot tone="gold" size="4px" />
              <Text fontSize="9px" color="textFaint">
                托盘状态点只在托盘使用；主图标恒为墨玉底「传」字。
              </Text>
            </Flex>
          </Panel>
        </Flex>
      </Flex>
    </Flex>
  );
}
