import test from 'node:test';
import assert from 'node:assert/strict';

import {
  convertToVnd,
  fxRateToInput,
  parseAmountMinor,
  parseFxRate
} from '../src/lib/format.ts';

test('parseAmountMinor matches Rust VND rules', () => {
  assert.equal(parseAmountMinor('1.234.567', 'VND'), 1_234_567);
  assert.equal(parseAmountMinor('45.000', 'VND'), 45_000);
  assert.equal(parseAmountMinor('-45.000', 'VND'), -45_000);
  assert.equal(parseAmountMinor('−45.000', 'VND'), -45_000);
  assert.equal(parseAmountMinor('45.000-', 'VND'), -45_000);
  assert.equal(parseAmountMinor('+50.000 VND', 'VND'), 50_000);
  assert.equal(parseAmountMinor('(45.000)', 'VND'), -45_000);
  assert.equal(parseAmountMinor('45.000 VNĐ', 'VND'), 45_000);
  assert.equal(parseAmountMinor('45.000đ', 'VND'), 45_000);
  assert.equal(parseAmountMinor('45.000₫', 'VND'), 45_000);
  assert.equal(parseAmountMinor('So tien 1.500.000 d', 'VND'), null);
  assert.equal(parseAmountMinor('45.000 đồng', 'VND'), null);
  assert.equal(parseAmountMinor('', 'VND'), null);
});

test('parseAmountMinor matches Rust foreign-currency rules', () => {
  assert.equal(parseAmountMinor('12.50', 'USD'), 1_250);
  assert.equal(parseAmountMinor('1,234.56', 'USD'), 123_456);
  assert.equal(parseAmountMinor('1.234,56', 'USD'), 123_456);
  assert.equal(parseAmountMinor('12', 'USD'), 1_200);
  assert.equal(parseAmountMinor('45,000', 'USD'), 4_500_000);
  assert.equal(parseAmountMinor('10.5', 'USD'), 1_050);
  assert.equal(parseAmountMinor('$10.50', 'USD'), 1_050);
  assert.equal(parseAmountMinor('US$ 12.5', 'USD'), 1_250);
  assert.equal(parseAmountMinor('12,50 USD', 'USD'), 1_250);
  assert.equal(parseAmountMinor('-12.50', 'USD'), -1_250);
  assert.equal(parseAmountMinor('¥88.50', 'CNY'), 8_850);
  assert.equal(parseAmountMinor('CNY 100', 'CNY'), 10_000);
  assert.equal(parseAmountMinor('100元', 'CNY'), 10_000);
  assert.equal(parseAmountMinor('100人民币', 'CNY'), 10_000);
  assert.equal(parseAmountMinor('12 🍜', 'USD'), 1_200);
  assert.equal(parseAmountMinor('12 EUR', 'USD'), 1_200);
  assert.equal(parseAmountMinor('12 abc', 'USD'), null);
  assert.equal(parseAmountMinor('1.234', 'USD'), 123_400);
  assert.equal(parseAmountMinor('9007199254740991', 'VND'), Number.MAX_SAFE_INTEGER);
  assert.equal(parseAmountMinor('9007199254740992', 'VND'), null);
  assert.equal(parseAmountMinor('999999999999999999999', 'USD'), null);
});

test('parseFxRate matches Rust fraction rules', () => {
  assert.deepEqual(parseFxRate('25400'), { num: 25_400, den: 1 });
  assert.deepEqual(parseFxRate('25.400'), { num: 25_400, den: 1 });
  assert.deepEqual(parseFxRate('25 400'), { num: 25_400, den: 1 });
  assert.deepEqual(parseFxRate('25.400,5'), { num: 50_801, den: 2 });
  assert.deepEqual(parseFxRate('25400.5'), { num: 50_801, den: 2 });
  assert.deepEqual(parseFxRate('3,512.5'), { num: 7_025, den: 2 });
  assert.deepEqual(parseFxRate('3512 VND'), { num: 3_512, den: 1 });
  assert.deepEqual(parseFxRate('25.400₫'), { num: 25_400, den: 1 });
  assert.deepEqual(parseFxRate('25.400Đ'), { num: 25_400, den: 1 });
  assert.equal(parseFxRate('0'), null);
  assert.equal(parseFxRate('1 USD = 25400'), null);
  assert.equal(parseFxRate('25400 đồng'), null);
  assert.equal(parseFxRate('25.400.'), null);
  assert.equal(parseFxRate(''), null);
  assert.equal(parseFxRate('9007199254740992'), null);
});

test('fxRateToInput formats exact fractions', () => {
  assert.equal(fxRateToInput({ num: 25_400, den: 1 }), '25400');
  assert.equal(fxRateToInput({ num: 50_801, den: 2 }), '25400.5');
  assert.equal(fxRateToInput({ num: 1, den: 3 }), '0.333333');
  assert.equal(fxRateToInput({ num: 1, den: 0 }), '');
  assert.equal(fxRateToInput({ num: Number.NaN, den: 1 }), '');
});

test('convertToVnd matches Rust integer rounding', () => {
  assert.equal(convertToVnd(2_540_000, 'VND', { num: 0, den: 0 }), 2_540_000);
  assert.equal(convertToVnd(1_000, 'USD', { num: 25_400, den: 1 }), 254_000);
  assert.equal(convertToVnd(-1_000, 'USD', { num: 25_400, den: 1 }), -254_000);
  assert.equal(convertToVnd(1_000, 'CNY', { num: 3_512, den: 1 }), 35_120);
  assert.equal(convertToVnd(1_000, 'USD', { num: 50_801, den: 2 }), 254_005);
  assert.equal(convertToVnd(1, 'USD', { num: 50_801, den: 2 }), 254);
  assert.equal(convertToVnd(-1, 'USD', { num: 50_801, den: 2 }), -254);
  assert.equal(convertToVnd(100, 'USD', { num: 1, den: 2 }), 1);
  assert.equal(convertToVnd(100, 'USD', { num: 1, den: 4 }), 0);
  assert.equal(convertToVnd(100, 'USD', { num: 1, den: 1 }), 1);
  assert.equal(convertToVnd(-100, 'USD', { num: 1, den: 1 }), -1);
  assert.equal(convertToVnd(1_000, 'USD', { num: 0, den: 1 }), null);
  assert.equal(convertToVnd(1_000, 'USD', { num: 25_400, den: 0 }), null);
  assert.equal(convertToVnd(Number.MAX_SAFE_INTEGER, 'USD', { num: 25_400, den: 1 }), null);
});
