import type { Scenario } from './types';

export function scenarioPath(scenario: Scenario, activated = true): string {
  if (scenario === 'app') return activated ? '/workbench' : '/';
  if (scenario === 'licenseLock') return '/license/lock';
  if (scenario === 'licenseGrace') return '/license/grace';
  if (scenario === 'licenseChange') return '/license/change';
  if (scenario === 'workbenchLive') return '/workbench';
  if (scenario === 'workbenchUnbound') return '/workbench/unbound';
  if (scenario === 'workbenchSettled') return '/workbench/settled';
  if (scenario === 'workbenchRandom') return '/workbench/random';
  if (scenario === 'workbenchAi') return '/workbench/ai';
  if (scenario.startsWith('plan')) {
    const section = scenario.slice('plan'.length).toLowerCase();
    return `/plans/01/${section}`;
  }
  if (scenario === 'update') return '/update';
  if (scenario === 'feedback') return '/feedback';
  if (scenario === 'brand') return '/brand';
  return '/workbench';
}

export const scenarioOptions: { value: Scenario; label: string }[] = [
  { value: 'app', label: '正常应用' },
  { value: 'licenseLock', label: '授权 · 未激活' },
  { value: 'licenseGrace', label: '授权 · 宽限期只读' },
  { value: 'licenseChange', label: '授权 · 更换密钥' },
  { value: 'workbenchLive', label: '工作台 · 实时运行' },
  { value: 'workbenchUnbound', label: '工作台 · 未绑定' },
  { value: 'workbenchSettled', label: '工作台 · 本轮完成' },
  { value: 'workbenchRandom', label: '工作台 · 随机轮转' },
  { value: 'workbenchAi', label: '工作台 · AI 自动' },
  { value: 'planBinding', label: '方案 · 窗口绑定' },
  { value: 'planRules', label: '方案 · 匹配规则' },
  { value: 'planRoutes', label: '方案 · 进图路线' },
  { value: 'planPurchase', label: '方案 · 购买物品' },
  { value: 'planSettings', label: '方案 · 其他设置' },
  { value: 'planTemplates', label: '方案 · 地图模板' },
  { value: 'update', label: '更新 · 发现新版本' },
  { value: 'feedback', label: '弹窗与反馈' },
  { value: 'brand', label: '品牌图标' },
];
