// Pure helpers that turn an existing transaction into the prefilled state of
// the "add transaction" form ("Nhân bản"). Kept free of runtime imports so the
// logic can be unit-tested with Node's test runner.

import type { TransactionDetails, TxnDto } from './types';

export type PrefillScope = '' | 'personal' | 'business';

export interface DuplicateDraft {
  sourceId: string;
  accountId: string;
  currency: string;
  fxRate: string;
  amount: string;
  date: string;
  note: string;
  categoryId: string;
  scope: PrefillScope;
  businessParty: string;
  invoiceNumber: string;
  vat: string;
  reimbursable: boolean;
  status: 'pending' | 'confirmed';
  details: TransactionDetails | null;
  detailsCurrency: string;
}

const ZERO_DECIMAL = new Set(['VND', 'JPY', 'KRW']);

export function allowedCurrencies(accountCurrency: string): string[] {
  return accountCurrency === 'VND' ? ['VND', 'USD', 'CNY'] : [accountCurrency];
}

export function minorToInput(minor: number, currency: string): string {
  const exponent = ZERO_DECIMAL.has(currency) ? 0 : 2;
  const sign = minor < 0 ? '-' : '';
  const abs = Math.abs(minor);
  if (exponent === 0) return `${sign}${abs}`;
  const factor = 10 ** exponent;
  const whole = Math.floor(abs / factor);
  const frac = String(abs % factor).padStart(exponent, '0');
  return `${sign}${whole}.${frac}`;
}

export function fxRateToInput(num: number | null, den: number | null): string {
  if (num == null || den == null || den <= 0 || num < 0) return '';
  const whole = Math.floor(num / den);
  let rem = num % den;
  if (rem === 0) return String(whole);
  let frac = '';
  for (let i = 0; i < 6 && rem !== 0; i++) {
    rem *= 10;
    frac += Math.floor(rem / den);
    rem %= den;
  }
  frac = frac.replace(/0+$/, '');
  return frac ? `${whole}.${frac}` : String(whole);
}

/**
 * Build the add-form draft for a duplicated transaction. The new transaction
 * is dated `today` and starts as `pending` so it is reviewed before it affects
 * balances/reports; the original receipt image is never copied. When the
 * original currency is not allowed on the target account the amount is left
 * empty for the user to fill in.
 */
export function duplicateDraft(
  txn: TxnDto,
  today: string,
  accountId: string,
  accountCurrency: string
): DuplicateDraft {
  const allowed = allowedCurrencies(accountCurrency);
  const currency = allowed.includes(txn.currency) ? txn.currency : accountCurrency;
  const sameCurrency = currency === txn.currency;
  const scope: PrefillScope =
    txn.scope === 'personal' || txn.scope === 'business' ? txn.scope : '';
  const business = scope === 'business';
  return {
    sourceId: txn.id,
    accountId,
    currency,
    amount: sameCurrency ? minorToInput(txn.amountMinor, currency) : '',
    fxRate:
      sameCurrency && currency !== 'VND' ? fxRateToInput(txn.fxRateNum, txn.fxRateDen) : '',
    date: today,
    note: txn.note ?? '',
    categoryId: txn.categoryId ?? '',
    scope,
    businessParty: business ? (txn.businessParty ?? '') : '',
    invoiceNumber: business ? (txn.invoiceNumber ?? '') : '',
    vat:
      business && sameCurrency && txn.vatMinor != null
        ? minorToInput(txn.vatMinor, currency)
        : '',
    reimbursable: business && txn.reimbursable,
    status: 'pending',
    details: txn.details ?? null,
    detailsCurrency: txn.currency
  };
}
