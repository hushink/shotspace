export type Route =
  | 'overview'
  | 'generate'
  | 'keys'
  | 'keyDetail'
  | 'customers'
  | 'customerDetail'
  | 'customerNew'
  | 'customerEdit';

export type KeyStatus = '在售中' | '即将到期' | '已过期';

export type CustomerStatus = KeyStatus | '未购';

export type KeyFilter = 'all' | 'active' | 'expiring' | 'expired';

export type ContactType = '微信' | 'QQ' | '淘宝' | '电话';

export type Gender = '男' | '女' | '保密';

export interface Customer {
  id: string;
  code: string;
  name: string;
  contactType: ContactType;
  contact: string;
  backup: string;
  gender: Gender;
  age: string;
  region: string;
  gameAccount: string;
  server: string;
  role: string;
  note: string;
  tags: string[];
  firstPurchase: string;
  lastSold: string;
  purchasedCount: number;
  activeCount: number;
  status: CustomerStatus;
}

export interface LicenseKey {
  id: string;
  serial: string;
  plan: string;
  days: number;
  windows: number;
  machine: string;
  customerId: string;
  soldAt: string;
  expires: string;
  status: KeyStatus;
  note: string;
}

export interface GenerationForm {
  plan: string;
  start: string;
  days: string;
  windows: string;
  machine: string;
  customerId: string;
  note: string;
}

export interface CustomerForm {
  id?: string;
  name: string;
  gender: Gender;
  age: string;
  region: string;
  gameAccount: string;
  server: string;
  role: string;
  backup: string;
  contactType: ContactType;
  contact: string;
  note: string;
  tags: string[];
}

export type DialogType = 'delete-key' | 'delete-customer' | null;

export interface LastGenerated {
  serial: string;
  customerId: string;
}

export interface StoreStats {
  totalKeys: number;
  activeKeys: number;
  expiringKeys: number;
  expiredKeys: number;
  totalCustomers: number;
  newCustomers: number;
  repeatCustomers: number;
  expiringCustomers: number;
}

export interface StoreSnapshot {
  customers: Customer[];
  keys: LicenseKey[];
  stats: StoreStats;
}

export interface ToastMessage {
  message: string;
  tone: 'default' | 'jade' | 'red';
}
