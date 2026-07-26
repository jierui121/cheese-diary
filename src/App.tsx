import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import { api } from './api';
import { LocalImage } from './image-source';
import type { AppSettings, DashboardData, Entry, EntryImage, ManualEntryInput } from './types';
import { captureStatusLabel, localDateString } from './utils';
import './styles.css';

type TabKey = 'today' | 'edit' | 'settings';
type Notice = { kind: 'warn' | 'error'; text: string } | null;
type EntrySaveHandler = (entry: Entry) => Promise<unknown> | unknown;
type ExportFormat = 'markdown' | 'json' | 'pdf';
type ExportResult = { format: ExportFormat; path: string };
type BusyAction =
  | 'record-screenshot'
  | 'create-manual-entry'
  | 'add-entry-images'
  | 'update-entry'
  | 'delete-entry-image'
  | 'delete-capture'
  | 'generate-summary'
  | 'save-summary'
  | 'save-settings'
  | 'clear-api-key'
  | 'open-release'
  | `export-${ExportFormat}`;

const kimiDefaults = {
  baseUrl: 'https://api.moonshot.cn/v1',
  model: 'kimi-k2.6',
  apiMode: 'chat_completions' as const,
};

const emptySettings: AppSettings = {
  ...kimiDefaults,
  shortcut: 'Ctrl+Alt+R',
  dailyStartTime: '00:00',
  screenshotDir: '',
  exportDir: '',
  language: 'zh-CN',
  releaseUrl: 'https://github.com/your-name/cheese-diary/releases',
};

const emptyManual = (date: string): ManualEntryInput => ({
  date,
  fuzzyTime: currentTimeString(),
  title: '',
  description: '',
  location: '',
  people: '',
  task: '',
  startTime: '',
  endTime: '',
  durationMinutes: null,
  imagePaths: [],
});

function shortcutFromKeyboardEvent(event: KeyboardEvent): string | null {
  const key = normalizeShortcutKey(event);
  if (!key) return null;
  const parts: string[] = [];
  if (event.ctrlKey) parts.push('Ctrl');
  if (event.altKey) parts.push('Alt');
  if (event.shiftKey) parts.push('Shift');
  if (event.metaKey) parts.push('Win');
  if (parts.length === 0) return null;
  parts.push(key);
  return parts.join('+');
}

function normalizeShortcutKey(event: KeyboardEvent): string | null {
  if (/^Key[A-Z]$/.test(event.code)) return event.code.replace('Key', '');
  if (/^Digit[0-9]$/.test(event.code)) return event.code.replace('Digit', '');
  return null;
}

function titleFromContent(content: string): string {
  const normalized = content.trim().replace(/\s+/g, ' ');
  const firstLine = normalized.split(/\r?\n/)[0] ?? '';
  const sentence = firstLine.split(/[。！？!?]/)[0]?.trim() || firstLine;
  return sentence.slice(0, 24) || '手动记录';
}

function currentTimeString(date = new Date()): string {
  return `${date.getHours()}`.padStart(2, '0') + ':' + `${date.getMinutes()}`.padStart(2, '0');
}

function timeParts(value: string): [string, string] {
  const match = value.match(/^(\d{1,2}):(\d{1,2})$/);
  if (!match) return ['00', '00'];
  const [, hour = '00', minute = '00'] = match;
  return [hour.padStart(2, '0').slice(0, 2), minute.padStart(2, '0').slice(0, 2)];
}

function updateTimePart(value: string, part: 'hour' | 'minute', nextValue: string): string {
  const [hour, minute] = timeParts(value);
  const numeric = Number(nextValue);
  const max = part === 'hour' ? 23 : 59;
  const safe = Number.isFinite(numeric) ? Math.min(Math.max(numeric, 0), max) : 0;
  const next = `${safe}`.padStart(2, '0');
  return part === 'hour' ? `${next}:${minute}` : `${hour}:${next}`;
}

function minutesFromTime(value: string): number {
  const [hour, minute] = timeParts(value);
  return Number(hour) * 60 + Number(minute);
}

