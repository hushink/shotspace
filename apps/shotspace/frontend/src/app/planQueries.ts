import { queryOptions } from '@tanstack/react-query';
import { planApi } from './planApi';

export const planLibraryQuery = queryOptions({
  queryKey: ['plans'],
  queryFn: planApi.loadLibrary,
});

export const globalTemplatesQuery = queryOptions({
  queryKey: ['globalTemplates'],
  queryFn: planApi.loadGlobalTemplates,
});

export function planQuery(planId: string | undefined) {
  return queryOptions({
    queryKey: ['plans', planId],
    queryFn: () => (planId ? planApi.loadPlan(planId) : Promise.resolve(null)),
    enabled: Boolean(planId),
  });
}

export const planQueryKey = (planId: string) => ['plans', planId] as const;
