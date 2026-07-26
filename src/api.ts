import { invoke } from '@tauri-apps/api/core';
import type { AppSettings, DashboardData, Entry, EntryImage, ManualEntryInput, SaveSettingsInput } from './types';

export const api = {
  dashboard(date: string) {
    return invoke<DashboardData>('get_dashboard', { date });
  },
  recordScreenshot() {
    return invoke('record_screenshot');
  },
  importImage(path: string) {
    return invoke('import_image', { path });
  },
  readImageDataUrl(path: string) {
    return invoke<string>('read_image_data_url', { path });
  },
  readImageThumbnailDataUrl(path: string) {
    return invoke<string>('read_image_thumbnail_data_url', { path });
  },
  createManualEntry(input: ManualEntryInput) {
    return invoke<Entry>('create_manual_entry', { input });
  },
  updateEntry(entry: Entry) {
    return invoke<Entry>('update_entry', { entry });
  },
  addEntryImages(entryId: string, paths: string[]) {
    return invoke<EntryImage[]>('add_entry_images', { entryId, paths });
  },
  deleteEntryImage(imageId: string) {
    return invoke('delete_entry_image', { imageId });
  },
  deleteEntry(id: string) {
    return invoke('delete_entry', { id });
  },
  deleteCapture(id: string, deleteFile: boolean) {
    return invoke('delete_capture', { id, deleteFile });
  },
  retryCaptureAnalysis(captureId: string) {
    return invoke('retry_capture_analysis', { captureId });
  },
  generateDailySummary(date: string, force = false) {
    return invoke('generate_daily_summary', { date, force });
  },
  saveDailySummary(date: string, body: string) {
    return invoke('save_daily_summary', { date, body });
  },
  exportDay(date: string, format: 'markdown' | 'json' | 'pdf') {
    return invoke<string>('export_day', { date, format });
  },
  saveSettings(payload: SaveSettingsInput) {
    return invoke<AppSettings>('save_settings', { payload });
  },
  clearApiKey() {
    return invoke('clear_api_key');
  },
  setShortcutCaptureMode(active: boolean) {
    return invoke<void>('set_shortcut_capture_mode', { active });
  },
  openReleasePage() {
    return invoke('open_release_page');
  },
};
