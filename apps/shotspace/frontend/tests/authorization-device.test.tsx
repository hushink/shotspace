import { ChakraProvider } from '@chakra-ui/react';
import { afterEach, describe, expect, test } from '@rstest/core';
import { cleanup, render, screen } from '@testing-library/react';
import { RealAuthorizationPage } from '../src/features/authorization/RealAuthorizationPage';
import { system } from '../src/theme/theme';

afterEach(cleanup);

describe('device-bound authorization', () => {
  test('shows the bound device without a window quota', () => {
    render(
      <ChakraProvider value={system}>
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
      </ChakraProvider>,
    );

    expect(screen.getByText('仅限当前设备')).toBeInTheDocument();
    expect(screen.queryByText('窗口额度')).not.toBeInTheDocument();
  });
});