function timeProgress(value: string, dailyStartTime: string): number {
  const start = minutesFromTime(dailyStartTime);
  const current = minutesFromTime(value);
  return ((current - start + 1440) % 1440) / 1439;
}

function exportFormatLabel(format: ExportFormat): string {
  return { markdown: 'Markdown', json: 'JSON', pdf: 'PDF' }[format];
}

function exportBusyAction(format: ExportFormat): BusyAction {
  return `export-${format}`;
}

function fileNameFromPath(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
}

export default function App() {
  const [activeTab, setActiveTab] = useState<TabKey>('today');
  const [date, setDate] = useState(localDateString());
  const [dashboard, setDashboard] = useState<DashboardData | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyActions, setBusyActions] = useState<Set<BusyAction>>(() => new Set());
  const [notice, setNotice] = useState<Notice>(null);
  const [manual, setManual] = useState<ManualEntryInput>(() => emptyManual(localDateString()));
  const [settingsDraft, setSettingsDraft] = useState<AppSettings>(emptySettings);
  const [apiKeyDraft, setApiKeyDraft] = useState('');
  const [summaryDraft, setSummaryDraft] = useState('');
  const [exportResult, setExportResult] = useState<ExportResult | null>(null);
  const settingsDirtyRef = useRef(false);

  const updateSettingsDraft = useCallback((settings: AppSettings) => {
    settingsDirtyRef.current = true;
    setSettingsDraft(settings);
  }, []);

  const setShortcutCaptureMode = useCallback((active: boolean) => api.setShortcutCaptureMode(active), []);

  const load = useCallback(async (targetDate = date, showLoading = true) => {
    if (showLoading) setLoading(true);
    try {
      const data = await api.dashboard(targetDate);
      setDashboard(data);
      if (!settingsDirtyRef.current) {
        setSettingsDraft(data.settings);
      }
      setSummaryDraft(data.summary?.body ?? '');
    } catch (error) {
      setNotice({ kind: 'error', text: `加载失败：${String(error)}` });
    } finally {
      if (showLoading) setLoading(false);
    }
  }, [date]);

  useEffect(() => {
    setManual((current) => ({ ...current, date }));
    setExportResult(null);
    void load(date);
  }, [date, load]);

  useEffect(() => {
    const unlisteners: Array<() => void> = [];
    const wire = async () => {
      unlisteners.push(await listen('capture-updated', () => void load(date, false)));
      unlisteners.push(await listen('entry-updated', () => void load(date, false)));
      unlisteners.push(await listen<string>('navigate', (event) => {
        const next = event.payload;
        if (next === 'settings' || next === 'today' || next === 'edit') {
          setActiveTab(next);
          void load(date, false);
        }
      }));
    };
    void wire();
    return () => {
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [date, load]);

  function setActionBusy(action: BusyAction, busy: boolean) {
    setBusyActions((current) => {
      const next = new Set(current);
      if (busy) next.add(action);
      else next.delete(action);
      return next;
    });
  }

  async function runAction<T>(busyAction: BusyAction, action: () => Promise<T>) {
    setActionBusy(busyAction, true);
    setNotice(null);
    try {
      const result = await action();
      await load(date, false);
      return result;
    } catch (error) {
      setNotice({ kind: 'error', text: String(error) });
      return null;
    } finally {
      setActionBusy(busyAction, false);
    }
  }

  async function runLocalAction<T>(busyAction: BusyAction, action: () => Promise<T>) {
    setActionBusy(busyAction, true);
    setNotice(null);
    try {
      return await action();
    } catch (error) {
      setNotice({ kind: 'error', text: String(error) });
      return null;
    } finally {
      setActionBusy(busyAction, false);
    }
  }

  async function handleRecordScreenshot() {
    await runAction('record-screenshot', () => api.recordScreenshot());
  }

  async function handleAddManualImages() {
    const selected = await open({
      multiple: true,
      filters: [{ name: '图片', extensions: ['png', 'jpg', 'jpeg', 'webp', 'bmp'] }],
    });
    const paths = Array.isArray(selected) ? selected : typeof selected === 'string' ? [selected] : [];
    if (paths.length === 0) return;
    setManual((current) => ({
      ...current,
      imagePaths: [...current.imagePaths, ...paths].slice(0, 4),
    }));
  }

  async function handleCreateManualEntry() {
    if (!manual.fuzzyTime.trim() || !manual.description.trim()) {
      setNotice({ kind: 'warn', text: '请填写时间和内容。' });
      return;
    }
    const input: ManualEntryInput = {
      ...manual,
      title: titleFromContent(manual.description),
      location: '',
      people: '',
      task: '',
      startTime: '',
      endTime: '',
      durationMinutes: null,
      imagePaths: manual.imagePaths,
    };
    const entry = await runLocalAction('create-manual-entry', () => api.createManualEntry(input));
    if (entry) {
      setDashboard((current) => current ? { ...current, entries: [...current.entries, entry] } : current);
      setManual(emptyManual(date));
    }
  }

  async function handleAddEntryImages(entryId: string, paths: string[]) {
    const images = await runLocalAction('add-entry-images', () => api.addEntryImages(entryId, paths));
    if (images) {
      setDashboard((current) => current ? {
        ...current,
        entries: current.entries.map((entry) => entry.id === entryId
          ? { ...entry, images: [...entry.images, ...images] }
          : entry),
      } : current);
    }
    return images;
  }

  async function handleGenerateSummary(force = false) {
    await runAction('generate-summary', () => api.generateDailySummary(date, force));
  }

  async function handleSaveSummary() {
    await runAction('save-summary', () => api.saveDailySummary(date, summaryDraft));
  }

  async function handleExport(format: ExportFormat) {
    const path = await runAction(`export-${format}`, () => api.exportDay(date, format));
    if (path) {
      setExportResult({ format, path });
    }
  }

  async function handleSaveSettings() {
    await runAction('save-settings', async () => {
      const saved = await api.saveSettings({ settings: settingsDraft, apiKey: apiKeyDraft || null });
      settingsDirtyRef.current = false;
      setSettingsDraft(saved);
      setDashboard((current) => current ? {
        ...current,
        settings: saved,
        hasApiKey: current.hasApiKey || Boolean(apiKeyDraft.trim()),
      } : current);
      setApiKeyDraft('');
      return saved;
    });
  }

  return (
    <main className="app-shell">
      <aside className="sidebar">
        <div className="brand-card">
          <div className="brand-mark">酪</div>
          <div>
            <p className="eyebrow">Public Beta</p>
            <h1>本地记录</h1>
          </div>
        </div>
        <nav className="nav-stack" aria-label="主导航">
          <button className={activeTab === 'today' ? 'active' : ''} onClick={() => setActiveTab('today')}>今日记录</button>
          <button className={activeTab === 'edit' ? 'active' : ''} onClick={() => setActiveTab('edit')}>补录与证据</button>
          <button className={activeTab === 'settings' ? 'active' : ''} onClick={() => setActiveTab('settings')}>设置</button>
        </nav>
        <div className="quick-box">
          <p>截图快捷键</p>
          <strong>{dashboard?.settings.shortcut ?? 'Ctrl+Alt+R'}</strong>
          <button disabled={busyActions.has('record-screenshot')} onClick={handleRecordScreenshot}>立即截图记录</button>
        </div>
      </aside>

      <section className="workspace">
        <header className="topbar">
          <label className="date-picker">
            日期
            <input type="date" value={date} onChange={(event) => setDate(event.target.value)} />
          </label>
        </header>

        {notice ? <div className={`notice ${notice.kind}`}>{notice.text}</div> : null}
        {loading ? <div className="loading-card">正在加载...</div> : null}

        {!loading && activeTab === 'today' && dashboard && (
          <TodayPanel
            data={dashboard}
            summaryDraft={summaryDraft}
            setSummaryDraft={setSummaryDraft}
            exportResult={exportResult}
            isGeneratingSummary={busyActions.has('generate-summary')}
            isSavingSummary={busyActions.has('save-summary')}
            isExporting={(format) => busyActions.has(exportBusyAction(format))}
            onGenerateSummary={handleGenerateSummary}
            onSaveSummary={handleSaveSummary}
            onExport={handleExport}
            onSaveEntry={(entry) => runAction('update-entry', () => api.updateEntry(entry))}
            onAddEntryImages={handleAddEntryImages}
            onDeleteEntryImage={(imageId) => runAction('delete-entry-image', () => api.deleteEntryImage(imageId))}
          />
        )}

        {!loading && activeTab === 'edit' && dashboard && (
          <EditPanel
            manual={manual}
            setManual={setManual}
            captures={dashboard.captures}
            isCreatingManualEntry={busyActions.has('create-manual-entry')}
            isDeletingCapture={busyActions.has('delete-capture')}
            onCreateManual={handleCreateManualEntry}
            onAddManualImages={handleAddManualImages}
            onRemoveManualImage={(index) => setManual((current) => ({
              ...current,
              imagePaths: current.imagePaths.filter((_, currentIndex) => currentIndex !== index),
            }))}
            onDeleteCapture={(id) => runAction('delete-capture', () => api.deleteCapture(id, true))}
          />
        )}

        {!loading && activeTab === 'settings' && dashboard && (
          <SettingsPanel
            settings={settingsDraft}
            setSettings={updateSettingsDraft}
            apiKeyDraft={apiKeyDraft}
            setApiKeyDraft={setApiKeyDraft}
            hasApiKey={dashboard.hasApiKey}
            isSaving={busyActions.has('save-settings')}
            isClearingApiKey={busyActions.has('clear-api-key')}
            onSave={handleSaveSettings}
            onShortcutCaptureMode={setShortcutCaptureMode}
            onClearApiKey={() => runAction('clear-api-key', () => api.clearApiKey())}
            onOpenRelease={() => runAction('open-release', () => api.openReleasePage())}
          />
        )}
      </section>
    </main>
  );
}

function TodayPanel(props: {
  data: DashboardData;
  summaryDraft: string;
  setSummaryDraft: (value: string) => void;
  exportResult: ExportResult | null;
  isGeneratingSummary: boolean;
  isSavingSummary: boolean;
  isExporting: (format: ExportFormat) => boolean;
  onGenerateSummary: (force?: boolean) => void;
  onSaveSummary: () => void;
  onExport: (format: ExportFormat) => void;
  onSaveEntry: EntrySaveHandler;
  onAddEntryImages: (entryId: string, paths: string[]) => Promise<unknown> | unknown;
  onDeleteEntryImage: (imageId: string) => Promise<unknown> | unknown;
}) {
  const { data } = props;
  const sortedEntries = useMemo(() => [...data.entries].sort((left, right) => (
    timeProgress(left.fuzzyTime, data.settings.dailyStartTime) - timeProgress(right.fuzzyTime, data.settings.dailyStartTime)
  )), [data.entries, data.settings.dailyStartTime]);
  const pendingCount = data.captures.filter((capture) => ['queued', 'pending_config', 'analyzing'].includes(capture.status)).length;
  return (
    <div className="panel-grid">
      <section className="card wide">
        <div className="section-head">
          <div>
            <h3>日总结</h3>
          </div>
          <div className="button-row">
            <button disabled={props.isExporting('markdown')} className="secondary" onClick={() => props.onExport('markdown')}>导出 MD</button>
            <button disabled={props.isExporting('json')} className="secondary" onClick={() => props.onExport('json')}>导出 JSON</button>
            <button disabled={props.isExporting('pdf')} className="secondary" onClick={() => props.onExport('pdf')}>导出 PDF</button>
          </div>
        </div>
        <textarea
          className="summary-editor"
          value={props.summaryDraft}
          onChange={(event) => props.setSummaryDraft(event.target.value)}
          placeholder="点击“AI生成总结”，或直接写下今天的总结。"
          disabled={props.isGeneratingSummary || props.isSavingSummary}
        />
        <div className="export-guide" aria-live="polite">
          <p>Markdown 适合阅读与分享，JSON 用于备份日总结和日程，PDF 适合打印或归档。</p>
          <p className="export-format-note">选择格式后，此处会显示生成文件的保存位置；导出目录可在设置中修改。</p>
          {props.exportResult ? (
            <p className="export-result">
              已导出 {exportFormatLabel(props.exportResult.format)} 文件 <strong>{fileNameFromPath(props.exportResult.path)}</strong>
              <span>保存位置：<code>{props.exportResult.path}</code></span>
            </p>
          ) : null}
        </div>
        <div className="button-row right">
          <button disabled={props.isGeneratingSummary || props.isSavingSummary} className="secondary" onClick={props.onSaveSummary}>保存</button>
          <button disabled={props.isGeneratingSummary || props.isSavingSummary} onClick={() => props.onGenerateSummary(false)}>
            {props.isGeneratingSummary ? 'AI生成中…' : 'AI生成总结'}
          </button>
        </div>
      </section>

      <p className="queue-line">
        {pendingCount > 0 ? `图片分析中，剩余 ${pendingCount} 张` : '暂无待分析图片'}
      </p>

      <section className="card">
        <div className="section-head compact timeline-head">
          <h3>活动时间线</h3>
          <span className="timeline-count">{sortedEntries.length}</span>
        </div>
        <div className="entry-list">
          {sortedEntries.length === 0 ? <Empty text="还没有活动。按快捷键或手动补录开始。" /> : sortedEntries.map((entry) => (
            <EntryCard
              key={entry.id}
              entry={entry}
              onSave={props.onSaveEntry}
              onAddImages={props.onAddEntryImages}
              onDeleteImage={props.onDeleteEntryImage}
            />
          ))}
        </div>
      </section>
    </div>
  );
}

function EditPanel(props: {
  manual: ManualEntryInput;
  setManual: (value: ManualEntryInput) => void;
  captures: DashboardData['captures'];
  isCreatingManualEntry: boolean;
  isDeletingCapture: boolean;
  onCreateManual: () => void;
  onAddManualImages: () => void;
  onRemoveManualImage: (index: number) => void;
  onDeleteCapture: (id: string) => void;
}) {
  return (
    <div className="panel-grid edit-layout">
      <section className="card">
        <div className="section-head compact"><h3>手动补录</h3></div>
        <div className="form-grid">
          <TimeInputs value={props.manual.fuzzyTime} onChange={(time) => props.setManual({ ...props.manual, fuzzyTime: time })} />
          <label className="span-2">内容<textarea value={props.manual.description} onChange={(event) => props.setManual({ ...props.manual, description: event.target.value })} placeholder="例如：晚上继续完善设置页，并整理今天的截图记录。" /></label>
        </div>
        <PendingImageGrid paths={props.manual.imagePaths} onAdd={props.onAddManualImages} onRemove={props.onRemoveManualImage} />
        <div className="button-row right">
          <button disabled={props.isCreatingManualEntry} onClick={props.onCreateManual}>
            {props.isCreatingManualEntry ? '保存中…' : '保存手动条目'}
          </button>
        </div>
      </section>

      <section className="card wide">
        <div className="section-head compact"><h3>截图证据管理</h3></div>
        <div className="capture-list">
          {props.captures.map((capture) => (
            <article key={capture.id} className="capture-item">
              <div className="capture-copy">
                <strong>{captureStatusLabel(capture.status)}</strong>
                <p className="path-text">{capture.filePath}</p>
              </div>
              <button disabled={props.isDeletingCapture} className="danger" onClick={() => props.onDeleteCapture(capture.id)}>删除</button>
            </article>
          ))}
        </div>
      </section>
    </div>
  );
}

function SettingsPanel(props: {
  settings: AppSettings;
  setSettings: (settings: AppSettings) => void;
  apiKeyDraft: string;
  setApiKeyDraft: (value: string) => void;
  hasApiKey: boolean;
  isSaving: boolean;
  isClearingApiKey: boolean;
  onSave: () => void;
  onShortcutCaptureMode: (active: boolean) => Promise<void>;
  onClearApiKey: () => void;
  onOpenRelease: () => void;
}) {
  const { settings, setSettings } = props;
  const [isCapturingShortcut, setIsCapturingShortcut] = useState(false);
  const [shortcutHint, setShortcutHint] = useState('');
  const [directoryHint, setDirectoryHint] = useState('');
  const applyKimiDefaults = () => setSettings({ ...settings, ...kimiDefaults });

  async function chooseDirectory(field: 'screenshotDir' | 'exportDir', title: string) {
    try {
      const selected = await open({ directory: true, multiple: false, title });
      if (typeof selected === 'string') {
        setSettings({ ...settings, [field]: selected });
        setDirectoryHint('');
      }
    } catch (error) {
      setDirectoryHint(`无法打开目录选择窗口：${String(error)}`);
    }
  }

  async function toggleShortcutCapture() {
    const nextActive = !isCapturingShortcut;
    try {
      await props.onShortcutCaptureMode(nextActive);
      setShortcutHint('');
      setIsCapturingShortcut(nextActive);
    } catch (error) {
      setShortcutHint(`无法切换快捷键捕捉状态：${String(error)}`);
    }
  }

  useEffect(() => {
    if (!isCapturingShortcut) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') {
        setIsCapturingShortcut(false);
        setShortcutHint('');
        void props.onShortcutCaptureMode(false);
        return;
      }
      const shortcut = shortcutFromKeyboardEvent(event);
      if (!shortcut) {
        setShortcutHint('请按下 Ctrl / Alt / Shift / Win 加字母或数字。');
        return;
      }
      setSettings({ ...settings, shortcut });
      setIsCapturingShortcut(false);
      setShortcutHint('');
      void props.onShortcutCaptureMode(false);
    };
    window.addEventListener('keydown', handleKeyDown, true);
    return () => {
      window.removeEventListener('keydown', handleKeyDown, true);
      void props.onShortcutCaptureMode(false);
    };
  }, [isCapturingShortcut, props.onShortcutCaptureMode, setSettings, settings]);

  return (
    <div className="panel-grid settings-layout">
      <section className="card wide">
        <div className="section-head compact"><h3>模型配置</h3></div>
        <div className="form-grid">
          <label>Base URL<input value={settings.baseUrl} onChange={(event) => setSettings({ ...settings, baseUrl: event.target.value })} /></label>
          <label>Model<input value={settings.model} onChange={(event) => setSettings({ ...settings, model: event.target.value })} /></label>
          <label>接口类型
            <select value={settings.apiMode} onChange={(event) => setSettings({ ...settings, apiMode: event.target.value as AppSettings['apiMode'] })}>
              <option value="chat_completions">Chat Completions 兼容</option>
              <option value="responses">Responses API</option>
            </select>
          </label>
          <label>API Key<input type="password" value={props.apiKeyDraft} onChange={(event) => props.setApiKeyDraft(event.target.value)} placeholder={props.hasApiKey ? '已保存，留空表示不修改' : '尚未保存 API Key'} /></label>
        </div>
        <div className="button-row right">
          <button className="secondary" onClick={applyKimiDefaults}>使用 Kimi 默认配置</button>
        </div>
        <p className="privacy-note">Kimi 默认配置：Base URL 为 https://api.moonshot.cn/v1，模型为 kimi-k2.6，接口类型为 Chat Completions。隐私提示：按下截图快捷键即表示同意将该截图发送给你配置的 AI API；原图默认保存在本地。</p>
      </section>

      <section className="card wide">
        <div className="section-head compact"><h3>应用设置</h3></div>
        <div className="form-grid">
          <div className="field-block">
            <span>快捷键</span>
            <div className={`shortcut-capture ${isCapturingShortcut ? 'listening' : ''}`}>
              <strong>{isCapturingShortcut ? '按下新的快捷键组合' : settings.shortcut}</strong>
              <button type="button" className="secondary" onClick={() => void toggleShortcutCapture()}>
                {isCapturingShortcut ? '取消' : '修改'}
              </button>
            </div>
            {shortcutHint ? <p className="field-hint">{shortcutHint}</p> : null}
          </div>
          <label>语言<input value={settings.language} onChange={(event) => setSettings({ ...settings, language: event.target.value })} /></label>
          <label>每日起始时间<input type="time" value={settings.dailyStartTime} onChange={(event) => setSettings({ ...settings, dailyStartTime: event.target.value })} /></label>
          <label className="span-2">截图目录
            <div className="directory-picker">
              <input value={settings.screenshotDir} onChange={(event) => setSettings({ ...settings, screenshotDir: event.target.value })} />
              <button type="button" className="secondary" onClick={() => void chooseDirectory('screenshotDir', '选择截图保存目录')}>选择目录</button>
            </div>
          </label>
          <label className="span-2">导出目录
            <div className="directory-picker">
              <input value={settings.exportDir} onChange={(event) => setSettings({ ...settings, exportDir: event.target.value })} />
              <button type="button" className="secondary" onClick={() => void chooseDirectory('exportDir', '选择导出保存目录')}>选择目录</button>
            </div>
          </label>
          {directoryHint ? <p className="field-hint span-2">{directoryHint}</p> : null}
          <label className="span-2">Release 地址<input value={settings.releaseUrl} onChange={(event) => setSettings({ ...settings, releaseUrl: event.target.value })} /></label>
        </div>
        <div className="button-row right">
          <button className="secondary" onClick={props.onOpenRelease}>检查新版本</button>
          <button disabled={props.isClearingApiKey} className="danger" onClick={props.onClearApiKey}>清除 API Key</button>
          <button disabled={props.isSaving} onClick={props.onSave}>{props.isSaving ? '保存中…' : '保存设置'}</button>
        </div>
      </section>
    </div>
  );
}

