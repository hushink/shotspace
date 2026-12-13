import { queryOptions } from '@tanstack/react-query';
import {
  currentMap,
  events,
  hudRows,
  instances,
  routes,
  steps,
} from './mockData';
import {
  planLibrary,
  purchaseRows,
  recognitionItems,
  routeRows,
  templateRows,
} from './planData';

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

export const planLibraryQuery = queryOptions({
  queryKey: ['plans'],
  queryFn: () => resolveData(planLibrary),
  initialData: planLibrary,
});

export const templateRowsQuery = queryOptions({
  queryKey: ['plans', 'templates'],
  queryFn: () => resolveData(templateRows),
  initialData: templateRows,
});

export const recognitionItemsQuery = queryOptions({
  queryKey: ['plans', 'recognition-items'],
  queryFn: () => resolveData(recognitionItems),
  initialData: recognitionItems,
});

export const routeRowsQuery = queryOptions({
  queryKey: ['plans', 'routes'],
  queryFn: () => resolveData(routeRows),
  initialData: routeRows,
});

export const purchaseRowsQuery = queryOptions({
  queryKey: ['plans', 'purchase'],
  queryFn: () => resolveData(purchaseRows),
  initialData: purchaseRows,
});
