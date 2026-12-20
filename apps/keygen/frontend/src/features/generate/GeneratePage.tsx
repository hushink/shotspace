import { Box, Flex, Grid, Text } from '@chakra-ui/react';
import { type ChangeEvent, type RefObject, useRef, useState } from 'react';
import { useApp } from '../../app/AppContext';
import { isDesktop, issueLicense } from '../../app/backend';
import { copyWithToast } from '../../app/clipboard';
import {
  downloadText,
  keysToCsv,
  storeFilename,
} from '../../app/storeTransfer';
import { icons } from '../../components/ui/Icons';
import {
  Field,
  KButton,
  PageHeader,
  Panel,
  SectionHeader,
  TextInput,
} from '../../components/ui/Primitives';

const DAY_MS = 86_400_000;

function datePart(value: string): string {
  return value.slice(0, 10);
}

function timePart(value: string, isEnd: boolean): string {
  return value.length >= 19 ? value.slice(11, 19) : isEnd ? '23:59:59' : '00:00:00';
}

function dateTime(date: string, time: string): string {
  return date ? `${date}T${time.length === 5 ? `${time}:00` : time}` : '';
}

function inclusiveDays(start: string, end: string): string {
  if (!start || !end) return '';
  const first = Date.parse(`${datePart(start)}T00:00:00Z`);
  const last = Date.parse(`${datePart(end)}T00:00:00Z`);
  if (!Number.isFinite(first) || !Number.isFinite(last) || last < first) return '';
  return String(Math.round((last - first) / DAY_MS) + 1);
}

function endDateForDays(start: string, days: number): string {
  const date = new Date(`${datePart(start)}T00:00:00Z`);
  date.setUTCDate(date.getUTCDate() + days - 1);
  return date.toISOString().slice(0, 10);
}

