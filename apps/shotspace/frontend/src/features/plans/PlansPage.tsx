import { Box, Flex, Grid, Heading, Text } from '@chakra-ui/react';
import { plans } from '../../app/mockData';
import {
  Eyebrow,
  KButton,
  MonoText,
  Panel,
  Tag,
} from '../../components/ui/Primitives';

export function PlansPage() {
  return (
    <Box flex="1" minW="0" overflowY="auto" p="24px 28px">
      <Flex justify="space-between" align="flex-start" gap="16px">
        <Box minW="0">
          <Eyebrow>方案 / PLAN LIBRARY</Eyebrow>
          <Heading
            as="h1"
            fontFamily="heading"
            fontSize="24px"
            fontWeight="600"
            color="textMain"
            mt="8px"
          >
            方案
          </Heading>
          <Text fontSize="10.5px" color="textSub" mt="6px">
            3 个方案 · 一个实例只绑定一个方案；方案内的路线按顺序轮转。
          </Text>
        </Box>
        <KButton variant="primary">新建方案</KButton>
      </Flex>

      <Text fontSize="9px" color="textFaint" mt="18px">
        方案设置 UI 将在下一迭代补齐；当前先展示方案库与启用状态。
      </Text>

      <Grid
        templateColumns={{ base: '1fr', lg: 'repeat(3, minmax(0, 1fr))' }}
        gap="14px"
        mt="14px"
      >
        {plans.map((plan) => (
          <Panel key={plan.id} p="18px">
            <Flex justify="space-between" align="center" gap="8px">
              <MonoText fontSize="8.5px" color="textFaint">
                方案 {plan.id}
              </MonoText>
              <Tag tone={plan.enabled ? 'jade' : 'neutral'}>
                {plan.enabled ? '启用' : '关闭'}
              </Tag>
            </Flex>
            <Text
              fontFamily="heading"
              fontSize="18px"
              fontWeight="600"
              color="textMain"
              mt="12px"
            >
              {plan.name}
            </Text>
            <Text fontSize="9.5px" color="textSub" mt="5px">
              {plan.instances} 个实例
            </Text>
            <Flex gap="8px" mt="16px">
              <KButton size="sm">打开</KButton>
              <KButton size="sm" variant="ghost">
                重命名
              </KButton>
            </Flex>
          </Panel>
        ))}
      </Grid>
    </Box>
  );
}
