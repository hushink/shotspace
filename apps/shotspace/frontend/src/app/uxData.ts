import type { StatusExample, ToastExample } from './types';

export const toastExamples: ToastExample[] = [
  {
    message: '窗口 01 已绑定 · 已载入方案 05（20 步）',
    time: '刚刚 · 自动保存',
    action: '撤销',
  },
  {
    message: '购买清单已保存 · 立即作用于运行中的窗口',
    time: '刚刚 · 自动保存',
    action: '查看',
  },
  {
    message: '步骤 05 失败 · 3 秒后自动重试（2/3）',
    time: '刚刚 · 自动保存',
    action: '处理',
  },
  {
    message: '已复制「夜间挂机」为「夜间挂机 2」',
    time: '刚刚 · 可在窗口绑定中分配',
    action: '撤销',
  },
  {
    message: '方案数量已达上限 20，先删除不用的方案',
    time: '刚刚 · 未写入任何改动',
    action: '去清理',
  },
  { message: '服务已暂停 · 全部实例停止', time: '21:06:02', action: '撤销' },
];

export const statusMatrix: StatusExample[] = [
  {
    name: '运行中',
    trigger: '至少一个窗口在执行',
    feedback: '侧栏进度实时刷新，托盘图标绿色',
    tone: 'jade',
  },
  {
    name: '待运行',
    trigger: '轮转等待：上一方案收尾或错峰等待',
    feedback: '显示线内下一方案与预计开始时间',
    tone: 'amber',
  },
  {
    name: '异常',
    trigger: '步骤失败或窗口丢失',
    feedback: '3 秒自动重试，超出次数后暂停该窗口',
    tone: 'red',
  },
  {
    name: '只读',
    trigger: '授权过期 · 宽限期内',
    feedback: '可查看配置与日志，运行按钮置灰',
    tone: 'faint',
  },
  {
    name: '已锁定',
    trigger: '未激活或宽限结束',
    feedback: '仅保留激活入口，本地数据保留',
    tone: 'faint',
  },
];

export const updateNotes = [
  {
    tag: 'NEW',
    text: '窗口匹配规则支持 AND / OR 组合与正则，进程改名后仍可识别',
  },
  { tag: 'NEW', text: '新增多窗口并发与错峰控制，可暂停或隔离单个窗口' },
  { tag: 'FIX', text: '修复离线激活在断网环境下的验签失败' },
  { tag: 'OPT', text: '战斗识别延迟降低约 18%，单轮耗时减少 7%' },
  { tag: 'OPT', text: '增量更新支持断点续传与失败回滚' },
];

export const brandSizes = [
  { size: '512 × 512', label: '主标 · 圆角 22%' },
  { size: '256 px', label: '桌面快捷方式' },
  { size: '128 px', label: '安装包' },
  { size: '64 px', label: '任务栏' },
  { size: '32 px', label: '任务栏 · 小' },
  { size: '16 px', label: '托盘' },
];

export const dangerDialog = {
  title: '删除步骤 2？',
  description: '删除后不可撤销，方案 05 的后续步骤会自动前移。',
  item: '传送 · 混沌世界 → ★元素王座★',
};