function TimeInputs({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const [hour, minute] = timeParts(value);
  return (
    <div className="time-input-group">
      <span>时间</span>
      <div className="time-pair">
        <input aria-label="小时" type="number" min="0" max="23" value={hour} onChange={(event) => onChange(updateTimePart(value, 'hour', event.target.value))} />
        <span>:</span>
        <input aria-label="分钟" type="number" min="0" max="59" value={minute} onChange={(event) => onChange(updateTimePart(value, 'minute', event.target.value))} />
      </div>
    </div>
  );
}

function PendingImageGrid(props: {
  paths: string[];
  onAdd: () => void;
  onRemove: (index: number) => void;
}) {
  return (
    <div className="pending-images">
      {props.paths.map((path, index) => (
        <div className="pending-image" key={`${path}-${index}`}>
          <LocalImage path={path} alt="待添加图片" thumbnail />
          <button className="image-remove" onClick={() => props.onRemove(index)}>×</button>
        </div>
      ))}
      {props.paths.length < 4 ? <button className="image-add-tile" onClick={props.onAdd}>+</button> : null}
    </div>
  );
}

function EntryImageMosaic(props: {
  images: EntryImage[];
  pendingImageCount: number;
  onAdd: () => void;
  onDelete: (imageId: string) => Promise<unknown> | unknown;
}) {
  const [previewIndex, setPreviewIndex] = useState<number | null>(null);
  const preview = previewIndex === null ? null : props.images[previewIndex] ?? null;

  useEffect(() => {
    if (!preview) return;
    const originalOverflow = document.body.style.overflow;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setPreviewIndex(null);
      }
    };
    document.body.style.overflow = 'hidden';
    window.addEventListener('keydown', handleKeyDown);
    return () => {
      document.body.style.overflow = originalOverflow;
      window.removeEventListener('keydown', handleKeyDown);
    };
  }, [preview]);

  return (
    <>
      <div className={`image-gallery ${props.images.length === 0 ? 'empty' : ''}`}>
        {props.images.map((image, index) => {
          const storedThumbnail = image.thumbnailVersion >= 2 ? image.thumbnailPath : null;
          return (
            <button type="button" className="gallery-tile" key={image.id} onClick={() => setPreviewIndex(index)}>
              <LocalImage
                path={storedThumbnail ?? image.filePath}
                alt="日程图片"
                loading="lazy"
                draggable={false}
                thumbnail={!storedThumbnail}
              />
            </button>
          );
        })}
        {Array.from({ length: props.pendingImageCount }, (_, index) => (
          <div className="gallery-tile image-loading-tile" key={`loading-${index}`} role="status">
            <span className="image-loading">
              <span className="image-loading-spinner" aria-hidden="true" />
              <span>加载中</span>
            </span>
          </div>
        ))}
        {props.pendingImageCount === 0 && props.images.length === 0 ? (
          <button type="button" className="gallery-add" onClick={props.onAdd}>
            <span>+</span>
            <em>添加图片</em>
          </button>
        ) : null}
        {props.pendingImageCount === 0 && props.images.length > 0 && props.images.length < 4 ? (
          <button type="button" className="gallery-add small" onClick={props.onAdd}>+</button>
        ) : null}
      </div>
      {preview ? (
        createPortal(
          <div className="image-preview-backdrop" role="dialog" aria-modal="true" onClick={() => setPreviewIndex(null)}>
            <button
              type="button"
              className="image-preview-close"
              onClick={(event) => {
                event.stopPropagation();
                setPreviewIndex(null);
              }}
              aria-label="关闭预览"
            >
              ×
            </button>
            <button
              type="button"
              className="image-preview-delete"
              onClick={(event) => {
                event.stopPropagation();
                void Promise.resolve(props.onDelete(preview.id)).then(() => setPreviewIndex(null));
              }}
            >
              删除图片
            </button>
            <LocalImage
              path={preview.filePath}
              alt="日程大图"
              className="image-preview-image"
              onClick={(event) => event.stopPropagation()}
              draggable={false}
            />
          </div>,
          document.body,
        )
      ) : null}
    </>
  );
}

