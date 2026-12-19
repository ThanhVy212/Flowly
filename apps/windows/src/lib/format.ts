const EXPONENTS: Record<string, number> = {
  VND: 0,
  USD: 2,
  EUR: 2,
  GBP: 2,
  AUD: 2,
  CAD: 2,
  SGD: 2,
  HKD: 2,
  CNY: 2,
  JPY: 0,
  KRW: 0
};

export const BASE_CURRENCY = 'VND';

export interface FxRate {
  num: number;
  den: number;
}

export function currencyExponent(currency: string): number {
  return EXPONENTS[currency] ?? 2;
}

export function formatMoney(minor: number, currency: string): string {
  const exponent = currencyExponent(currency);
  const value = minor / 10 ** exponent;
  try {
    return new Intl.NumberFormat('vi-VN', {
      style: 'currency',
      currency,
      minimumFractionDigits: exponent,
      maximumFractionDigits: exponent
    })
      .format(value)
      .replace('US$', '$')
      .replace('CN¥', '¥');
  } catch {
    return `${value.toFixed(exponent)} ${currency}`;
  }
}

export function formatSigned(minor: number, currency: string): string {
  const text = formatMoney(Math.abs(minor), currency);
  return minor < 0 ? `-${text}` : `+${text}`;
}

/// Show the original foreign amount and its VND conversion together:
/// `ngoại tệ: 10,00 $ · quy đổi: 254.000 ₫`. VND rows show just the VND amount.
export function formatDual(
  amountMinor: number,
  currency: string,
  baseAmountMinor: number,
  baseCurrency = BASE_CURRENCY
): string {
  if (currency === baseCurrency) return formatMoney(amountMinor, currency);
  return `ngoại tệ: ${formatMoney(amountMinor, currency)} · quy đổi: ${formatMoney(
    baseAmountMinor,
    baseCurrency
  )}`;
}

/// Same as `formatDual` but with an explicit leading sign (+/-) on both amounts.
export function formatDualSigned(
  amountMinor: number,
  currency: string,
  baseAmountMinor: number,
  baseCurrency = BASE_CURRENCY
): string {
  if (currency === baseCurrency) return formatSigned(amountMinor, currency);
  return `ngoại tệ: ${formatSigned(amountMinor, currency)} · quy đổi: ${formatSigned(
    baseAmountMinor,
    baseCurrency
  )}`;
}

export function accountTypeLabel(type: string): string {
  switch (type) {
    case 'cash':
      return 'Tiền mặt';
    case 'bank':
      return 'Ngân hàng';
    case 'ewallet':
      return 'Ví điện tử';
    case 'credit_card':
      return 'Thẻ tín dụng';
    case 'savings':
      return 'Tiết kiệm';
    default:
      return type;
  }
}

function onlyDigits(text: string): string {
  return text.replace(/[^0-9]/g, '');
}

const MAX_SAFE_BIGINT = BigInt(Number.MAX_SAFE_INTEGER);

/// Parse an amount typed in the Add form into signed minor units (same rules as
/// the Rust `parse_amount_minor`). Used for preview and validation before the
/// IPC call; the backend still does the authoritative parse. Returns `null`
/// when malformed or outside JavaScript's exact safe-integer range.
export function parseAmountMinor(raw: string, currency: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;

  // Reject prose: only currency codes/symbols may sit next to the number.
  const upper = trimmed
    .toUpperCase()
    .replace(/VND|VNĐ|USD|US\$|CNY|RMB|CN¥|人民币|元|EUR|JPY|GBP|Đ|₫|¥|￥/g, ' ');
  if (/\p{L}/u.test(upper)) return null;

  const negative =
    trimmed.startsWith('-') ||
    trimmed.startsWith('−') ||
    trimmed.endsWith('-') ||
    (trimmed.startsWith('(') && trimmed.endsWith(')'));
  const cleaned = [...upper]
    .filter((ch) => (ch >= '0' && ch <= '9') || ch === '.' || ch === ',')
    .join('');
  if (!cleaned) return null;

  const exponent = currencyExponent(currency);
  let intPart = cleaned;
  let fracPart = '';
  if (exponent > 0) {
    const lastDot = cleaned.lastIndexOf('.');
    const lastComma = cleaned.lastIndexOf(',');
    let decimalPos: number | null = null;
    if (lastDot >= 0 && lastComma >= 0) {
      decimalPos = Math.max(lastDot, lastComma);
    } else if (lastDot >= 0 || lastComma >= 0) {
      const pos = Math.max(lastDot, lastComma);
      const digitsAfter = onlyDigits(cleaned.slice(pos + 1)).length;
      // Exactly three digits after the only separator looks like a thousands
      // group (`1.234` / `45,000`), otherwise it is a decimal part.
      if (digitsAfter !== 0 && digitsAfter !== 3) decimalPos = pos;
    }
    if (decimalPos !== null) {
      intPart = cleaned.slice(0, decimalPos);
      fracPart = cleaned.slice(decimalPos + 1);
    }
  }

  const intDigits = onlyDigits(intPart);
  if (!intDigits) return null;
  const frac = onlyDigits(fracPart).slice(0, exponent).padEnd(exponent, '0');
  const minorAbs =
    BigInt(intDigits) * 10n ** BigInt(exponent) + (exponent > 0 ? BigInt(frac || '0') : 0n);
  const signed = negative ? -minorAbs : minorAbs;
  if (signed > MAX_SAFE_BIGINT || signed < -MAX_SAFE_BIGINT) return null;
  return Number(signed);
}

