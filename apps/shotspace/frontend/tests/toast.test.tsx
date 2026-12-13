import { ChakraProvider } from '@chakra-ui/react';
import { afterEach, describe, expect, test } from '@rstest/core';
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from '@testing-library/react';
import type { ToastTone } from '../src/app/types';
import { ToastProvider, useToast } from '../src/components/ui/Toast';
import { system } from '../src/theme/theme';

function ToastTrigger({ onAction }: { onAction?: () => void }) {
  const { pushToast } = useToast();
  const examples: {
    title: string;
    tone: ToastTone;
    description: string;
    action: string;
  }[] = [
    {
      title: '路线 03「打宝专线」已保存',
      tone: 'jade',
      description: '改动已作用于实例 01 – 03',
      action: '撤销',
    },
    {
      title: '步骤 05 未命中「传送员」',
      tone: 'red',
      description: '重试 2/3 · 3 秒后继续',
      action: '重试',
    },
    {
      title: '窗口 05 尺寸不匹配（1024 × 768）',
      tone: 'amber',
      description: '识别区域可能偏移，建议重新圈选',
      action: '重录',
    },
    {
      title: 'v1.5.0 已就绪',
      tone: 'blue',
      description: '关闭助手后安装，约 12 MB',
      action: '立即更新',
    },
  ];
  return (
    <>
      {examples.map((example) => (
        <button
          key={example.title}
          type="button"
          aria-label={`触发 ${example.title}`}
          onClick={() =>
            pushToast(example.title, {
              tone: example.tone,
              description: example.description,
              action: example.action,
              onAction,
            })
          }
        >
          {example.title}
        </button>
      ))}
    </>
  );
}

afterEach(() => {
  cleanup();
});

describe('toast', () => {
  test('renders the four designed tones with icon, description and actions', () => {
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <ToastTrigger />
        </ToastProvider>
      </ChakraProvider>,
    );

    for (const button of screen.getAllByRole('button')) {
      fireEvent.click(button);
    }

    const toasts = screen.getAllByRole('status');
    expect(toasts).toHaveLength(4);
    expect(toasts.map((toast) => toast.getAttribute('data-tone'))).toEqual([
      'jade',
      'red',
      'amber',
      'blue',
    ]);

    const success = toasts[0];
    expect(
      within(success).getByText('路线 03「打宝专线」已保存'),
    ).toBeInTheDocument();
    expect(
      within(success).getByText('改动已作用于实例 01 – 03'),
    ).toBeInTheDocument();
    expect(
      within(success).getByRole('img', { name: '成功' }),
    ).toBeInTheDocument();
    expect(
      within(success).getByRole('button', { name: '撤销' }),
    ).toBeInTheDocument();
    expect(
      within(success).getByRole('button', { name: '关闭通知' }),
    ).toBeInTheDocument();

    expect(
      within(toasts[1]).getByRole('img', { name: '失败' }),
    ).toBeInTheDocument();
    expect(
      within(toasts[2]).getByRole('img', { name: '警告' }),
    ).toBeInTheDocument();
    expect(
      within(toasts[3]).getByRole('img', { name: '提示' }),
    ).toBeInTheDocument();
  });

  test('runs actions and dismisses from the close button', () => {
    let actions = 0;
    render(
      <ChakraProvider value={system}>
        <ToastProvider>
          <ToastTrigger onAction={() => (actions += 1)} />
        </ToastProvider>
      </ChakraProvider>,
    );

    fireEvent.click(screen.getByRole('button', { name: '触发 v1.5.0 已就绪' }));
    const toast = screen.getByRole('status');
    fireEvent.click(within(toast).getByRole('button', { name: '立即更新' }));
    expect(actions).toBe(1);

    fireEvent.click(within(toast).getByRole('button', { name: '关闭通知' }));
    expect(screen.queryByRole('status')).toBeNull();
  });
});