function EntryCard(props: {
  entry: Entry;
  onSave: EntrySaveHandler;
  onAddImages: (entryId: string, paths: string[]) => Promise<unknown> | unknown;
  onDeleteImage: (imageId: string) => Promise<unknown> | unknown;
}) {
  const { entry, onSave } = props;
  const [isEditing, setIsEditing] = useState(false);
  const [isSaving, setIsSaving] = useState(false);
  const [pendingImageCount, setPendingImageCount] = useState(0);
  const [draft, setDraft] = useState(entry);
  useEffect(() => setDraft(entry), [entry]);

  async function handleSave() {
    setIsSaving(true);
    try {
      const result = await Promise.resolve(onSave({
        ...draft,
        title: titleFromContent(draft.description),
        location: '',
        people: '',
        task: '',
        durationMinutes: null,
        userLocked: true,
      }));
      if (result !== null) setIsEditing(false);
    } finally {
      setIsSaving(false);
    }
  }

  async function handleAddImages() {
    const selected = await open({
      multiple: true,
      filters: [{ name: '图片', extensions: ['png', 'jpg', 'jpeg', 'webp', 'bmp'] }],
    });
    const paths = Array.isArray(selected) ? selected : typeof selected === 'string' ? [selected] : [];
    const remaining = Math.max(0, 4 - entry.images.length);
    const selectedPaths = paths.slice(0, remaining);
    if (selectedPaths.length === 0) return;
    setPendingImageCount(selectedPaths.length);
    try {
      await Promise.resolve(props.onAddImages(entry.id, selectedPaths));
    } finally {
      setPendingImageCount(0);
    }
  }

  if (isEditing) {
    return (
      <article className="entry-card editing">
        <div className="form-grid">
          <TimeInputs value={draft.fuzzyTime} onChange={(time) => setDraft({ ...draft, fuzzyTime: time })} />
          <label className="span-2">内容<textarea value={draft.description} onChange={(event) => setDraft({ ...draft, description: event.target.value })} /></label>
        </div>
        <div className="button-row right">
          <button disabled={isSaving} className="secondary" onClick={() => setIsEditing(false)}>取消</button>
          <button disabled={isSaving} onClick={handleSave}>{isSaving ? '保存中…' : '保存'}</button>
        </div>
      </article>
    );
  }

  return (
    <article className="entry-card">
      <div className="entry-head">
        <div className="time-pill">{entry.fuzzyTime}</div>
        <button type="button" className="secondary compact-button" onClick={() => setIsEditing(true)}>编辑</button>
      </div>
      <div className="entry-copy">
        <p>{entry.description}</p>
      </div>
      <EntryImageMosaic
        images={entry.images}
        pendingImageCount={pendingImageCount}
        onAdd={handleAddImages}
        onDelete={props.onDeleteImage}
      />
    </article>
  );
}

function Empty({ text }: { text: string }) {
  return <div className="empty-state">{text}</div>;
}
