<script lang="ts">
  import { formatMoney } from '$lib/format';
  import { readReceiptImage } from '$lib/backend';
  import type { TransactionDetails } from '$lib/types';

  let {
    details,
    currency = 'VND',
    open = false,
    showRaw = true,
    transactionId,
    hasReceiptImage = false
  }: {
    details?: TransactionDetails | null;
    currency?: string;
    open?: boolean;
    showRaw?: boolean;
    transactionId?: string;
    hasReceiptImage?: boolean;
  } = $props();

  let imageData = $state<string | null>(null);
  let imageLoading = $state(false);
  let imageError = $state<string | null>(null);

  async function toggleReceiptImage() {
    if (imageData) {
      imageData = null;
      return;
    }
    if (!transactionId) return;
    imageLoading = true;
    imageError = null;
    try {
      const data = await readReceiptImage(transactionId);
      if (data) {
        imageData = data;
      } else {
        imageError = 'Không tìm thấy ảnh hóa đơn đã lưu cho giao dịch này.';
      }
    } catch (error) {
      imageError = error instanceof Error ? error.message : String(error);
    } finally {
      imageLoading = false;
    }
  }

  const kindLabels: Record<string, string> = {
    receipt: 'Chi tiết hóa đơn',
    notification: 'Chi tiết tin nhắn',
    statement: 'Chi tiết sao kê',
    message: 'Chi tiết tin nhắn gốc'
  };

  let items = $derived(details?.items ?? []);
  let fields = $derived(details?.fields ?? []);
  let rawText = $derived(showRaw ? (details?.rawText?.trim() ?? '') : '');
  let hasDetails = $derived(
    Boolean(details && (items.length > 0 || fields.length > 0 || rawText || details.source))
  );
  let kindLabel = $derived(
    (details?.kind && kindLabels[details.kind]) || 'Chi tiết giao dịch'
  );
  let hasItemVat = $derived(items.some((item) => item.vatMinor != null || item.vatRate));
  let hasItemDiscount = $derived(items.some((item) => item.discountMinor != null));
  let summaryText = $derived(
    [
      hasDetails ? kindLabel : null,
      items.length > 0 ? `${items.length} khoản` : null,
      fields.length > 0 ? `${fields.length} mục` : null,
      transactionId && hasReceiptImage ? 'Ảnh hóa đơn' : null
    ]
      .filter(Boolean)
      .join(' · ')
  );
</script>

