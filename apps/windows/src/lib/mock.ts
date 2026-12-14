import { todayIso } from './format';
import type {
  AccountDto,
  CategoryDto,
  StatusDto,
  SummaryDto,
  TxnDto
} from './types';

// Demo data used only when the SPA is opened in a normal browser (no Tauri).
// It lets the UI be reviewed without a Rust/WebView2 build.

const accounts: AccountDto[] = [
  {
    id: 'demo-mb',
    name: 'MB Bank',
    accountType: 'bank',
    currency: 'VND',
    openingMinor: 1_500_000,
    balanceMinor: 1_255_000,
    pendingCount: 1
  },
  {
    id: 'demo-momo',
    name: 'MoMo',
    accountType: 'ewallet',
    currency: 'VND',
    openingMinor: 0,
    balanceMinor: 200_000,
    pendingCount: 0
  }
];

const categories: CategoryDto[] = [
  { id: 'cat-food', name: 'Ăn uống', kind: 'expense', parentId: null },
  { id: 'cat-market', name: 'Đi chợ', kind: 'expense', parentId: 'cat-food' },
  { id: 'cat-taxi', name: 'Grab/Taxi', kind: 'expense', parentId: null },
  { id: 'cat-bill', name: 'Hoá đơn', kind: 'expense', parentId: null },
  { id: 'cat-salary', name: 'Lương', kind: 'income', parentId: null }
];

const txns: TxnDto[] = [
  {
    id: 'demo-txn-1',
    accountId: 'demo-mb',
    accountName: 'MB Bank',
    currency: 'VND',
    amountMinor: -45_000,
    occurredDate: todayIso(),
    note: 'GRAB* RIDE',
    status: 'confirmed',
    category: 'Grab/Taxi',
    flag: null
  },
  {
    id: 'demo-txn-2',
    accountId: 'demo-mb',
    accountName: 'MB Bank',
    currency: 'VND',
    amountMinor: -200_000,
    occurredDate: todayIso(),
    note: 'Chuyển đến MoMo',
    status: 'confirmed',
    category: null,
    flag: null
  },
  {
    id: 'demo-txn-3',
    accountId: 'demo-momo',
    accountName: 'MoMo',
    currency: 'VND',
    amountMinor: 200_000,
    occurredDate: todayIso(),
    note: 'Nhận từ MB Bank',
    status: 'confirmed',
    category: null,
    flag: null
  },
  {
    id: 'demo-txn-4',
    accountId: 'demo-mb',
    accountName: 'MB Bank',
    currency: 'VND',
    amountMinor: -89_000,
    occurredDate: todayIso(),
    note: 'WINMART THAO DIEN',
    status: 'pending',
    category: null,
    flag: null
  }
];

export function demoStatus(): StatusDto {
  return {
    dbPath: 'C:\\Users\\you\\AppData\\Roaming\\xu\\xu.db',
    ledgerName: 'Cá nhân',
    deviceId: 'demo-device',
    cipher: '4.21.0 community',
    schemaVersion: 1,
    pendingCount: 1,
    backupStale: true,
    lastBackupAt: null
  };
}

export function demoSummary(from: string, to: string): SummaryDto {
  return {
    accounts,
    totals: [{ currency: 'VND', balanceMinor: 1_455_000 }],
    cashflow: {
      currency: 'VND',
      incomeMinor: 0,
      expenseMinor: 245_000,
      netMinor: -245_000,
      transactionCount: 3
    },
    top: [
      { name: 'Đi chợ', totalMinor: 89_000, transactionCount: 1 },
      { name: 'Grab/Taxi', totalMinor: 45_000, transactionCount: 1 }
    ],
    pendingCount: 1,
    from,
    to
  };
}

export function demoTransactions(): TxnDto[] {
  return txns;
}

export function demoPending(): TxnDto[] {
  return txns.filter((t) => t.status === 'pending');
}

export function demoCategories(): CategoryDto[] {
  return categories;
}

export function demoAccounts(): AccountDto[] {
  return accounts;
}
