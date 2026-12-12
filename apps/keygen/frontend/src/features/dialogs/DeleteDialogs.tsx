import { Flex, Text } from '@chakra-ui/react';
import { useApp } from '../../app/AppContext';
import { icons } from '../../components/ui/Icons';
import { KButton, Modal } from '../../components/ui/Primitives';

export function DeleteKeyDialog() {
  const { state, dispatch } = useApp();
  if (state.dialog !== 'delete-key') return null;

  const key = state.keys.find((item) => item.id === state.selectedKeyId);
  if (!key) return null;
  const customer = state.customers.find((item) => item.id === key.customerId);

  return (
    <Modal
      title="删除密钥"
      tone="danger"
      onClose={() => dispatch({ type: 'CLOSE_DIALOG' })}
      footer={
        <>
          <KButton
            variant="secondary"
            onClick={() => dispatch({ type: 'CLOSE_DIALOG' })}
          >
            取消
          </KButton>
          <KButton
            variant="danger"
            onClick={() => dispatch({ type: 'CONFIRM_DELETE_KEY' })}
          >
            确认删除
          </KButton>
        </>
      }
    >
      <Text
        fontFamily="mono"
        fontSize="13px"
        color="textMain"
        letterSpacing="1.5px"
      >
        {key.serial}
      </Text>
      <Text mt="12px" fontSize="10px" color="textSub" lineHeight="1.7">
        删除只移除本地记录，已导出的序列号仍可被客户端离线验签；删除后不可恢复。
      </Text>
      <Flex direction="column" gap="5px" mt="12px" px="12px" py="9px" bg="ink">
        <Text fontFamily="mono" fontSize="9px" color="textFaint">
          已售出 · {customer?.name ?? '—'} ·{' '}
          {key.machine
            ? `已绑定 ${key.machine.slice(0, 4)}-…-${key.machine.slice(-4)}`
            : '未绑定机器码'}
        </Text>
        <Flex align="center" gap="6px" color="amber">
          <icons.info size={12} />
          <Text fontSize="9.5px">
            删除后客户手中的序列号仍可离线验签，请确认再删
          </Text>
        </Flex>
      </Flex>
    </Modal>
  );
}

export function DeleteCustomerDialog() {
  const { state, dispatch } = useApp();
  if (state.dialog !== 'delete-customer') return null;

  const customer = state.customers.find(
    (item) => item.id === state.selectedCustomerId,
  );
  if (!customer) return null;

  return (
    <Modal
      title="删除客户"
      tone="danger"
      onClose={() => dispatch({ type: 'CLOSE_DIALOG' })}
      footer={
        <>
          <KButton
            variant="secondary"
            onClick={() => dispatch({ type: 'CLOSE_DIALOG' })}
          >
            取消
          </KButton>
          <KButton
            variant="danger"
            onClick={() => dispatch({ type: 'CONFIRM_DELETE_CUSTOMER' })}
          >
            确认删除
          </KButton>
        </>
      }
    >
      <Text fontFamily="heading" fontSize="20px" color="textMain">
        {customer.name}
      </Text>
      <Text mt="10px" fontSize="10px" color="textSub" lineHeight="1.7">
        删除客户会同时移除其本地密钥记录；已导出的序列号仍可被客户端离线验签，删除后不可恢复。
      </Text>
      <Flex
        align="center"
        gap="6px"
        mt="12px"
        px="12px"
        py="9px"
        bg="ink"
        color="amber"
      >
        <icons.info size={12} />
        <Text fontSize="9.5px">
          该客户名下有 {customer.purchasedCount} 枚密钥记录
        </Text>
      </Flex>
    </Modal>
  );
}

export function AppDialogs() {
  return (
    <>
      <DeleteKeyDialog />
      <DeleteCustomerDialog />
    </>
  );
}
