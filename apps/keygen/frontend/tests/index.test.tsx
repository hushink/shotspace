import { afterEach, describe, expect, test } from '@rstest/core';
import {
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

function navigate(label: string) {
  fireEvent.click(
    within(screen.getByRole('navigation')).getByRole('button', {
      name: label,
    }),
  );
}

function keyRow(serial: string): HTMLElement {
  return screen.getByText(serial).closest('[role="row"]') as HTMLElement;
}

describe('keygen shell', () => {
  test('shows the overview statistics and recent keys', () => {
    render(<App />);

    expect(screen.getByText('传奇助手')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: '概览' })).toBeInTheDocument();
    expect(screen.getByText('已签发')).toBeInTheDocument();
    expect(screen.getByText('7 天内到期')).toBeInTheDocument();
    expect(screen.getByText('LA4F-9C2D-7E1B-30AA')).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: '查看全部 →' }),
    ).toBeInTheDocument();
  });

  test('navigates between the main sections', () => {
    render(<App />);

    navigate('生成密钥');
    expect(
      screen.getByRole('heading', { name: '生成密钥' }),
    ).toBeInTheDocument();

    navigate('密钥管理');
    expect(
      screen.getByRole('heading', { name: '密钥管理' }),
    ).toBeInTheDocument();

    navigate('客户管理');
    expect(
      screen.getByRole('heading', { name: '客户管理' }),
    ).toBeInTheDocument();

    navigate('概览');
    expect(screen.getByRole('heading', { name: '概览' })).toBeInTheDocument();
  });

  test('exposes the window controls', () => {
    render(<App />);

    fireEvent.click(screen.getByRole('button', { name: '最小化' }));
    fireEvent.click(screen.getByRole('button', { name: '最大化' }));
    fireEvent.click(screen.getByRole('button', { name: '关闭窗口' }));
  });
});

describe('generate key', () => {
  test('opens the native picker from either date button', () => {
    render(<App />);
    navigate('生成密钥');
    fireEvent.click(screen.getByRole('button', { name: '清空' }));

    expect(screen.getByText('一个授权码仅限绑定的一台设备使用')).toBeInTheDocument();
    expect(screen.getAllByText('yyyy-mm-dd')).toHaveLength(2);
    expect(screen.queryByLabelText('窗口额度')).not.toBeInTheDocument();

    for (const [label, picker] of [
      ['生效开始时间（必填）', '选择生效开始日期'],
      ['生效截止时间（必填）', '选择生效结束日期'],
    ]) {
      const input = screen.getByLabelText(label);
      let opened = 0;
      Object.defineProperty(input, 'showPicker', {
        value: () => { opened += 1; },
      });
      fireEvent.click(screen.getByRole('button', { name: picker }));
      expect(opened).toBe(1);
    }
  });

  test('calculates the inclusive end date from authorization days', () => {
    render(<App />);
    navigate('生成密钥');
    fireEvent.click(screen.getByRole('button', { name: '清空' }));

    const duration = screen.getByLabelText('授权天数（自动计算结束日期）');
    expect(duration).toBeDisabled();
    fireEvent.change(screen.getByLabelText('生效开始时间（必填）'), {
      target: { value: '2026-12-20' },
    });
    fireEvent.change(screen.getByLabelText('生效开始时分秒'), {
      target: { value: '08:30:15' },
    });
    expect(screen.getByLabelText('生效开始时分秒')).toHaveValue('08:30:15');
    fireEvent.change(duration, { target: { value: '30' } });
    expect(screen.getByLabelText('生效截止时间（必填）')).toHaveValue('2027-01-18');
    expect(screen.getByLabelText('生效截止时分秒')).toHaveValue('23:59:59');
    expect(duration).toHaveValue(30);

    fireEvent.change(screen.getByLabelText('生效截止时间（必填）'), {
      target: { value: '2027-01-20' },
    });
    expect(duration).toHaveValue(32);
    fireEvent.change(screen.getByLabelText('生效截止时分秒'), {
      target: { value: '12:34:56' },
    });
    expect(screen.getByLabelText('生效截止时分秒')).toHaveValue('12:34:56');
  });

  test('generates and exports a key for the selected customer', () => {
    render(<App />);
    navigate('生成密钥');

    fireEvent.click(screen.getByRole('button', { name: '生成并导出' }));

    expect(
      screen.getByText('密钥已生成并导出 · 已售给老张'),
    ).toBeInTheDocument();
    expect(screen.getByText(/本次生成/)).toBeInTheDocument();

    navigate('密钥管理');
    expect(screen.getByText(/共 3 枚/)).toBeInTheDocument();
  });

  test('clears the signing parameters', () => {
    render(<App />);
    navigate('生成密钥');

    fireEvent.click(screen.getByRole('button', { name: '清空' }));

    expect(screen.getByLabelText('绑定机器码（必填）')).toHaveValue('');
    expect(screen.getByLabelText('生效开始时间（必填）')).toHaveValue('');
    expect(screen.getByLabelText('生效截止时间（必填）')).toHaveValue('');
    expect(screen.queryByText('7A2E-1F90-4C33-B8D1')).not.toBeInTheDocument();
  });

  test('requires customer and machine code before generating', () => {
    render(<App />);
    navigate('生成密钥');

    fireEvent.change(screen.getByLabelText('绑定机器码（必填）'), {
      target: { value: '' },
    });
    fireEvent.click(screen.getByRole('button', { name: '生成并导出' }));

    expect(screen.getByText('请填写客户与机器码后生成')).toBeInTheDocument();
    expect(
      screen.getByRole('heading', { name: '生成密钥' }),
    ).toBeInTheDocument();
  });
});

