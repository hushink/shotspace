import { afterEach, describe, expect, test } from '@rstest/core';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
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

async function selectScenario(value: string) {
  fireEvent.change(screen.getByLabelText('场景预览'), {
    target: { value },
  });
  await settle();
}

describe('design fidelity', () => {
  test('license lock renders the framed activation layout', async () => {
    await renderApp();

    expect(screen.getByText('窗口已锁定')).toBeInTheDocument();
    expect(screen.getByText('本机机器码')).toBeInTheDocument();
    expect(screen.getByText('授权状态')).toBeInTheDocument();
    expect(screen.getByText('设备')).toBeInTheDocument();
    expect(screen.getByText('有效期')).toBeInTheDocument();
    expect(screen.queryByText('v1.4.0 · 离线验签 · 序列号仅存本地')).toBeNull();
  });

  test('workbench live shows runtime status and round banner actions', async () => {
    await renderApp();
    await activate();

    expect(screen.getByText('运行状态')).toBeInTheDocument();
    expect(screen.getByText('角色状态')).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '下一方案' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '暂停本轮' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '查看日志' }),
    ).toBeInTheDocument();
  });

  test('plan shell shows the library and scope summary', async () => {
    await renderApp();
    await activate();
    await selectScenario('planBinding');

    expect(screen.getByText('PLAN LIBRARY · 3 个方案')).toBeInTheDocument();
    expect(screen.getByText('配置摘要 · SCOPE')).toBeInTheDocument();
    expect(screen.getByText('应用范围')).toBeInTheDocument();
  });

  test('authorization page shows the activation journal', async () => {
    await renderApp();
    await activate();
    fireEvent.click(screen.getByRole('button', { name: '授权' }));
    await settle();

    expect(
      screen.getByRole('heading', { name: '授权与设备' }),
    ).toBeInTheDocument();
    expect(screen.getByText('激活记录')).toBeInTheDocument();
    expect(screen.getByText('激活策略')).toBeInTheDocument();
    expect(screen.getByText('窗口额度')).toBeInTheDocument();
  });

  test('template detail exposes the parse test footer', async () => {
    await renderApp();
    await activate();
    await selectScenario('planTemplates');
    fireEvent.click(screen.getByRole('button', { name: /总HP/ }));

    expect(screen.getByText('来源 · 继承「默认模板」')).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '测试识别' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '保存规则' }),
    ).toBeInTheDocument();
  });

  test('settings page shows the log and reminder panel', async () => {
    await renderApp();
    await activate();
    await selectScenario('planSettings');

    expect(screen.getByText('日志与提醒')).toBeInTheDocument();
    expect(screen.getByText('触发顺序')).toBeInTheDocument();
    expect(screen.getByText('连续无怪')).toBeInTheDocument();
  });

  test('routes page shows the add-route hint', async () => {
    await renderApp();
    await activate();
    await selectScenario('planRoutes');

    expect(
      screen.getByText('添加路线（方案内可有多条路线，按顺序轮转）'),
    ).toBeInTheDocument();
  });

  test('purchase page shows replenishment rules', async () => {
    await renderApp();
    await activate();
    await selectScenario('planPurchase');

    expect(screen.getByText('补货规则')).toBeInTheDocument();
    expect(
      screen.getByText('按清单顺序执行，金币不足时跳过并记录'),
    ).toBeInTheDocument();
  });
});
