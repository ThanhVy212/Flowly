<script lang="ts">
  import { onMount } from 'svelte';
  import { installOcrPack, isTauri, ocrStatus, pickFile, removeOcrPack } from '$lib/backend';
  import type { OcrStatusDto } from '$lib/types';

  let status = $state<OcrStatusDto | null>(null);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  async function load() {
    if (!isTauri) {
      loading = false;
      return;
    }
    try {
      status = await ocrStatus();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  }

  onMount(load);

  async function installPack(path?: string) {
    error = null;
    notice = null;
    let file: string | null = path ?? null;
    if (!file) {
      try {
        file = await pickFile([{ name: 'Gói OCR (.zip)', extensions: ['zip'] }]);
      } catch (e) {
        error = e instanceof Error ? e.message : String(e);
        return;
      }
      if (!file) return;
    }
    busy = true;
    try {
      status = await installOcrPack(file);
      const installed = status.installedPack;
      notice = installed
        ? `Đã cài gói OCR tiếng Việt từ ${installed.zipName}. Khu vực kéo thả ảnh hóa đơn sẽ dùng Tesseract với vie.`
        : 'Đã cài gói OCR tiếng Việt. Khu vực kéo thả ảnh hóa đơn sẽ dùng Tesseract với vie.';
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  async function removePack() {
    error = null;
    notice = null;
    busy = true;
    try {
      status = await removeOcrPack();
      notice = 'Đã gỡ gói OCR tiếng Việt khỏi thư mục dữ liệu của Flowly.';
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  function sourceLabel(source: string): string {
    switch (source) {
      case 'managed':
        return 'gói của Flowly';
      case 'env':
        return 'biến môi trường XU_TESSERACT_DIR';
      case 'system':
        return 'Tesseract cài trên hệ thống';
      case 'path':
        return 'Tesseract trong PATH';
      default:
        return source;
    }
  }

  function catalogStatusLabel(value: string): string {
    switch (value) {
      case 'active':
        return 'Đang dùng';
      case 'available':
        return 'Có sẵn trong thư viện';
      case 'invalid':
        return 'File trong thư viện không hợp lệ';
      default:
        return 'Chưa có file trong thư viện';
    }
  }

  function formatSize(bytes: number): string {
    if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  }
</script>

{#if error}
  <div class="banner error" role="alert">{error}</div>
{/if}
{#if notice}
  <div class="banner success" role="status">{notice}</div>
{/if}

<div class="panel">
  <h2>OCR tiếng Việt (tuỳ chọn)</h2>
  <p class="sub">
    Windows không phát hành gói OCR tiếng Việt, nên OCR có sẵn của Windows chỉ dùng
    được <code>en-US</code>: đọc số tiền và ngày tốt nhưng dấu tiếng Việt có thể sai.
    Flowly không kèm sẵn Tesseract và không tự tải gì từ mạng — bạn có thể cài
    Tesseract + <code>vie.traineddata</code> riêng, hoặc gỡ gói đã cài khỏi Flowly bất
    cứ lúc nào.
  </p>

  {#if !isTauri}
    <p class="muted">
      Chế độ xem trước (trình duyệt): không kiểm tra được OCR. Mở app Tauri để cài/gỡ gói.
    </p>
  {:else if loading}
    <p class="muted">Đang kiểm tra OCR…</p>
  {:else if status}
    {#if status.active === 'tesseract'}
      <div class="banner success">
        Đang dùng <strong>{status.activeLanguage}</strong> — đọc được dấu tiếng Việt.
      </div>
    {:else}
      <div class="banner">
        Đang dùng Windows OCR (<strong>{status.activeLanguage ?? 'en-US'}</strong>) — dấu
        tiếng Việt có thể sai; luôn đối chiếu văn bản OCR thô trước khi lưu.
      </div>
    {/if}

    <dl class="ocr-status">
      <dt>Windows OCR</dt>
      <dd>
        {#if status.windowsLanguages.length > 0}
          {status.windowsLanguages.join(', ')}
        {:else}
          chưa có ngôn ngữ nào
        {/if}
      </dd>
      <dt>Tesseract</dt>
      <dd>
        {#if status.tesseract}
          {status.tesseract.version}
          ({sourceLabel(status.tesseract.source)}) · {status.tesseract.languages.join(', ')}
          {#if !status.tesseract.hasVietnamese}
            · <strong>thiếu <code>vie.traineddata</code></strong>
          {/if}
          <div class="path">{status.tesseract.dir}</div>
        {:else}
          chưa cài
        {/if}
      </dd>
      {#if status.installedPack}
        <dt>Gói đã cài</dt>
        <dd>
          {status.installedPack.zipName}
          {#if status.installedPack.source}
            · {status.installedPack.source}
          {/if}
          {#if status.installedPack.license}
            · {status.installedPack.license}
          {/if}
        </dd>
      {/if}
      {#if status.packDir}
        <dt>Gói trong Flowly</dt>
        <dd><div class="path">{status.packDir}</div></dd>
      {/if}
    </dl>

    {#if status.active === 'tesseract' && !status.packManaged && !status.packDir}
      <p class="muted">
        Đang dùng Tesseract cài trên hệ thống. Flowly không sở hữu bản cài này; hãy gỡ
        bằng trình gỡ cài đặt của Tesseract nếu không cần nữa.
      </p>
    {/if}

    <div class="ocr-actions">
      <button class="btn" type="button" onclick={() => installPack()} disabled={busy}>
        {busy ? 'Đang xử lý…' : 'Cài gói OCR từ file .zip…'}
      </button>
      {#if status.packDir}
        <button class="btn danger" type="button" onclick={removePack} disabled={busy}>
          Gỡ gói OCR của Flowly
        </button>
      {/if}
    </div>
  {/if}
</div>

{#if isTauri && status}
  <div class="panel">
    <h2>Thư viện gói OCR tiếng Việt</h2>
    <p class="sub">
      Thư viện gợi ý các gói Tesseract + <code>vie</code> (giấy phép Apache-2.0) và
      quét sẵn các file <code>.zip</code> bạn đặt trong thư mục cục bộ bên dưới. Flowly
      <strong>không tự tải gì từ mạng</strong>: bạn tự lấy/tạo gói rồi chọn cài, hoặc
      dùng nút <em>Cài gói OCR từ file .zip…</em> với file ở bất kỳ đâu.
    </p>
    <div class="path library-dir">{status.libraryDir || '(chưa xác định được thư mục thư viện)'}</div>

    <div class="catalog">
      {#each status.catalog as entry (entry.id)}
        <article class="pack-card" class:active={entry.status === 'active'}>
          <div class="pack-head">
            <h3>{entry.name}</h3>
            <span
              class="badge"
              class:ok={entry.status === 'active' || entry.status === 'available'}
              class:warn={entry.status === 'invalid'}
            >
              {catalogStatusLabel(entry.status)}
            </span>
          </div>
          <p class="pack-desc">{entry.description}</p>
          <div class="pack-meta">
            Nguồn: {entry.source} · Giấy phép: {entry.license} · {entry.approxSize} ·
            ngôn ngữ: {entry.languages.join(', ')}
          </div>
          <div class="pack-meta">
            Tên file trong thư viện: <code>{entry.fileNames.join(' / ')}</code>
            · <span class="source-url">{entry.sourceUrl}</span>
          </div>
          {#if entry.status === 'available' && entry.localPath}
            <div class="pack-actions">
              <button
                class="btn"
                type="button"
                onclick={() => installPack(entry.localPath ?? undefined)}
                disabled={busy}
              >
                Cài gói này từ thư viện
              </button>
            </div>
          {:else if entry.status === 'invalid'}
            <div class="problem">
              File trong thư viện chưa dùng được{#if entry.localPath}: {entry.localPath}{/if} —
              hãy tạo lại bằng script bên dưới hoặc chọn file .zip khác.
            </div>
          {:else if entry.status === 'missing'}
            <div class="pack-meta">
              Chưa có file. Tạo bằng script bên dưới rồi chép vào thư mục thư viện (hoặc
              chọn file trực tiếp) — không có nút tải tự động.
            </div>
          {/if}
        </article>
      {/each}
    </div>

    <h3 class="library-title">File trong thư viện ({status.library.length})</h3>
    {#if status.library.length === 0}
      <p class="muted">
        Thư mục thư viện đang trống. Đặt file <code>.zip</code> gói OCR vào
        <code>{status.libraryDir}</code> rồi mở lại trang này, hoặc bấm
        <em>Cài gói OCR từ file .zip…</em> để chọn file ở bất kỳ đâu.
      </p>
    {:else}
      <ul class="library-list">
        {#each status.library as pack (pack.path)}
          <li>
            <div class="library-info">
              <div>
                <strong>{pack.fileName}</strong>
                <span class="muted">
                  · {formatSize(pack.byteSize)} · {pack.languages.length > 0
                    ? pack.languages.join(', ')
                    : 'không rõ ngôn ngữ'}
                </span>
                {#if pack.installed}
                  <span class="badge ok">đang cài</span>
                {/if}
              </div>
              {#if pack.problem}
                <div class="problem">{pack.problem}</div>
              {/if}
              <div class="path">{pack.path}</div>
            </div>
            {#if pack.valid && !pack.installed}
              <button
                class="btn secondary"
                type="button"
                onclick={() => installPack(pack.path)}
                disabled={busy}
              >
                Cài gói này
              </button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
{/if}

<div class="panel">
  <h2>Lấy gói Tesseract ở đâu?</h2>
  <ol class="steps">
    <li>
      Tải Tesseract 5 cho Windows (bản cài hoặc bản portable rồi giải nén) và
      <code>vie.traineddata</code> (bộ <code>tessdata_fast</code> hoặc
      <code>tessdata_best</code>) từ kho <code>tesseract-ocr</code> trên GitHub bằng
      trình duyệt của bạn. Gói và dữ liệu huấn luyện dùng giấy phép Apache-2.0; Flowly
      không tải thay và không kèm sẵn các file này.
    </li>
    <li>
      <strong>Cách A — cài Tesseract lên máy:</strong> chép
      <code>vie.traineddata</code> vào
      <code>&lt;thư mục Tesseract&gt;\tessdata</code> rồi mở lại trang này. Flowly tự
      nhận Tesseract hệ thống (gỡ bằng trình gỡ cài đặt của Tesseract).
    </li>
    <li>
      <strong>Cách B — tạo gói .zip cho thư viện Flowly:</strong> nếu đã cài Tesseract
      trên máy, chạy script để đóng gói <code>tesseract.exe</code>, các file
      <code>.dll</code> và <code>tessdata\vie.traineddata</code> vào thư viện:
      <pre class="code-block">.\scripts\make-ocr-pack.ps1 `
  -TesseractDir "C:\Program Files\Tesseract-OCR" `
  -Out "$env:APPDATA\xu\ocr\library\flowly-ocr-vi-fast.zip"</pre>
      Mở lại trang này, mục <em>Tesseract + vie (tessdata_fast)</em> sẽ báo
      <em>Có sẵn trong thư viện</em> để bấm cài. Gói tự tạo khác cũng có thể chép vào
      thư mục thư viện hoặc chọn qua nút <em>Cài gói OCR từ file .zip…</em> (có thể bọc
      trong một thư mục con).
    </li>
  </ol>
  <p class="muted">
    Gói được giải nén vào <code>%APPDATA%\xu\ocr\tesseract</code> và gỡ riêng bằng nút
    <em>Gỡ gói OCR của Flowly</em>. Không cần đổi ngôn ngữ hiển thị của Windows. Ảnh
    hóa đơn chỉ được xử lý trên máy, không gửi lên mạng. Khi chưa có gói, Flowly tự
    quay về Windows OCR.
  </p>
</div>

<style>
  .ocr-status {
    display: grid;
    grid-template-columns: 150px 1fr;
    gap: 8px 14px;
    margin: 0 0 14px;
    font-size: 13px;
  }
  .ocr-status dt {
    color: var(--muted);
    font-weight: 600;
  }
  .ocr-status dd {
    margin: 0;
  }
  .path {
    margin-top: 4px;
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 11.5px;
    color: var(--faint);
    word-break: break-all;
  }
  .library-dir {
    margin: 0 0 14px;
  }
  .ocr-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .catalog {
    display: grid;
    gap: 10px;
    margin: 0 0 16px;
  }
  .pack-card {
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface, #fff);
  }
  .pack-card.active {
    border-color: var(--brand, #2f6f5e);
  }
  .pack-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .pack-head h3,
  .library-title {
    margin: 0;
    font-size: 14px;
  }
  .pack-desc {
    margin: 6px 0 8px;
    font-size: 13px;
    line-height: 1.5;
  }
  .pack-meta {
    margin-top: 4px;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.5;
    word-break: break-word;
  }
  .source-url {
    word-break: break-all;
  }
  .pack-actions {
    margin-top: 10px;
  }
  .badge {
    display: inline-block;
    padding: 1px 8px;
    border: 1px solid var(--line);
    border-radius: 999px;
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
  }
  .badge.ok {
    border-color: var(--brand, #2f6f5e);
    color: var(--brand-strong, #245346);
  }
  .badge.warn {
    border-color: var(--danger, #b42318);
    color: var(--danger, #b42318);
  }
  .problem {
    margin-top: 6px;
    color: var(--danger, #b42318);
    font-size: 12px;
    line-height: 1.45;
  }
  .library-title {
    margin-bottom: 8px;
  }
  .library-list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: grid;
    gap: 8px;
  }
  .library-list li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 9px 12px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    font-size: 13px;
  }
  .library-info {
    min-width: 0;
    flex: 1 1 220px;
  }
  .steps {
    margin: 10px 0 12px;
    padding-left: 20px;
    font-size: 13px;
    line-height: 1.55;
  }
  .steps li + li {
    margin-top: 6px;
  }
  .code-block {
    margin: 8px 0 6px;
    padding: 9px 11px;
    overflow-x: auto;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface-2, #f6f7f6);
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 11.5px;
    line-height: 1.5;
    white-space: pre;
  }
  code {
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 12px;
  }
</style>
