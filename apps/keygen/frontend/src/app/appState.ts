import { initialCustomers, initialGeneration, initialKeys } from './mockData';
import type {
  Customer,
  CustomerForm,
  DialogType,
  GenerationForm,
  KeyFilter,
  KeyStatus,
  LastGenerated,
  LicenseKey,
  Route,
  StoreSnapshot,
  StoreStats,
  ToastMessage,
} from './types';

export interface AppState {
  route: Route;
  keys: LicenseKey[];
  customers: Customer[];
  selectedKeyId: string;
  selectedCustomerId: string;
  keyFilter: KeyFilter;
  search: string;
  generation: GenerationForm;
  lastGenerated: LastGenerated | null;
  customerForm: CustomerForm;
  dialog: DialogType;
  toast: ToastMessage | null;
  stats: StoreStats;
}

export const emptyCustomerForm: CustomerForm = {
  name: '',
  gender: '保密',
  age: '',
  region: '',
  gameAccount: '',
  server: '',
  role: '',
  backup: '',
  contactType: '微信',
  contact: '',
  note: '',
  tags: [],
};

export const initialState: AppState = {
  route: 'overview',
  keys: initialKeys,
  customers: initialCustomers,
  selectedKeyId: 'k1',
  selectedCustomerId: 'c1',
  keyFilter: 'all',
  search: '',
  generation: initialGeneration,
  lastGenerated: { serial: '7A2E-1F90-4C33-B8D1', customerId: 'c1' },
  customerForm: emptyCustomerForm,
  dialog: null,
  toast: null,
  stats: {
    totalKeys: 128,
    activeKeys: 109,
    expiringKeys: 6,
    expiredKeys: 13,
    totalCustomers: 46,
    newCustomers: 5,
    repeatCustomers: 12,
    expiringCustomers: 9,
  },
};

export type AppAction =
  | { type: 'NAVIGATE'; route: Route }
  | { type: 'SELECT_CUSTOMER'; id: string }
  | { type: 'OPEN_KEY'; id: string }
  | { type: 'VIEW_CUSTOMER'; id: string }
  | { type: 'SET_KEY_FILTER'; filter: KeyFilter }
  | { type: 'SET_KEY_SEARCH'; search: string }
  | { type: 'SET_GENERATION_FIELD'; field: keyof GenerationForm; value: string }
  | { type: 'RESET_GENERATION' }
  | { type: 'APPLY_PRESET'; plan: string; days: number; windows: number }
  | { type: 'GENERATE_KEY'; exported: boolean }
  | { type: 'GENERATE_FOR_CUSTOMER'; id: string }
  | { type: 'START_NEW_CUSTOMER' }
  | { type: 'START_EDIT_CUSTOMER' }
  | {
      type: 'SET_CUSTOMER_FIELD';
      field: keyof CustomerForm;
      value: string | string[];
    }
  | { type: 'SAVE_CUSTOMER' }
  | { type: 'REQUEST_DELETE_KEY'; id: string }
  | { type: 'REQUEST_DELETE_CUSTOMER' }
  | { type: 'CONFIRM_DELETE_KEY' }
  | { type: 'CONFIRM_DELETE_CUSTOMER' }
  | { type: 'CLOSE_DIALOG' }
  | {
      type: 'HYDRATE';
      snapshot: StoreSnapshot;
      lastGenerated?: LastGenerated | null;
    }
  | { type: 'SHOW_TOAST'; message: string; tone?: ToastMessage['tone'] }
  | { type: 'DISMISS_TOAST' };

const alphabet = '0123456789ABCDEF';

export function createSerial(): string {
  return Array.from({ length: 4 }, () =>
    Array.from(
      { length: 4 },
      () => alphabet[Math.floor(Math.random() * alphabet.length)],
    ).join(''),
  ).join('-');
}

export function formatDate(date: Date): string {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  return `${year}-${month}-${day}`;
}

