import {
  ackWeeklyReport,
  getStatus,
  getWeeklyReportReminder,
  isTauri
} from './backend';
import type { StatusDto, WeeklyReportReminderDto } from './types';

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
  /** Latest Saturday weekly report state; drives the in-app reminder banner. */
  reminder = $state<WeeklyReportReminderDto | null>(null);
  reminderRequest = 0;

  async refreshReminder(today?: string): Promise<void> {
    const request = ++this.reminderRequest;
    try {
      const reminder = await getWeeklyReportReminder(today);
      if (request !== this.reminderRequest) return;
      this.reminder = reminder;
    } catch {
      // The reminder must never block the app or overwrite a DB error.
    }
  }

  async acknowledgeReminder(today?: string): Promise<void> {
    try {
      const reminder = await ackWeeklyReport(today);
      this.reminderRequest += 1;
      this.reminder = reminder;
    } catch (error) {
      this.error = message(error);
    }
  }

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