describe('key management', () => {
  test('filters keys by search term and expiry status', () => {
    render(<App />);
    navigate('密钥管理');

    fireEvent.change(screen.getByRole('searchbox', { name: '搜索密钥' }), {
      target: { value: '阿凯' },
    });
    expect(screen.getByText('D1E8-77B4-2C09-AB33')).toBeInTheDocument();
    expect(screen.queryByText('LA4F-9C2D-7E1B-30AA')).not.toBeInTheDocument();

    fireEvent.change(screen.getByRole('searchbox', { name: '搜索密钥' }), {
      target: { value: '' },
    });
    fireEvent.click(screen.getByRole('button', { name: /已过期/ }));

    expect(screen.getByText('D1E8-77B4-2C09-AB33')).toBeInTheDocument();
    expect(screen.getByText('LA4F-9C2D-7E1B-30AA')).toBeInTheDocument();
  });

  test('opens a compact key detail and confirms a copied serial', async () => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: async (_value: string) => undefined },
    });
    render(<App />);
    navigate('密钥管理');

    fireEvent.click(
      within(keyRow('LA4F-9C2D-7E1B-30AA')).getByRole('button', {
        name: '查看',
      }),
    );

    expect(
      screen.getByRole('heading', { name: 'LA4F-9C2D-7E1B-30AA' }),
    ).toBeInTheDocument();
    expect(screen.getByText('4F2A-91C7-BD30-8E55')).toBeInTheDocument();

    expect(screen.getByRole('button', { name: '返回列表' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '复制密钥' }));
    expect(await screen.findByText('已复制')).toBeInTheDocument();
  });

  test('deletes a key after confirmation', () => {
    render(<App />);
    navigate('密钥管理');

    fireEvent.click(
      within(keyRow('LA4F-9C2D-7E1B-30AA')).getByRole('button', {
        name: '删除',
      }),
    );

    const dialog = screen.getByRole('dialog');
    expect(
      within(dialog).getByRole('heading', { name: '删除密钥' }),
    ).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: '确认删除' }));

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(screen.queryByText('LA4F-9C2D-7E1B-30AA')).not.toBeInTheDocument();
    expect(screen.getByText('密钥已删除')).toBeInTheDocument();
  });
});