{#if (details && hasDetails) || (transactionId && hasReceiptImage)}
  <details class="txn-details" {open}>
    <summary>{summaryText || 'Chi tiết giao dịch'}</summary>
    {#if details?.source}
      <div class="detail-source muted">Nguồn: {details.source}</div>
    {/if}
    {#if transactionId && hasReceiptImage}
      <div class="receipt-image-box">
        <button type="button" class="link-btn" onclick={toggleReceiptImage} disabled={imageLoading}>
          {imageLoading
            ? 'Đang tải ảnh hóa đơn…'
            : imageData
              ? 'Ẩn ảnh hóa đơn'
              : 'Xem ảnh hóa đơn gốc'}
        </button>
        {#if imageError}
          <div class="image-error">{imageError}</div>
        {/if}
        {#if imageData}
          <img class="receipt-image" src={imageData} alt="Ảnh hóa đơn gốc đã lưu" />
        {/if}
      </div>
    {/if}
    {#if details && hasDetails}
      {#if fields.length > 0}
        <dl class="detail-fields">
          {#each fields as field, index (index)}
            <dt>{field.label}</dt>
            <dd>{field.value}</dd>
          {/each}
        </dl>
      {/if}
      {#if items.length > 0}
        <div class="detail-items">
          <table>
            <thead>
              <tr>
                <th>Khoản chi / mặt hàng</th>
                <th class="num">SL</th>
                <th class="num">Đơn giá</th>
                {#if hasItemVat}<th class="num">VAT</th>{/if}
                {#if hasItemDiscount}<th class="num">Giảm giá</th>{/if}
                <th class="num">Thành tiền</th>
              </tr>
            </thead>
            <tbody>
              {#each items as item, index (index)}
                <tr>
                  <td>
                    {item.name || '(không rõ tên)'}
                    {#if item.raw}
                      <div class="item-raw">{item.raw}</div>
                    {/if}
                  </td>
                  <td class="num">{item.quantity ?? '—'}</td>
                  <td class="num">
                    {item.unitPriceMinor != null
                      ? formatMoney(item.unitPriceMinor, currency)
                      : '—'}
                  </td>
                  {#if hasItemVat}
                    <td class="num">
                      {#if item.vatRate || item.vatMinor != null}
                        {#if item.vatRate}{item.vatRate}{/if}{#if item.vatRate && item.vatMinor != null} · {/if}{#if item.vatMinor != null}{formatMoney(item.vatMinor, currency)}{/if}
                      {:else}—{/if}
                    </td>
                  {/if}
                  {#if hasItemDiscount}
                    <td class="num">
                      {item.discountMinor != null ? formatMoney(item.discountMinor, currency) : '—'}
                    </td>
                  {/if}
                  <td class="num">
                    {item.amountMinor != null ? formatMoney(item.amountMinor, currency) : '—'}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
      {#if rawText}
        <details class="raw-text" open={items.length === 0 && fields.length === 0}>
          <summary>Nội dung gốc</summary>
          <pre>{rawText}</pre>
        </details>
      {/if}
    {/if}
  </details>
{/if}

<style>
  .txn-details {
    margin-top: 4px;
    font-size: 0.8rem;
    color: var(--muted);
  }
  .txn-details > summary {
    cursor: pointer;
    color: var(--brand-strong);
    font-weight: 500;
    user-select: none;
  }
  .detail-source {
    margin-top: 4px;
    font-size: 0.75rem;
  }
  .receipt-image-box {
    margin-top: 6px;
  }
  .link-btn {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--brand-strong);
    font: inherit;
    font-weight: 500;
    text-decoration: underline;
    cursor: pointer;
  }
  .link-btn:disabled {
    cursor: wait;
    opacity: 0.7;
  }
  .receipt-image {
    display: block;
    max-width: min(100%, 520px);
    max-height: 520px;
    margin-top: 5px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: #fff;
  }
  .image-error {
    margin-top: 3px;
    color: var(--danger, #b42318);
    font-size: 0.75rem;
  }
  .detail-fields {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: 2px 10px;
    margin: 6px 0 0;
    padding: 6px 8px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--bg);
    color: var(--ink);
  }
  .detail-fields dt {
    color: var(--muted);
    font-weight: 500;
  }
  .detail-fields dd {
    margin: 0;
    word-break: break-word;
  }
  .detail-items {
    margin-top: 6px;
    overflow-x: auto;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--panel);
  }
  .detail-items table {
    width: 100%;
    margin: 0;
    border-collapse: collapse;
    font-size: 0.78rem;
    color: var(--ink);
  }
  .detail-items th,
  .detail-items td {
    padding: 4px 7px;
    border-bottom: 1px solid var(--line);
    text-align: left;
    vertical-align: top;
    background: transparent;
  }
  .detail-items tr:last-child td {
    border-bottom: none;
  }
  .detail-items th {
    color: var(--muted);
    font-weight: 600;
    white-space: nowrap;
  }
  .detail-items .num {
    text-align: right;
    white-space: nowrap;
  }
  .item-raw {
    margin-top: 1px;
    color: var(--faint);
    font-size: 0.7rem;
    word-break: break-word;
  }
  .raw-text {
    margin-top: 6px;
  }
  .raw-text summary {
    cursor: pointer;
    color: var(--muted);
  }
  .raw-text pre {
    margin: 4px 0 0;
    padding: 6px 8px;
    max-height: 220px;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    color: var(--ink);
    font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
    font-size: 0.72rem;
    line-height: 1.45;
  }
  .muted {
    color: var(--muted);
  }
</style>
