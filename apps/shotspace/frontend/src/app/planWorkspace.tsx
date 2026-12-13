import { createContext, useContext } from 'react';
import type { Plan } from './planTypes';

export type PlanWorkspaceValue = {
  plan: Plan;
  planId: string;
  ordinal: number;
  refresh: () => Promise<void>;
  run: (action: () => Promise<unknown>, success: string) => Promise<boolean>;
  toastError: (message: string) => void;
};

export const PlanWorkspaceContext = createContext<PlanWorkspaceValue | null>(
  null,
);

export function usePlanWorkspace() {
  const value = useContext(PlanWorkspaceContext);
  if (!value) {
    throw new Error('PlanWorkspace 未初始化');
  }
  return value;
}
