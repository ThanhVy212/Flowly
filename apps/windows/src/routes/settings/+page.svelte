<script lang="ts">
  import { onMount } from 'svelte';
  import { installOcrAuto, isTauri, ocrStatus, removeOcrPack } from '$lib/backend';
  import type { OcrInstallProgressDto, OcrStatusDto } from '$lib/types';

  let status = $state<OcrStatusDto | null>(null);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let progress = $state<OcrInstallProgressDto | null>(null);

  const percent = $derived.by(() => {
    if (!progress || progress.totalBytes <= 0) return 0;
    if (progress.stage === 'done') return 100;
    return Math.min(99, Math.round((progress.downloadedBytes / progress.totalBytes) * 100));
  });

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
    progress = null;
    busy = true;
    try {
      const next = await installOcrAuto((update) => {
        progress = update;
      });
      status = next;
      notice = `Đã cài ${next.installInfo.packageName}. Khu vực kéo thả ảnh hóa đơn sẽ dùng Tesseract với vie.`;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      try {
        status = await ocrStatus();
      } catch {
        // Keep the last known status; the install error is already shown.
      }
    } finally {
      busy = false;
      progress = null;
    }
  }

  async function removePack() {
    error = null;
    notice = null;
    busy = true;
    try {
      status = await removeOcrPack();
      notice = 'Đã gỡ OCR tiếng Việt khỏi Flowly. Flowly đang dùng Windows OCR trở lại.';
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
    Bấm một nút để Flowly tự cài Tesseract + dữ liệu <code>vie</code>/<code>eng</code>
    vào thư mục dữ liệu của ứng dụng. Ảnh hóa đơn vẫn chỉ được xử lý trên máy.
  </p>

  {#if !isTauri}
    <p class="muted">
      Chế độ xem trước (trình duyệt): không kiểm tra được OCR. Mở app Tauri để cài/gỡ.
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
          {status.installedPack.name}
          {#if status.installedPack.version}
            · {status.installedPack.version}
          {/if}
          {#if status.installedPack.license}
            · {status.installedPack.license}
          {/if}
          {#if status.installedPack.source}
            <div class="path">{status.installedPack.source}</div>
          {/if}
        </dd>
      {/if}
    </dl>

    {#if status.active === 'tesseract' && !status.packManaged && !status.packDir}
      <p class="muted">
        Đang dùng Tesseract cài trên hệ thống. Flowly không sở hữu bản cài này; hãy gỡ
        bằng trình gỡ cài đặt của Tesseract nếu không cần nữa.
      </p>
    {/if}

    {#if busy}
      <div class="progress-wrap" role="status" aria-live="polite">
        <div class="progress-label">{progress?.message ?? 'Đang chuẩn bị cài OCR tiếng Việt…'}</div>
        <div
          class="progress-track"
          role="progressbar"
          aria-valuemin="0"
          aria-valuemax="100"
          aria-valuenow={percent}
        >
          <div class="progress-fill" style={`width: ${percent}%`}></div>
        </div>
        {#if progress && progress.totalBytes > 0}
          <div class="progress-size">
            {formatSize(progress.downloadedBytes)} / {formatSize(progress.totalBytes)}
          </div>
        {/if}
      </div>
    {/if}

    <div class="ocr-actions">
      {#if status.active !== 'tesseract'}
        <button class="btn" type="button" onclick={installPack} disabled={busy}>
          {busy ? 'Đang tải và cài đặt…' : 'Cài OCR tiếng Việt'}
        </button>
      {/if}
      {#if status.packDir}
        <button class="btn danger" type="button" onclick={removePack} disabled={busy}>
          {busy ? 'Đang xử lý…' : 'Gỡ OCR tiếng Việt'}
        </button>
      {/if}
    </div>

    <p class="install-note">
      Nút cài tự tải bản chính thức {status.installInfo.packageName} từ GitHub
      (giấy phép {status.installInfo.license}, khoảng
      {formatSize(status.installInfo.approxDownloadBytes)}) rồi cài vào thư mục dữ liệu
      của Flowly. Có thể gỡ riêng bất cứ lúc nào; không cần đổi ngôn ngữ Windows.
    </p>
  {/if}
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
  .progress-wrap {
    margin: 0 0 14px;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--panel-2);
    color: var(--ink);
    font-size: 12.5px;
  }
  .progress-label {
    margin-bottom: 7px;
  }
  .progress-track {
    height: 6px;
    overflow: hidden;
    border-radius: 999px;
    background: var(--line);
  }
  .progress-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--brand, #2f6f5e);
    transition: width 0.15s ease;
  }
  .progress-size {
    margin-top: 6px;
    color: var(--muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }
  .install-note {
    margin: 12px 0 0;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.5;
  }
  code {
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 12px;
  }
</style>
