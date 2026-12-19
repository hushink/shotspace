import { afterEach, describe, expect, test } from '@rstest/core';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from '@testing-library/react';
import App from '../src/App';

afterEach(() => {
  cleanup();
});

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

async function renderApp() {
  render(<App />);
  await settle();
}

async function activate() {
  fireEvent.change(screen.getByLabelText('序列号'), {
    target: { value: 'LA4F-9C2E-71BD-30A6' },
  });
  fireEvent.click(screen.getByRole('button', { name: '激活并进入工作台' }));
  await settle();
}

async function navigate(label: string) {
  fireEvent.click(
    within(screen.getByRole('navigation', { name: '主导航' })).getByRole(
      'button',
      { name: label },
    ),
  );
  await settle();
}

describe('license lock', () => {
  test('blocks the app until a serial number is entered', async () => {
    await renderApp();

    expect(
      screen.getByRole('heading', { name: '需要激活才能使用' }),
    ).toBeInTheDocument();
    expect(screen.getByText('4F2A-91C7-BD30-8E55')).toBeInTheDocument();
    expect(screen.getByLabelText('序列号')).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '激活并进入工作台' }),
    ).toBeInTheDocument();
    expect(screen.queryByRole('navigation', { name: '主导航' })).toBeNull();
  });

  test('rejects an empty serial number', async () => {
    await renderApp();

    fireEvent.click(screen.getByRole('button', { name: '激活并进入工作台' }));

    expect(screen.getByText('请输入序列号')).toBeInTheDocument();
    expect(
      screen.getByRole('heading', { name: '需要激活才能使用' }),
    ).toBeInTheDocument();
  });

  test('exposes the window controls on the lock screen', async () => {
    await renderApp();

    for (const label of ['最小化', '最大化或还原', '关闭窗口']) {
      fireEvent.click(screen.getByRole('button', { name: label }));
    }
  });
});

describe('app shell', () => {
  test('activates into the workbench', async () => {
    await renderApp();
    await activate();

    expect(
      screen.getByRole('heading', { name: '地狱杀神 · 谁家小猪' }),
    ).toBeInTheDocument();
    expect(screen.getByText('5 个实例')).toBeInTheDocument();
    expect(
      screen.getByRole('navigation', { name: '主导航' }),
    ).toBeInTheDocument();
  });

  test('navigates between workbench, plans and license', async () => {
    await renderApp();
    await activate();

    await navigate('进图方案');
    expect(screen.getByRole('heading', { name: '方案库' })).toBeInTheDocument();
    expect(screen.getByText('主号日常')).toBeInTheDocument();
    expect(screen.getByText('夜间挂机')).toBeInTheDocument();
    expect(screen.getByText('打宝专线')).toBeInTheDocument();

    await navigate('授权');
    expect(
      screen.getByRole('heading', { name: '授权与设备' }),
    ).toBeInTheDocument();
    expect(screen.getByText('PRO · 365 天')).toBeInTheDocument();
    expect(screen.getByText('4F2A-91C7-BD30-8E55')).toBeInTheDocument();

    await navigate('工作台');
    expect(
      screen.getByRole('heading', { name: '地狱杀神 · 谁家小猪' }),
    ).toBeInTheDocument();
  });

  test('toggles the takeover service', async () => {
    await renderApp();
    await activate();

    const serviceSwitch = screen.getByRole('switch', {
      name: '自动接管服务',
    });
    const serviceState = screen.getByTestId('service-state');
    expect(serviceSwitch).toHaveAttribute('aria-checked', 'true');
    expect(serviceState).toHaveTextContent('运行中');

    fireEvent.click(serviceSwitch);
    expect(serviceSwitch).toHaveAttribute('aria-checked', 'false');
    expect(serviceState).toHaveTextContent('待启用');

    fireEvent.click(serviceSwitch);
    expect(serviceSwitch).toHaveAttribute('aria-checked', 'true');
  });

  test('starting the service opens the workbench', async () => {
    await renderApp();
    await activate();
    await navigate('进图方案');

    const serviceSwitch = screen.getByRole('switch', {
      name: '自动接管服务',
    });
    fireEvent.click(serviceSwitch);
    expect(screen.getByRole('heading', { name: '方案库' })).toBeInTheDocument();

    fireEvent.click(serviceSwitch);
    await settle();
    expect(
      screen.getByRole('heading', { name: '地狱杀神 · 谁家小猪' }),
    ).toBeInTheDocument();
  });

  test('selects another instance and updates the detail panel', async () => {
    await renderApp();
    await activate();

    const second = screen
      .getAllByRole('button', { name: /雷霆二区/ })
      .at(0) as HTMLElement;
    fireEvent.click(second);

    expect(
      screen.getByRole('heading', { name: '雷霆二区 · 云中鹤' }),
    ).toBeInTheDocument();
  });
});

describe('workbench', () => {
  test('shows progress, HUD and the event stream', async () => {
    await renderApp();
    await activate();

    expect(screen.getByText('06 / 12')).toBeInTheDocument();
    expect(screen.getByText('21139406 / 21139406')).toBeInTheDocument();
    expect(screen.getByText('传送 · 盟重省')).toBeInTheDocument();
    expect(screen.getByText('21:02:31')).toBeInTheDocument();
    expect(screen.getByText('01 白天刷图')).toBeInTheDocument();
  });
});
