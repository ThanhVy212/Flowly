import { getStatus, isTauri } from './backend';
import type { StatusDto } from './types';

function message(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error);
}

class AppState {
  status = $state<StatusDto | null>(null);
  error = $state<string | null>(null);
  loading = $state(true);
  /** True when the UI runs in a normal browser, without the Tauri backend. */
  preview = !isTauri;
  statusRequest = 0;

  async refreshStatus(): Promise<void> {
    const request = ++this.statusRequest;
    this.loading = true;
    try {
      const status = await getStatus();
      if (request !== this.statusRequest) return;
      this.status = status;
      this.error = null;
    } catch (error) {
      if (request !== this.statusRequest) return;
      this.error = message(error);
    } finally {
      if (request === this.statusRequest) this.loading = false;
    }
  }

  fail(error: unknown): void {
    this.error = message(error);
  }

  clearError(): void {
    this.error = null;
  }
}

export const app = new AppState();
export { message };
