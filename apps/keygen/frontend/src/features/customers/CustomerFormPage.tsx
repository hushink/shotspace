import { Box, Flex, Text } from '@chakra-ui/react';
import { useApp } from '../../app/AppContext';
import type { ContactType } from '../../app/types';
import { icons } from '../../components/ui/Icons';
import {
  Field,
  KButton,
  PageHeader,
  Panel,
  SectionHeader,
  Segmented,
  TextArea,
  TextInput,
} from '../../components/ui/Primitives';

const contactTypes: readonly ContactType[] = ['微信', 'QQ', '淘宝', '电话'];

export function CustomerFormPage({ editing }: { editing: boolean }) {
  const { state, dispatch } = useApp();
  const form = state.customerForm;

  const set = (field: keyof typeof form) => (value: string) =>
    dispatch({ type: 'SET_CUSTOMER_FIELD', field, value });

  const cancel = () =>
    dispatch({
      type: 'NAVIGATE',
      route: editing ? 'customerDetail' : 'customers',
    });

  return (
    <Flex direction="column" gap="18px" height="full">
      <PageHeader
        eyebrow={editing ? '客户管理 / 编辑客户' : '客户管理 / 新建客户'}
        title={editing ? '编辑客户' : '新建客户'}
        description={
          editing
            ? '修改客户资料不会影响已售出密钥的到期与机器码绑定，如需换绑请新增密钥'
            : '客户与密钥的对应关系是唯一可追溯凭证，请填写真实可联系的信息'
        }
        actions={
          <>
            {editing ? (
              <KButton
                variant="dangerGhost"
                onClick={() => dispatch({ type: 'REQUEST_DELETE_CUSTOMER' })}
              >
                <icons.trash size={12} />
                删除客户
              </KButton>
            ) : null}
            <KButton variant="secondary" onClick={cancel}>
              取消
            </KButton>
            <KButton
              variant="primary"
              onClick={() => dispatch({ type: 'SAVE_CUSTOMER' })}
            >
              <icons.check size={12} />
              {editing ? '保存修改' : '创建客户'}
            </KButton>
          </>
        }
      />

      <Flex gap="18px" flex="1" minH="0">
        <Panel flex="1" display="flex" flexDirection="column" overflowY="auto">
          <SectionHeader title="基本信息" subtitle="PROFILE">
            <Text fontFamily="mono" fontSize="8.5px" color="gold">
              2 项必填
            </Text>
          </SectionHeader>

          <Flex direction="column" gap="18px" px="18px" py="18px">
            <Field id="name" label="客户名（必填）" hint="用于密钥追溯">
              <TextInput
                id="name"
                value={form.name}
                placeholder="例如 老张"
                onChange={(event) => set('name')(event.target.value)}
              />
            </Field>

            <Field
              id="contact"
              label="联系方式（必填）"
              hint="微信 / QQ / 淘宝 / 电话"
            >
              <Flex
                gap="10px"
                direction={{ base: 'column', lg: 'row' }}
                align={{ base: 'stretch', lg: 'center' }}
              >
                <Box width={{ base: 'full', lg: '260px' }} flexShrink={0}>
                  <Segmented
                    ariaLabel="联系方式类型"
                    options={contactTypes}
                    value={form.contactType}
                    onChange={(value) => set('contactType')(value)}
                  />
                </Box>
                <Box flex="1" minW="0">
                  <TextInput
                    id="contact"
                    aria-label="联系方式（必填）"
                    value={form.contact}
                    placeholder="微信号 / QQ 号 / 淘宝店铺 / 电话"
                    onChange={(event) => set('contact')(event.target.value)}
                  />
                </Box>
              </Flex>
            </Field>

            <Field id="note" label="备注" hint="仅本地可见">
              <TextArea
                id="note"
                value={form.note}
                placeholder="交付偏好、注意事项、客诉记录…"
                onChange={(event) => set('note')(event.target.value)}
              />
            </Field>

            <Flex
              align="center"
              gap="10px"
              px="14px"
              py="10px"
              borderWidth="1px"
              borderColor="lineSoft"
              bg="ink"
            >
              <Box color="goldDim" flexShrink={0}>
                <icons.info size={13} />
              </Box>
              <Text fontFamily="mono" fontSize="9px" color="textFaint">
                客户资料只保存在本地密钥库；删除客户不会使已导出的序列号失效。
              </Text>
            </Flex>
          </Flex>
        </Panel>
      </Flex>
    </Flex>
  );
}
