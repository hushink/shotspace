import { queryOptions } from '@tanstack/react-query';
import {
  currentMap,
  events,
  hudRows,
  instances,
  routes,
  settledSteps,
  steps,
} from './mockData';

async function resolveData<T>(value: T): Promise<T> {
  return value;
}

export const instancesQuery = queryOptions({
  queryKey: ['instances'],
  queryFn: () => resolveData(instances),
  initialData: instances,
});

export const routesQuery = queryOptions({
  queryKey: ['runtime', 'routes'],
  queryFn: () => resolveData(routes),
  initialData: routes,
});

export const stepsQuery = queryOptions({
  queryKey: ['runtime', 'steps'],
  queryFn: () => resolveData(steps),
  initialData: steps,
});

export const settledStepsQuery = queryOptions({
  queryKey: ['runtime', 'steps', 'settled'],
  queryFn: () => resolveData(settledSteps),
  initialData: settledSteps,
});

export const eventsQuery = queryOptions({
  queryKey: ['runtime', 'events'],
  queryFn: () => resolveData(events),
  initialData: events,
});

export const hudQuery = queryOptions({
  queryKey: ['runtime', 'hud'],
  queryFn: () => resolveData({ rows: hudRows, map: currentMap }),
  initialData: { rows: hudRows, map: currentMap },
});
