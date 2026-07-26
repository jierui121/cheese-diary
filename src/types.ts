export type CaptureStatus = 'queued' | 'pending_config' | 'analyzing' | 'done' | 'failed';

export interface Capture {
  id: string;
  filePath: string;
  createdAt: string;
  localDate: string;
  appName?: string | null;
  processName?: string | null;
  windowTitle?: string | null;
  status: CaptureStatus;
  errorMessage?: string | null;
  rawAiOutput?: string | null;
}

export interface Entry {
  id: string;
  captureId?: string | null;
  date: string;
  fuzzyTime: string;
  title: string;
  description: string;
  location?: string | null;
  people?: string | null;
  task?: string | null;
  confidence?: number | null;
  sourceType: 'ai' | 'manual' | 'upload';
  userLocked: boolean;
  createdAt: string;
  updatedAt: string;
  startTime?: string | null;
  endTime?: string | null;
  durationMinutes?: number | null;
  images: EntryImage[];
}

export interface EntryImage {
  id: string;
  entryId: string;
  filePath: string;
  thumbnailPath?: string | null;
  thumbnailVersion: number;
  createdAt: string;
}

export interface DailySummary {
  date: string;
  body: string;
  generatedAt: string;
  model: string;
  userEdited: boolean;
}

export interface AppSettings {
  baseUrl: string;
  model: string;
  apiMode: 'chat_completions' | 'responses';
  shortcut: string;
  dailyStartTime: string;
  screenshotDir: string;
  exportDir: string;
  language: string;
  releaseUrl: string;
}

export interface DashboardData {
  date: string;
  captures: Capture[];
  entries: Entry[];
  summary?: DailySummary | null;
  settings: AppSettings;
  hasApiKey: boolean;
}

export interface ManualEntryInput {
  date: string;
  fuzzyTime: string;
  title: string;
  description: string;
  location?: string | null;
  people?: string | null;
  task?: string | null;
  startTime?: string | null;
  endTime?: string | null;
  durationMinutes?: number | null;
  imagePaths: string[];
}

export interface SaveSettingsInput {
  settings: AppSettings;
  apiKey?: string | null;
}