export function GeneratePage() {
  const { state, dispatch } = useApp();
  const [customerOpen, setCustomerOpen] = useState(false);
  const startDateRef = useRef<HTMLInputElement>(null);
  const endDateRef = useRef<HTMLInputElement>(null);
  const openDatePicker = (ref: RefObject<HTMLInputElement | null>) => {
    const input = ref.current;
    if (!input) return;
    input.focus();
    try {
      input.showPicker?.();
    } catch {
      // The date field remains editable if the browser blocks its native picker.
    }
  };
  const customer = state.customers.find(
    (item) => item.id === state.generation.customerId,
  );
  const generated = state.lastGenerated
    ? state.customers.find(
        (item) => item.id === state.lastGenerated?.customerId,
      )
    : undefined;
  const handleCopy = (text: string) => {
    void copyWithToast(text, dispatch);
  };

  const handleGenerate = async (exported: boolean) => {
    if (!isDesktop()) {
      dispatch({ type: 'GENERATE_KEY', exported });
      return;
    }

    try {
      const result = await issueLicense({
        customerId: state.generation.customerId,
        start: state.generation.start,
        end: state.generation.end,
        machine: state.generation.machine,
        note: state.generation.note,
      });
      if (!result) return;

      const owner =
        result.snapshot.customers.find(
          (item) => item.id === result.key.customerId,
        )?.name ?? '客户';
      dispatch({
        type: 'HYDRATE',
        snapshot: result.snapshot,
        lastGenerated: {
          serial: result.key.serial,
          customerId: result.key.customerId,
        },
      });
      dispatch({
        type: 'SHOW_TOAST',
        message: exported
          ? `密钥已生成并导出 · 已售给${owner}`
          : `密钥已生成 · 已售给${owner}`,
        tone: 'jade',
      });
      if (exported) {
        downloadText(
          storeFilename('csv'),
          keysToCsv([result.key], result.snapshot.customers),
          'text/csv;charset=utf-8',
        );
      }
    } catch (error) {
      dispatch({
        type: 'SHOW_TOAST',
        message: String(error),
        tone: 'red',
      });
    }
  };

  const field = (name: keyof typeof state.generation) => ({
    value: state.generation[name],
    onChange: (event: ChangeEvent<HTMLInputElement>) =>
      dispatch({
        type: 'SET_GENERATION_FIELD',
        field: name,
        value: event.target.value,
      }),
  });

  return (
    <Flex direction="column" gap="14px" minH="full">
      <PageHeader
        eyebrow="生成密钥 / GENERATE"
        title="生成密钥"
        description="绑定客户与机器码后签发，生成即售出并锁定参数"
        actions={
          <>
            <KButton
              variant="secondary"
              onClick={() => dispatch({ type: 'RESET_GENERATION' })}
            >
              清空
            </KButton>
            <KButton
              variant="primary"
              onClick={() => void handleGenerate(true)}
            >
              <icons.exportFile size={12} />
              生成并导出
            </KButton>
          </>
        }
      />

      <Flex
        gap="14px"
        flex="1"
        minH="0"
        direction={{ base: 'column', md: 'row' }}
      >
        <Panel
          flex="1"
          display="flex"
          flexDirection="column"
          minH="480px"
          minW="0"
        >
          <SectionHeader title="签发参数" subtitle="SIGN · Ed25519" />
          <Flex
            direction="column"
            gap="14px"
            px="18px"
            py="16px"
            flex="1"
            overflowY="auto"
          >
            <Grid
              templateColumns={{ base: '1fr', md: 'repeat(2, minmax(0, 1fr))' }}
              gap="12px"
            >
              <Field
                id="start"
                label="生效开始时间（必填）"
              >
                <Box position="relative">
                  <TextInput
                    id="start"
                    ref={startDateRef}
                    type="date"
                    lang="en-CA"
                    data-empty={state.generation.start ? undefined : 'true'}
                    max={datePart(state.generation.end) || undefined}
                    pr="50px"
                    height="42px"
                    fontSize="13px"
                    css={{
                      '&::-webkit-calendar-picker-indicator': { display: 'none' },
                      '&[data-empty="true"]::-webkit-datetime-edit': { opacity: 0 },
                    }}
                    onClick={() => openDatePicker(startDateRef)}
                    value={datePart(state.generation.start)}
                    onChange={(event) => dispatch({
                      type: 'SET_GENERATION_FIELD',
                      field: 'start',
                      value: dateTime(event.target.value, timePart(state.generation.start, false)),
                    })}
                  />
                  {!state.generation.start ? (
                    <Text position="absolute" left="12px" top="11px" fontSize="13px" color="textFaint" pointerEvents="none">
                      yyyy-mm-dd
                    </Text>
                  ) : null}
                  <Box
                    as="button"
                    aria-label="选择生效开始日期"
                    position="absolute"
                    right="1px"
                    top="1px"
                    width="42px"
                    height="40px"
                    display="flex"
                    alignItems="center"
                    justifyContent="center"
                    bg="panelHi"
                    color="gold"
                    borderLeftWidth="1px"
                    borderColor="line"
                    cursor="pointer"
                    _hover={{ bg: 'goldWash', color: 'gold' }}
                    onClick={() => openDatePicker(startDateRef)}
                  >
                    <icons.calendar size={17} />
                  </Box>
                </Box>
                <TextInput
                  aria-label="生效开始时分秒"
                  type="time"
                  lang="en-GB"
                  step={1}
                  mt="6px"
                  height="38px"
                  value={timePart(state.generation.start, false)}
                  disabled={!state.generation.start}
                  onChange={(event) => dispatch({
                    type: 'SET_GENERATION_FIELD',
                    field: 'start',
                    value: dateTime(datePart(state.generation.start), event.target.value),
                  })}
                />
              </Field>
              <Field
                id="end"
                label="生效截止时间（必填）"
              >
                <Box position="relative">
                  <TextInput
                    id="end"
                    ref={endDateRef}
                    type="date"
                    lang="en-CA"
                    data-empty={state.generation.end ? undefined : 'true'}
                    min={datePart(state.generation.start) || undefined}
                    pr="50px"
                    height="42px"
                    fontSize="13px"
                    css={{
                      '&::-webkit-calendar-picker-indicator': { display: 'none' },
                      '&[data-empty="true"]::-webkit-datetime-edit': { opacity: 0 },
                    }}
                    onClick={() => openDatePicker(endDateRef)}
                    value={datePart(state.generation.end)}
                    onChange={(event) => dispatch({
                      type: 'SET_GENERATION_FIELD',
                      field: 'end',
                      value: dateTime(event.target.value, timePart(state.generation.end, true)),
                    })}
                  />
                  {!state.generation.end ? (
                    <Text position="absolute" left="12px" top="11px" fontSize="13px" color="textFaint" pointerEvents="none">
                      yyyy-mm-dd
                    </Text>
                  ) : null}
                  <Box
                    as="button"
                    aria-label="选择生效结束日期"
                    position="absolute"
                    right="1px"
                    top="1px"
                    width="42px"
                    height="40px"
                    display="flex"
                    alignItems="center"
                    justifyContent="center"
                    bg="panelHi"
                    color="gold"
                    borderLeftWidth="1px"
                    borderColor="line"
                    cursor="pointer"
                    _hover={{ bg: 'goldWash', color: 'gold' }}
                    onClick={() => openDatePicker(endDateRef)}
                  >
                    <icons.calendar size={17} />
                  </Box>
                </Box>
                <TextInput
                  aria-label="生效截止时分秒"
                  type="time"
                  lang="en-GB"
                  step={1}
                  mt="6px"
                  height="38px"
                  value={timePart(state.generation.end, true)}
                  disabled={!state.generation.end}
                  onChange={(event) => dispatch({
                    type: 'SET_GENERATION_FIELD',
                    field: 'end',
                    value: dateTime(datePart(state.generation.end), event.target.value),
                  })}
                />
                <Text mt="5px" fontSize="11px" color="textFaint">
                  默认 23:59:59，即到期日结束前的最后一秒
                </Text>
              </Field>
              <Field
                id="durationDays"
                label="授权天数（自动计算结束日期）"
                hint="含开始当天 · 最多 3650 天"
              >
                <TextInput
                  id="durationDays"
                  type="number"
                  min={1}
                  max={3650}
                  step={1}
                  height="42px"
                  value={inclusiveDays(state.generation.start, state.generation.end)}
                  disabled={!state.generation.start}
                  placeholder={state.generation.start ? '输入天数' : '请先选择开始日期'}
                  onChange={(event) => {
                    const raw = event.target.value;
                    const days = Number(raw);
                    if (raw && (!Number.isInteger(days) || days < 1 || days > 3650)) return;
                    dispatch({
                      type: 'SET_GENERATION_FIELD',
                      field: 'end',
                      value: raw ? dateTime(endDateForDays(state.generation.start, days), timePart(state.generation.end, true)) : '',
                    });
                  }}
                />
              </Field>
            </Grid>

            <Field
              id="machine"
              label="绑定机器码（必填）"
              hint="必填 · 一码一机"
            >
              <TextInput
                id="machine"
                placeholder="从客户端复制 SS-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX"
                fontFamily="mono"
                {...field('machine')}
              />
            </Field>

            <Box position="relative">
              <Field
                id="customer"
                label="客户（必填）"
                hint="必填 · 生成即售出并锁定"
              >
                <Box
                  as="button"
                  id="customer"
                  width="full"
                  height="38px"
                  display="flex"
                  alignItems="center"
                  gap="8px"
                  px="11px"
                  bg="ink"
                  borderWidth="1px"
                  borderColor={customerOpen ? 'gold' : 'line'}
                  textAlign="left"
                  _hover={{ borderColor: 'goldDim' }}
                  onClick={() => setCustomerOpen((value) => !value)}
                >
                  <Text
                    flex="1"
                    fontSize="12px"
                    color={customer ? 'textMain' : 'textFaint'}
                    truncate
                  >
                    {customer
                      ? `${customer.name} · ${customer.contactType} ${customer.contact}`
                      : '选择客户'}
                  </Text>
                  <icons.chevronDown
                    size={12}
                    color="var(--chakra-colors-textFaint)"
                  />
                </Box>
              </Field>

              {customerOpen ? (
                <>
                  <Box
                    position="fixed"
                    inset="0"
                    zIndex="8"
                    onClick={() => setCustomerOpen(false)}
                  />
                  <Box
                    position="absolute"
                    top="calc(100% + 4px)"
                    left="0"
                    right="0"
                    zIndex="9"
                    bg="ink"
                    borderWidth="1px"
                    borderColor="line"
                    boxShadow="0 18px 40px rgba(0,0,0,0.5)"
                    maxH="260px"
                    overflowY="auto"
                  >
                    {state.customers.map((item) => (
                      <Flex
                        as="button"
                        key={item.id}
                        width="full"
                        px="12px"
                        py="9px"
                        gap="8px"
                        align="center"
                        borderBottomWidth="1px"
                        borderColor="lineSoft"
                        _hover={{ bg: 'panelHi' }}
                        onClick={() => {
                          dispatch({
                            type: 'SET_GENERATION_FIELD',
                            field: 'customerId',
                            value: item.id,
                          });
                          setCustomerOpen(false);
                        }}
                      >
                        <Text fontSize="11px" color="textMain">
                          {item.name}
                        </Text>
                        <Box flex="1" />
                        <Text
                          fontFamily="mono"
                          fontSize="11px"
                          color="textFaint"
                        >
                          {item.contactType} {item.contact}
                        </Text>
                      </Flex>
                    ))}
                    <Flex
                      as="button"
                      width="full"
                      px="12px"
                      py="10px"
                      gap="7px"
                      align="center"
                      color="gold"
                      fontSize="11px"
                      onClick={() => {
                        setCustomerOpen(false);
                        dispatch({ type: 'START_NEW_CUSTOMER' });
                      }}
                    >
                      <icons.userPlus size={12} />
                      新建客户
                    </Flex>
                  </Box>
                </>
              ) : null}
            </Box>

            <Field id="note" label="备注" hint="仅本地可见">
              <TextInput
                id="note"
                placeholder="例如 2026-03 客诉补发"
                {...field('note')}
              />
            </Field>

            <Flex
              align="center"
              gap="12px"
              px="14px"
              py="12px"
              bg="ink"
              borderWidth="1px"
              borderColor="lineSoft"
              flexWrap="wrap"
            >
              <Box minW="0">
                <Text fontFamily="mono" fontSize="11px" color="textFaint">
                  签名预览 · SAMPLE
                </Text>
                <Text
                  fontFamily="mono"
                  fontSize="15px"
                  color="gold"
                  letterSpacing="0.06em"
                  mt="4px"
                >
                  LA4F-9C2D-7E1B-30AA
                </Text>
              </Box>
              <Box flex="1" />
              <Box textAlign="right">
                <Text fontFamily="mono" fontSize="11px" color="textFaint">
                  签发后状态
                </Text>
                <Text fontFamily="mono" fontSize="11px" color="gold" mt="3px">
                  已售出 · {customer?.name ?? '—'} · 参数锁定
                </Text>
              </Box>
            </Flex>
          </Flex>

          <Flex
            align="center"
            justify="space-between"
            gap="14px"
            px="18px"
            py="12px"
            borderTopWidth="1px"
            borderColor="lineSoft"
            flexWrap="wrap"
          >
            <Text fontFamily="mono" fontSize="11px" color="textFaint">
              客户、机器码及生效起止时间必填，生成即售出并锁定授权区间与机器码
            </Text>
            <KButton
              variant="primary"
              onClick={() => void handleGenerate(false)}
            >
              <icons.key size={12} />
              生成密钥
            </KButton>
          </Flex>
        </Panel>

        <Flex
          direction="column"
          gap="16px"
          width={{ base: 'full', md: '300px' }}
          flexShrink={0}
        >
          <Panel>
            <SectionHeader
              title="本次生成"
              subtitle="GENERATED"
              py="11px"
              px="18px"
            >
              {generated ? (
                <Text fontFamily="mono" fontSize="11px" color="jade">
                  1 枚 · 已售给{generated.name}
                </Text>
              ) : null}
            </SectionHeader>
            <Flex direction="column" gap="10px" px="18px" py="14px">
              <Flex align="center" gap="8px">
                <Box flex="1" minW="0">
                  <Text
                    fontFamily="mono"
                    fontSize="11px"
                    color="textMain"
                    wordBreak="break-all"
                  >
                    {state.lastGenerated?.serial ?? '—'}
                  </Text>
                </Box>
                <KButton
                  variant="secondary"
                  size="sm"
                  borderWidth="0"
                  px="4px"
                  color="gold"
                  onClick={() =>
                    state.lastGenerated
                      ? handleCopy(state.lastGenerated.serial)
                      : undefined
                  }
                >
                  复制
                </KButton>
              </Flex>
              <Text fontFamily="mono" fontSize="11px" color="textFaint">
                {generated
                  ? `已写入本地密钥库并售给${generated.name}，参数已锁定`
                  : '生成后自动写入本地密钥库，并绑定所选客户'}
              </Text>
            </Flex>
          </Panel>

          <Panel flex="1" display="flex" flexDirection="column">
            <SectionHeader title="签发规则" subtitle="SIGN RULES" />
            <Flex direction="column" gap="10px" px="18px" py="14px">
              {[
                ['签名方式', 'Ed25519 · 本机私钥'],
                ['格式', 'SS2 签名授权码'],
                ['绑定', '必填绑定机器码，一码一机'],
                ['有效期', '开始日期至结束日期 · 结束日当天有效'],
                ['使用设备', '一个授权码仅限绑定的一台设备使用'],
                ['售出', '生成即售出 · 参数锁定不可修改'],
              ].map(([name, value]) => (
                <Flex key={name} justify="space-between" gap="12px" minW="0">
                  <Text fontSize="11px" color="textFaint" flexShrink={0}>
                    {name}
                  </Text>
                  <Text
                    fontFamily="mono"
                    fontSize="11px"
                    color="textSub"
                    textAlign="right"
                  >
                    {value}
                  </Text>
                </Flex>
              ))}
            </Flex>
            <Box flex="1" />
            <Flex
              gap="10px"
              align="flex-start"
              px="18px"
              py="12px"
              borderTopWidth="1px"
              borderColor="lineSoft"
              color="textFaint"
            >
              <Box color="gold" flexShrink={0} mt="1px">
                <icons.info size={13} />
              </Box>
              <Text fontSize="11px" lineHeight="1.6">
                私钥仅存于本机，丢失后无法再次签发出可验签的序列号，请定期备份密钥库。
              </Text>
            </Flex>
          </Panel>
        </Flex>
      </Flex>
    </Flex>
  );
}
