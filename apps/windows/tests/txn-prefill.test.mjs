import test from 'node:test';
import assert from 'node:assert/strict';

import {
  allowedCurrencies,
  duplicateDraft,
  fxRateToInput,
  minorToInput
} from '../src/lib/txn-prefill.ts';

const baseTxn = {
  id: 'txn-1',
  accountId: 'acc-1',
  accountName: 'MB Bank',
  currency: 'VND',
  amountMinor: -45_000,
  baseAmountMinor: -45_000,
  fxRateNum: null,
  fxRateDen: null,
  occurredDate: '2026-12-20',
  note: 'GRAB* RIDE',
  status: 'confirmed',
  category: 'Grab/Taxi',
  categoryId: 'cat-taxi',
  scope: 'personal',
  businessParty: null,
  invoiceNumber: null,
  vatMinor: null,
  reimbursable: false,
  reportedAt: null,
  flag: null
};

test('minorToInput and fxRateToInput mirror the form formatting', () => {
  assert.equal(minorToInput(-45_000, 'VND'), '-45000');
  assert.equal(minorToInput(-1250, 'USD'), '-12.50');
  assert.equal(minorToInput(100, 'JPY'), '100');
  assert.equal(fxRateToInput(25_400, 1), '25400');
  assert.equal(fxRateToInput(50_801, 2), '25400.5');
  assert.equal(fxRateToInput(1, 3), '0.333333');
  assert.equal(fxRateToInput(null, 1), '');
});

test('duplicateDraft prefills a VND expense as a pending transaction dated today', () => {
  const details = { kind: 'receipt', items: [{ name: 'Cà phê', amountMinor: 45_000 }] };
  const draft = duplicateDraft(
    { ...baseTxn, details },
    '2026-12-27',
    'acc-1',
    'VND'
  );
  assert.equal(draft.sourceId, 'txn-1');
  assert.equal(draft.accountId, 'acc-1');
  assert.equal(draft.currency, 'VND');
  assert.equal(draft.fxRate, '');
  assert.equal(draft.amount, '-45000');
  assert.equal(draft.date, '2026-12-27');
  assert.equal(draft.note, 'GRAB* RIDE');
  assert.equal(draft.categoryId, 'cat-taxi');
  assert.equal(draft.scope, 'personal');
  assert.equal(draft.businessParty, '');
  assert.equal(draft.invoiceNumber, '');
  assert.equal(draft.vat, '');
  assert.equal(draft.reimbursable, false);
  assert.equal(draft.status, 'pending');
  assert.deepEqual(draft.details, details);
  assert.equal(draft.detailsCurrency, 'VND');
});

test('duplicateDraft keeps foreign currency, FX rate and business fields', () => {
  const draft = duplicateDraft(
    {
      ...baseTxn,
      id: 'txn-usd',
      currency: 'USD',
      amountMinor: -1_250,
      baseAmountMinor: -317_500,
      fxRateNum: 50_801,
      fxRateDen: 2,
      scope: 'business',
      categoryId: 'cat-equipment',
      businessParty: 'Công ty ABC',
      invoiceNumber: 'HD-001',
      vatMinor: 100,
      reimbursable: true
    },
    '2026-12-27',
    'acc-1',
    'VND'
  );
  assert.equal(draft.currency, 'USD');
  assert.equal(draft.amount, '-12.50');
  assert.equal(draft.fxRate, '25400.5');
  assert.equal(draft.scope, 'business');
  assert.equal(draft.categoryId, 'cat-equipment');
  assert.equal(draft.businessParty, 'Công ty ABC');
  assert.equal(draft.invoiceNumber, 'HD-001');
  assert.equal(draft.vat, '1.00');
  assert.equal(draft.reimbursable, true);
});

test('duplicateDraft drops business-only fields outside business scope and clears disallowed currency', () => {
  const personal = duplicateDraft(
    {
      ...baseTxn,
      scope: null,
      businessParty: 'should not carry',
      invoiceNumber: 'X',
      vatMinor: 100,
      reimbursable: true
    },
    '2026-12-27',
    'acc-1',
    'VND'
  );
  assert.equal(personal.scope, '');
  assert.equal(personal.businessParty, '');
  assert.equal(personal.invoiceNumber, '');
  assert.equal(personal.vat, '');
  assert.equal(personal.reimbursable, false);

  const mismatch = duplicateDraft(
    { ...baseTxn, currency: 'VND', amountMinor: -10_000 },
    '2026-12-27',
    'acc-usd',
    'USD'
  );
  assert.equal(mismatch.currency, 'USD');
  assert.equal(mismatch.amount, '');
  assert.equal(mismatch.fxRate, '');
  assert.deepEqual(allowedCurrencies('VND'), ['VND', 'USD', 'CNY']);
  assert.deepEqual(allowedCurrencies('USD'), ['USD']);
});
