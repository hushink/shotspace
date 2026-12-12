import { Box, Flex, Grid, Text } from '@chakra-ui/react';
import { useApp } from '../../app/AppContext';
import type { ContactType, Gender } from '../../app/types';
import { icons } from '../../components/ui/Icons';
import {
  Field,
  KButton,
  PageHeader,
  Panel,
  SectionHeader,
  Segmented,
  Tag,
  TextArea,
  TextInput,
} from '../../components/ui/Primitives';

const genders: readonly Gender[] = ['男', '女', '保密'];
const contactTypes: readonly ContactType[] = ['微信', 'QQ', '淘宝', '电话'];
const tagOptions = ['售后', '渠道 A', '渠道 B', '老客户'];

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
              3 项必填
            </Text>
          </SectionHeader>

          <Flex direction="column" gap="18px" px="18px" py="18px">
            <Grid
              templateColumns={{
                base: '1fr',
                lg: 'minmax(0, 1.6fr) minmax(150px, 0.6fr) minmax(100px, 0.4fr) minmax(0, 1.4fr)',
              }}
              gap="14px"
            >
              <Field id="name" label="客户名（必填）" hint="用于密钥追溯">
                <TextInput
                  id="name"
                  value={form.name}
                  placeholder="例如 老张"
                  onChange={(event) => set('name')(event.target.value)}
                />
              </Field>

              <Field id="gender" label="性别" hint="可选">
                <Segmented
                  ariaLabel="性别"
                  options={genders}
                  value={form.gender}
                  onChange={(value) => set('gender')(value)}
                />
              </Field>

              <Field id="age" label="年龄" hint="可选">
                <TextInput
                  id="age"
                  type="number"
                  value={form.age}
                  placeholder="32"
                  onChange={(event) => set('age')(event.target.value)}
                />
              </Field>

              <Field
                id="region"
                label="地区 / 时区（可选）"
                hint="便于提醒发货"
              >
                <TextInput
                  id="region"
                  value={form.region}
                  placeholder="浙江 · 杭州 · GMT+8"
                  onChange={(event) => set('region')(event.target.value)}
                />
              </Field>
            </Grid>

            <Grid
              templateColumns={{
                base: '1fr',
                lg: 'minmax(0, 1.3fr) minmax(0, 1fr) minmax(0, 0.8fr) minmax(0, 1fr)',
              }}
              gap="14px"
            >
              <Field
                id="gameAccount"
                label="游戏账号（必填）"
                hint="传奇客户端登录号"
              >
                <TextInput
                  id="gameAccount"
                  value={form.gameAccount}
                  placeholder="例如 zhang_1988"
                  onChange={(event) => set('gameAccount')(event.target.value)}
                />
              </Field>
              <Field id="server" label="区服" hint="如 43 区 · 怀旧">
                <TextInput
                  id="server"
                  value={form.server}
                  placeholder="43 区 · 怀旧"
                  onChange={(event) => set('server')(event.target.value)}
                />
              </Field>
              <Field id="role" label="角色名" hint="游戏内名称">
                <TextInput
                  id="role"
                  value={form.role}
                  placeholder="战天"
                  onChange={(event) => set('role')(event.target.value)}
                />
              </Field>
              <Field id="backup" label="备用联系方式" hint="可选 · 防失联">
                <TextInput
                  id="backup"
                  value={form.backup}
                  placeholder="QQ / 电话"
                  onChange={(event) => set('backup')(event.target.value)}
                />
              </Field>
            </Grid>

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

            <Box>
              <Flex align="center" justify="space-between" gap="10px" mb="8px">
                <Text fontSize="9.5px" color="textFaint">
                  内部标签
                </Text>
                <Text fontFamily="mono" fontSize="8px" color="textFaint">
                  便于筛选
                </Text>
              </Flex>
              <Flex gap="6px" flexWrap="wrap">
                {tagOptions.map((tag) => {
                  const active = form.tags.includes(tag);
                  return (
                    <Box
                      as="button"
                      key={tag}
                      px="10px"
                      py="4px"
                      borderWidth="1px"
                      borderColor={active ? 'goldDim' : 'line'}
                      bg={active ? 'goldWash' : 'transparent'}
                      onClick={() =>
                        dispatch({
                          type: 'SET_CUSTOMER_FIELD',
                          field: 'tags',
                          value: active
                            ? form.tags.filter((item) => item !== tag)
                            : [...form.tags, tag],
                        })
                      }
                    >
                      <Text
                        fontSize="9.5px"
                        color={active ? 'gold' : 'textSub'}
                      >
                        {tag}
                      </Text>
                    </Box>
                  );
                })}
                <Tag tone="faint">+ 添加</Tag>
              </Flex>
            </Box>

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