describe('customers', () => {
  test('selects a customer and opens the purchased key list', () => {
    render(<App />);
    navigate('客户管理');

    const panel = screen.getByTestId('customer-detail-panel');
    expect(
      within(panel).getByRole('heading', { name: '老张' }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '查看客户 阿凯' }));
    expect(
      within(panel).getByRole('heading', { name: '阿凯' }),
    ).toBeInTheDocument();
    expect(within(panel).getByText('QQ 8845-1123')).toBeInTheDocument();

    const customerTable = screen.getByTestId('customer-table');
    const akaiRow = within(customerTable)
      .getByText('QQ 8845-1123')
      .closest('[role="row"]') as HTMLElement;
    fireEvent.click(within(akaiRow).getByRole('button', { name: '查看密钥' }));
    expect(screen.getByRole('heading', { name: '阿凯' })).toBeInTheDocument();
    expect(screen.getByText('QQ 8845-1123')).toBeInTheDocument();
  });

  test('creates a new customer and opens the profile', () => {
    render(<App />);
    navigate('客户管理');
    fireEvent.click(screen.getByRole('button', { name: '新建客户' }));

    for (const label of ['游戏账号', '区服', '角色名', '备用联系方式', '内部标签', '性别', '年龄', '地区 / 时区（可选）']) {
      expect(screen.queryByText(label)).not.toBeInTheDocument();
    }

    fireEvent.change(screen.getByLabelText('客户名（必填）'), {
      target: { value: '测试客户' },
    });
    fireEvent.change(screen.getByLabelText('联系方式（必填）'), {
      target: { value: 'wx_test' },
    });
    fireEvent.click(screen.getByRole('button', { name: '创建客户' }));

    expect(
      screen.getByRole('heading', { name: '测试客户' }),
    ).toBeInTheDocument();
    expect(screen.getByText('微信 wx_test')).toBeInTheDocument();
    expect(screen.queryByText('游戏账号')).not.toBeInTheDocument();
    expect(screen.getByText('客户已创建')).toBeInTheDocument();
  });

  test('keeps the customer form open when required fields are empty', () => {
    render(<App />);
    navigate('客户管理');
    fireEvent.click(screen.getByRole('button', { name: '新建客户' }));

    fireEvent.click(screen.getByRole('button', { name: '创建客户' }));

    expect(
      screen.getByText('请填写客户名与联系方式'),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('heading', { name: '新建客户' }),
    ).toBeInTheDocument();
  });

  test('edits an existing customer', () => {
    render(<App />);
    navigate('客户管理');
    const customerTable = screen.getByTestId('customer-table');
    const laozhangRow = within(customerTable)
      .getByText('微信 wx_laozhang')
      .closest('[role="row"]') as HTMLElement;
    fireEvent.click(
      within(laozhangRow).getByRole('button', { name: '查看密钥' }),
    );
    fireEvent.click(screen.getByRole('button', { name: '编辑客户' }));

    fireEvent.change(screen.getByLabelText('客户名（必填）'), {
      target: { value: '老张头' },
    });
    fireEvent.click(screen.getByRole('button', { name: '保存修改' }));

    expect(screen.getByRole('heading', { name: '老张头' })).toBeInTheDocument();
    expect(screen.getByText('客户资料已保存')).toBeInTheDocument();
  });

  test('deletes a customer after confirmation', () => {
    render(<App />);
    navigate('客户管理');
    fireEvent.click(screen.getByRole('button', { name: '查看客户 老张' }));
    fireEvent.click(screen.getByRole('button', { name: '编辑' }));

    fireEvent.click(screen.getByRole('button', { name: '删除客户' }));
    const dialog = screen.getByRole('dialog');
    expect(
      within(dialog).getByRole('heading', { name: '删除客户' }),
    ).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: '确认删除' }));

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(screen.getByText('客户已删除')).toBeInTheDocument();
    const table = screen.getByTestId('customer-table');
    expect(within(table).queryByText('老张')).not.toBeInTheDocument();
  });

  test('starts key generation with the customer preselected', () => {
    render(<App />);
    navigate('客户管理');
    const customerTable = screen.getByTestId('customer-table');
    const laozhangRow = within(customerTable)
      .getByText('微信 wx_laozhang')
      .closest('[role="row"]') as HTMLElement;
    fireEvent.click(
      within(laozhangRow).getByRole('button', { name: '查看密钥' }),
    );
    fireEvent.click(screen.getByRole('button', { name: '新增密钥' }));

    expect(
      screen.getByRole('heading', { name: '生成密钥' }),
    ).toBeInTheDocument();
    expect(screen.getByText('老张 · 微信 wx_laozhang')).toBeInTheDocument();
  });
});
