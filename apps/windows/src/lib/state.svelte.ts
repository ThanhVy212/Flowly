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

  async refreshStatus(): Promise<void> {
    this.loading = true;
    try {
      this.status = await getStatus();
      this.error = null;
    } catch (error) {
      this.error = message(error);
    } finally {
      this.loading = false;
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