/// Parse an FX rate (VND per 1 foreign unit) into a reduced fraction, mirroring
/// Rust `parse_rate_fraction`. Accepts `25400`, `25.400`, `25.400,5`, `3,512.5`.
export function parseFxRate(raw: string): FxRate | null {
  const upper = raw
    .trim()
    .toUpperCase()
    .replace(/VND|Đ|₫/g, ' ');
  if (!upper.trim() || /\p{L}/u.test(upper)) return null;
  const cleaned = [...upper]
    .filter((ch) => (ch >= '0' && ch <= '9') || ch === '.' || ch === ',')
    .join('');
  if (!cleaned) return null;

  const lastSep = Math.max(cleaned.lastIndexOf('.'), cleaned.lastIndexOf(','));
  const sepCount = (cleaned.match(/[.,]/g) ?? []).length;
  const hasDot = cleaned.includes('.');
  const hasComma = cleaned.includes(',');
  const distinct = hasDot && hasComma;
  let intPart = cleaned;
  let fracPart = '';
  if (lastSep >= 0) {
    const digitsAfter = onlyDigits(cleaned.slice(lastSep + 1)).length;
    if (digitsAfter === 0) return null;
    const decimal = distinct
      ? true
      : sepCount === 1
        ? digitsAfter !== 3 && digitsAfter <= 6 && lastSep > 0
        : false;
    if (decimal) {
      intPart = cleaned.slice(0, lastSep);
      fracPart = cleaned.slice(lastSep + 1);
    }
  }

  const intDigits = onlyDigits(intPart);
  const fracDigits = onlyDigits(fracPart);
  if (!intDigits && !fracDigits) return null;
  const intVal = intDigits ? BigInt(intDigits) : 0n;
  const fracVal = fracDigits ? BigInt(fracDigits) : 0n;
  const denBase = 10n ** BigInt(fracDigits.length);
  let num = intVal * denBase + fracVal;
  if (num <= 0n) return null;
  let den = denBase;
  let a = num;
  let b = den;
  while (b !== 0n) {
    const t = a % b;
    a = b;
    b = t;
  }
  const g = a > 0n ? a : 1n;
  num /= g;
  den /= g;
  if (num > MAX_SAFE_BIGINT || den > MAX_SAFE_BIGINT) return null;
  return { num: Number(num), den: Number(den) };
}

/// Rate fraction -> editable input text (e.g. 50801/2 -> `25400.5`).
export function fxRateToInput(rate: FxRate): string {
  if (
    !Number.isSafeInteger(rate.num) ||
    !Number.isSafeInteger(rate.den) ||
    rate.den <= 0 ||
    rate.num < 0
  ) {
    return '';
  }
  const den = BigInt(rate.den);
  let num = BigInt(rate.num);
  const whole = num / den;
  let rem = num % den;
  if (rem === 0n) return whole.toString();
  let frac = '';
  for (let i = 0; i < 6 && rem !== 0n; i++) {
    rem *= 10n;
    frac += (rem / den).toString();
    rem %= den;
  }
  return `${whole}.${frac}`;
}

/// Convert signed minor units to VND using the same integer rounding as Rust
/// `convert_to_vnd` (half away from zero). VND passes through unchanged.
export function convertToVnd(minor: number, currency: string, rate: FxRate): number | null {
  if (!Number.isSafeInteger(minor)) return null;
  if (currency === 'VND') return minor;
  if (
    !Number.isSafeInteger(rate.num) ||
    !Number.isSafeInteger(rate.den) ||
    rate.num <= 0 ||
    rate.den <= 0
  ) {
    return null;
  }
  const exponent = currencyExponent(currency);
  const raw = BigInt(minor) * BigInt(rate.num);
  const denominator = BigInt(rate.den) * 10n ** BigInt(exponent);
  const negative = raw < 0n;
  const abs = negative ? -raw : raw;
  let rounded = abs / denominator;
  const remainder = abs % denominator;
  if (remainder * 2n >= denominator) rounded += 1n;
  const signed = negative ? -rounded : rounded;
  if (signed > MAX_SAFE_BIGINT || signed < -MAX_SAFE_BIGINT) return null;
  return Number(signed);
}

export function statusLabel(status: string): string {
  return status === 'pending' ? 'Chờ duyệt' : 'Đã duyệt';
}

/// `2026-12-15` -> `15/12/2026` (Vietnamese convention, matches DateField).
export function formatDate(iso: string): string {
  return iso.length >= 10
    ? `${iso.slice(8, 10)}/${iso.slice(5, 7)}/${iso.slice(0, 4)}`
    : iso;
}

export function todayIso(): string {
  const now = new Date();
  const offset = now.getTimezoneOffset() * 60_000;
  return new Date(now.getTime() - offset).toISOString().slice(0, 10);
}
