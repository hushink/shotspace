import { ChakraProvider } from '@chakra-ui/react';
import { afterEach, describe, expect, test } from '@rstest/core';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { ToastProvider } from '../src/components/ui/Toast';
import { installMockInvoke } from './fixtures/plans';
import { RealAuthorizationPage } from '../src/features/authorization/RealAuthorizationPage';
import { system } from '../src/theme/theme';

afterEach(cleanup);

describe('device-bound authorization', () => {
  test('shows the bound device without a window quota', () => {
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <RealAuthorizationPage
          status={{
            mode: 'active',
            plan: 'pro',
            windows: 1,
            expiresOn: '2027-12-19',
            daysLeft: 365,
            machineCode: 'SS-AAAA-BBBB-CCCC-DDDD-1111-2222-3333-4444',
          }}
          onChangeKey={() => undefined}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    expect(screen.getByText('仅限当前设备')).toBeInTheDocument();
    expect(screen.queryByText('窗口额度')).not.toBeInTheDocument();
  });

  test('confirms a copied machine code', async () => {
    const copied: string[] = [];
    const restoreInvoke = installMockInvoke(async (command, args) => {
      if (command === 'plugin:clipboard-manager|write_text') {
        copied.push(String(args?.text));
      }
      return null;
    });
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <RealAuthorizationPage
            status={{
              mode: 'active',
              plan: 'pro',
              windows: 1,
              expiresOn: '2027-12-19',
              daysLeft: 365,
              machineCode: 'SS-AAAA-BBBB-CCCC-DDDD-1111-2222-3333-4444',
            }}
            onChangeKey={() => undefined}
          />
        </ToastProvider>
      </ChakraProvider>,
    );

    fireEvent.click(screen.getByRole('button', { name: '复制机器码' }));
    expect(await screen.findByRole('button', { name: '已复制' })).toBeInTheDocument();
    expect(copied).toEqual(['SS-AAAA-BBBB-CCCC-DDDD-1111-2222-3333-4444']);
    restoreInvoke();
  });
});
