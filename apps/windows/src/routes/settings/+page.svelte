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

  async function installPack() {
    error = null;
    notice = null;
    let file: string | null = null;
    try {
      file = await pickFile([{ name: 'Gói OCR (.zip)', extensions: ['zip'] }]);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      return;
    }
    if (!file) return;
    busy = true;
    try {
      status = await installOcrPack(file);
      notice =
        'Đã cài gói OCR tiếng Việt. Khu vực kéo thả ảnh hóa đơn sẽ dùng Tesseract với vie.';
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
      {#if !(status.active === 'tesseract' && status.packManaged)}
        <button class="btn" type="button" onclick={installPack} disabled={busy}>
          {busy ? 'Đang xử lý…' : 'Cài gói OCR từ file .zip…'}
        </button>
      {/if}
      {#if status.packDir}
        <button class="btn danger" type="button" onclick={removePack} disabled={busy}>
          Gỡ gói OCR của Flowly
        </button>
      {/if}
    </div>
  {/if}
</div>

<div class="panel">
  <h2>Lấy gói Tesseract ở đâu?</h2>
  <ol class="steps">
    <li>
      Tải Tesseract 5 cho Windows (bản cài hoặc bản portable rồi giải nén) và
      <code>vie.traineddata</code> (bộ <code>tessdata_fast</code> hoặc
      <code>tessdata_best</code>) từ kho <code>tesseract-ocr</code> trên GitHub.
    </li>
    <li>
      <strong>Cách A — cài Tesseract lên máy:</strong> chép
      <code>vie.traineddata</code> vào
      <code>&lt;thư mục Tesseract&gt;\tessdata</code> rồi mở lại trang này. Flowly tự
      nhận Tesseract hệ thống (gỡ bằng trình gỡ cài đặt của Tesseract).
    </li>
    <li>
      <strong>Cách B — gói .zip riêng cho Flowly:</strong> tạo file zip gồm
      <code>tesseract.exe</code>, các file <code>.dll</code> cùng thư mục và
      <code>tessdata\vie.traineddata</code> (có thể kèm <code>eng</code>/<code>osd</code>,
      bọc trong một thư mục con cũng được), rồi bấm <em>Cài gói OCR từ file .zip…</em>.
      Gói được giải nén vào <code>%APPDATA%\xu\ocr\tesseract</code> và gỡ riêng bằng nút
      <em>Gỡ gói OCR của Flowly</em>.
    </li>
  </ol>
  <p class="muted">
    Không cần đổi ngôn ngữ hiển thị của Windows. Ảnh hóa đơn chỉ được xử lý trên máy,
    không gửi lên mạng. Khi chưa có gói, Flowly tự quay về Windows OCR.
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
  .ocr-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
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
  code {
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 12px;
  }
</style>