export function formatDateTime(date: Date): string {
  return `${formatDate(date)} ${String(date.getHours()).padStart(2, '0')}:${String(
    date.getMinutes(),
  ).padStart(2, '0')}`;
}

function computeExpiry(start: string, days: number): string {
  const base = start ? new Date(`${start}T00:00:00`) : new Date();
  if (Number.isNaN(base.getTime())) return start;
  const expiry = new Date(base);
  expiry.setDate(expiry.getDate() + Math.max(days, 1) - 1);
  return formatDate(expiry);
}

export function customerToForm(customer: Customer): CustomerForm {
  return {
    id: customer.id,
    name: customer.name,
    gender: customer.gender,
    age: customer.age,
    region: customer.region,
    gameAccount: customer.gameAccount,
    server: customer.server,
    role: customer.role,
    backup: customer.backup,
    contactType: customer.contactType,
    contact: customer.contact,
    note: customer.note,
    tags: [...customer.tags],
  };
}

export function keyMatchesFilter(key: LicenseKey, filter: KeyFilter): boolean {
  if (filter === 'all') return true;
  if (filter === 'active') return key.status === '在售中';
  if (filter === 'expiring') return key.status === '即将到期';
  return key.status === '已过期';
}

export function keyMatchesSearch(
  key: LicenseKey,
  customerName: string,
  search: string,
): boolean {
  const query = search.trim().toLowerCase();
  if (!query) return true;
  const compact = (value: string) =>
    value.toLowerCase().replace(/[\s._-]/g, '');
  const compactQuery = compact(query);
  return [
    key.serial,
    key.plan,
    key.machine,
    customerName,
    key.soldAt,
    key.expires,
  ].some(
    (value) =>
      value.toLowerCase().includes(query) ||
      (compactQuery.length > 0 && compact(value).includes(compactQuery)),
  );
}

export type KeySortOrder =
  'sold-new' | 'sold-old' | 'expires-new' | 'expires-old';

export function sortKeys(
  keys: LicenseKey[],
  order: KeySortOrder,
): LicenseKey[] {
  const field = order.startsWith('sold') ? 'soldAt' : 'expires';
  const direction = order.endsWith('new') ? -1 : 1;
  return [...keys].sort(
    (left, right) =>
      direction * left[field].localeCompare(right[field]) ||
      right.soldAt.localeCompare(left.soldAt),
  );
}

function withToast(
  state: AppState,
  message: string,
  tone: ToastMessage['tone'] = 'default',
): AppState {
  return { ...state, toast: { message, tone } };
}

function changeStatusCount(
  state: AppState,
  status: KeyStatus,
  delta: number,
): AppState['stats'] {
  return {
    ...state.stats,
    totalKeys: state.stats.totalKeys + delta,
    activeKeys: state.stats.activeKeys + (status === '在售中' ? delta : 0),
    expiringKeys:
      state.stats.expiringKeys + (status === '即将到期' ? delta : 0),
    expiredKeys: state.stats.expiredKeys + (status === '已过期' ? delta : 0),
  };
}

export function appReducer(state: AppState, action: AppAction): AppState {
  switch (action.type) {
    case 'HYDRATE': {
      const { snapshot } = action;
      const selectedKeyId = snapshot.keys.some(
        (key) => key.id === state.selectedKeyId,
      )
        ? state.selectedKeyId
        : (snapshot.keys[0]?.id ?? '');
      const selectedCustomerId = snapshot.customers.some(
        (customer) => customer.id === state.selectedCustomerId,
      )
        ? state.selectedCustomerId
        : (snapshot.customers[0]?.id ?? '');
      const lastGenerated =
        action.lastGenerated !== undefined
          ? action.lastGenerated
          : state.lastGenerated &&
              snapshot.keys.some(
                (key) => key.serial === state.lastGenerated?.serial,
              )
            ? state.lastGenerated
            : null;
      return {
        ...state,
        customers: snapshot.customers,
        keys: snapshot.keys,
        stats: snapshot.stats,
        selectedKeyId,
        selectedCustomerId,
        lastGenerated,
        route:
          state.route === 'keyDetail' && !selectedKeyId
            ? 'keys'
            : state.route === 'customerDetail' && !selectedCustomerId
              ? 'customers'
              : state.route,
      };
    }
    case 'NAVIGATE':
      return { ...state, route: action.route, dialog: null };
    case 'SELECT_CUSTOMER':
      return { ...state, selectedCustomerId: action.id };
    case 'OPEN_KEY':
      return {
        ...state,
        selectedKeyId: action.id,
        route: 'keyDetail',
        dialog: null,
      };
    case 'VIEW_CUSTOMER':
      return {
        ...state,
        selectedCustomerId: action.id,
        route: 'customerDetail',
        dialog: null,
      };
    case 'SET_KEY_FILTER':
      return { ...state, keyFilter: action.filter };
    case 'SET_KEY_SEARCH':
      return { ...state, search: action.search };
    case 'SET_GENERATION_FIELD':
      return {
        ...state,
        generation: { ...state.generation, [action.field]: action.value },
      };
    case 'RESET_GENERATION':
      return {
        ...state,
        generation: {
          plan: '',
          start: '',
          days: '',
          windows: '1',
          machine: '',
          customerId: '',
          note: '',
        },
        lastGenerated: null,
      };
    case 'APPLY_PRESET':
      return {
        ...state,
        generation: {
          ...state.generation,
          plan: action.plan,
          days: String(action.days),
          windows: String(action.windows),
        },
      };
    case 'GENERATE_KEY': {
      const customer = state.customers.find(
        (item) => item.id === state.generation.customerId,
      );
      if (!customer || !state.generation.machine.trim()) {
        return withToast(state, '请填写客户与机器码后生成', 'red');
      }

      const days = Number.parseInt(state.generation.days, 10) || 365;
      const windows = Number.parseInt(state.generation.windows, 10) || 1;
      const soldAt = formatDateTime(new Date());
      const serial = createSerial();
      const key: LicenseKey = {
        id: `k-${Date.now()}`,
        serial,
        plan: state.generation.plan.trim() || '自定义套餐',
        days,
        windows,
        machine: state.generation.machine.trim(),
        customerId: customer.id,
        soldAt,
        expires: computeExpiry(state.generation.start, days),
        status: '在售中',
        note: state.generation.note.trim(),
      };

      return withToast(
        {
          ...state,
          keys: [key, ...state.keys],
          selectedKeyId: key.id,
          lastGenerated: { serial, customerId: customer.id },
          customers: state.customers.map((item) =>
            item.id === customer.id
              ? {
                  ...item,
                  purchasedCount: item.purchasedCount + 1,
                  activeCount: item.activeCount + 1,
                  status: '在售中',
                  lastSold: soldAt,
                }
              : item,
          ),
          stats: changeStatusCount(state, '在售中', 1),
        },
        action.exported
          ? `密钥已生成并导出 · 已售给${customer.name}`
          : `密钥已生成 · 已售给${customer.name}`,
        'jade',
      );
    }
    case 'GENERATE_FOR_CUSTOMER':
      return {
        ...state,
        selectedCustomerId: action.id,
        generation: { ...state.generation, customerId: action.id },
        route: 'generate',
        dialog: null,
      };
    case 'START_NEW_CUSTOMER':
      return {
        ...state,
        customerForm: { ...emptyCustomerForm },
        route: 'customerNew',
        dialog: null,
      };
    case 'START_EDIT_CUSTOMER': {
      const customer = state.customers.find(
        (item) => item.id === state.selectedCustomerId,
      );
      if (!customer) return state;
      return {
        ...state,
        customerForm: customerToForm(customer),
        route: 'customerEdit',
        dialog: null,
      };
    }
    case 'SET_CUSTOMER_FIELD':
      return {
        ...state,
        customerForm: {
          ...state.customerForm,
          [action.field]: action.value,
        },
      };
    case 'SAVE_CUSTOMER': {
      const form = state.customerForm;
      if (
        !form.name.trim() ||
        !form.gameAccount.trim() ||
        !form.contact.trim()
      ) {
        return withToast(state, '请填写客户名、游戏账号与联系方式', 'red');
      }

      if (form.id) {
        const customers = state.customers.map((customer) =>
          customer.id === form.id
            ? {
                ...customer,
                name: form.name.trim(),
                gender: form.gender,
                age: form.age,
                region: form.region,
                gameAccount: form.gameAccount.trim(),
                server: form.server,
                role: form.role,
                backup: form.backup,
                contactType: form.contactType,
                contact: form.contact.trim(),
                note: form.note,
                tags: form.tags,
              }
            : customer,
        );
        return withToast(
          {
            ...state,
            customers,
            route: 'customerDetail',
            selectedCustomerId: form.id,
          },
          '客户资料已保存',
          'jade',
        );
      }

      const customer: Customer = {
        id: `c-${Date.now()}`,
        code: `C-${String(state.stats.totalCustomers + 1).padStart(4, '0')}`,
        name: form.name.trim(),
        gender: form.gender,
        age: form.age,
        region: form.region,
        gameAccount: form.gameAccount.trim(),
        server: form.server,
        role: form.role,
        backup: form.backup,
        contactType: form.contactType,
        contact: form.contact.trim(),
        note: form.note,
        tags: form.tags,
        firstPurchase: formatDateTime(new Date()),
        lastSold: '—',
        purchasedCount: 0,
        activeCount: 0,
        status: '未购',
      };

      return withToast(
        {
          ...state,
          customers: [customer, ...state.customers],
          selectedCustomerId: customer.id,
          route: 'customerDetail',
          stats: {
            ...state.stats,
            totalCustomers: state.stats.totalCustomers + 1,
            newCustomers: state.stats.newCustomers + 1,
          },
        },
        '客户已创建',
        'jade',
      );
    }
    case 'REQUEST_DELETE_KEY':
      return {
        ...state,
        selectedKeyId: action.id,
        dialog: 'delete-key',
      };
    case 'REQUEST_DELETE_CUSTOMER':
      return { ...state, dialog: 'delete-customer' };
    case 'CONFIRM_DELETE_KEY': {
      const key = state.keys.find((item) => item.id === state.selectedKeyId);
      if (!key) return { ...state, dialog: null };
      return withToast(
        {
          ...state,
          keys: state.keys.filter((item) => item.id !== key.id),
          stats: changeStatusCount(state, key.status, -1),
          route: state.route === 'keyDetail' ? 'keys' : state.route,
          dialog: null,
        },
        '密钥已删除',
        'red',
      );
    }
    case 'CONFIRM_DELETE_CUSTOMER': {
      const customer = state.customers.find(
        (item) => item.id === state.selectedCustomerId,
      );
      if (!customer) return { ...state, dialog: null };
      const remaining = state.customers.filter(
        (item) => item.id !== customer.id,
      );
      const removedKeys = state.keys.filter(
        (key) => key.customerId === customer.id,
      );
      return withToast(
        {
          ...state,
          customers: remaining,
          keys: state.keys.filter((key) => key.customerId !== customer.id),
          selectedCustomerId: remaining[0]?.id ?? '',
          route: 'customers',
          dialog: null,
          stats: {
            ...state.stats,
            totalCustomers: Math.max(0, state.stats.totalCustomers - 1),
            totalKeys: Math.max(0, state.stats.totalKeys - removedKeys.length),
          },
        },
        '客户已删除',
        'red',
      );
    }
    case 'CLOSE_DIALOG':
      return { ...state, dialog: null };
    case 'SHOW_TOAST':
      return withToast(state, action.message, action.tone ?? 'default');
    case 'DISMISS_TOAST':
      return { ...state, toast: null };
    default:
      return state;
  }
}
