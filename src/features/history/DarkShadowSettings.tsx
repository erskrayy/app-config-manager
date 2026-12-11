import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { ChangePreview, DarkShadowEdit, DarkShadowFile, DarkShadowFieldSpec, DarkShadowSettings as Settings, RecoveryReport } from '../../lib/contracts';
import { ChangePreviewDialog } from './ChangePreviewDialog';

type JsonObject = Record<string, unknown>;
function parse(file: DarkShadowFile): JsonObject {
  const value: unknown = JSON.parse(file.contents ?? 'null');
  if (!value || Array.isArray(value) || typeof value !== 'object') throw new Error('Ожидается JSON-объект');
  return value as JsonObject;
}
function at(value: JsonObject, path: string): unknown {
  return path.split('.').reduce<unknown>((current, key) => current && typeof current === 'object' && Object.hasOwn(current, key) ? (current as JsonObject)[key] : undefined, value);
}
function supported(field: DarkShadowFieldSpec, value: unknown) {
  if (field.kind === 'boolean') return typeof value === 'boolean';
  if (field.kind === 'integer' || field.kind === 'number') return value === null || typeof value === 'number';
  return typeof value === 'string';
}
function valid(field: DarkShadowFieldSpec, value: unknown) {
  if (field.kind === 'boolean') return typeof value === 'boolean';
  if (field.kind === 'text') return typeof value === 'string';
  if (field.kind === 'select') return typeof value === 'string' && field.options.includes(value);
  return typeof value === 'number' && Number.isFinite(value) && (field.kind !== 'integer' || Number.isInteger(value)) && (field.min === null || value >= field.min) && (field.max === null || value <= field.max);
}
function compatible(file: DarkShadowFile, fields: DarkShadowFieldSpec[]) {
  try {
    const original = parse(file);
    return fields.every(field => {
      const value = at(original, field.path);
      return value === undefined || valid(field, value);
    });
  } catch { return false; }
}

export function DarkShadowSettings() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [drafts, setDrafts] = useState<Record<string, JsonObject>>({});
  const [preview, setPreview] = useState<ChangePreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [conflicts, setConflicts] = useState<string[]>([]);
  const [monitors, setMonitors] = useState<string[]>([]);
  const [applied, setApplied] = useState('');
  const [reloadAsk, setReloadAsk] = useState(false);
  const [reloadStatus, setReloadStatus] = useState('');
  const [reloadBusy, setReloadBusy] = useState(false);
  useEffect(() => {
    let active = true;
    void Promise.all([
      invoke<Settings>('darkshadow_settings'),
      invoke<RecoveryReport>('recover_transactions'),
      invoke<string[]>('darkshadow_monitors').catch(() => []),
    ]).then(([next, recovery, detectedMonitors]) => {
      if (active) { setSettings(next); setConflicts(recovery.conflicts); setMonitors(detectedMonitors); }
    }, err => { if (active) setError(String(err)); });
    return () => { active = false; };
  }, []);

  function change(file: DarkShadowFile, field: DarkShadowFieldSpec, value: unknown) {
    setDrafts(current => {
      const next = structuredClone(current[file.kind] ?? parse(file));
      const keys = field.path.split('.');
      let parent = next;
      for (const key of keys.slice(0, -1)) parent = parent[key] as JsonObject;
      parent[keys[keys.length - 1]] = value;
      return { ...current, [file.kind]: next };
    });
    setApplied('');
  }
  let invalidDraft = false;
  const edits: DarkShadowEdit[] = settings?.files.flatMap(file => {
    const draft = drafts[file.kind];
    if (!draft || file.hash === null || file.mode === null) return [];
    let original: JsonObject;
    try { original = parse(file); } catch { return []; }
    if (JSON.stringify(draft) === JSON.stringify(original)) return [];
    const fields = settings.schemas.find(schema => schema.kind === file.kind)?.fields ?? [];
    if (fields.some(field => {
      const value = at(draft, field.path);
      return value !== undefined && !valid(field, value);
    })) invalidDraft = true;
    return [{ kind: file.kind, contents: JSON.stringify(draft, null, 2) + '\n', expected_hash: file.hash, expected_mode: file.mode }];
  }) ?? [];

  async function prepare() {
    setBusy(true); setError(''); setApplied('');
    try { setPreview(await invoke<ChangePreview>('prepare_darkshadow_changes', { edits })); }
    catch (err) { setError(String(err)); }
    finally { setBusy(false); }
  }
  async function apply() {
    if (!preview || busy || preview.files.some(file => !file.diff || file.binary)) return;
    setBusy(true); setError('');
    try {
      await invoke('apply_changes', { previewId: preview.id });
      setPreview(null); setDrafts({}); setSettings(null);
      setSettings(await invoke<Settings>('darkshadow_settings'));
      setApplied('Изменения применены');
    } catch (err) { setError(String(err)); }
    finally { setBusy(false); }
  }
  async function restartShell() {
    setReloadBusy(true); setError(''); setReloadStatus('');
    try {
      setReloadStatus(await invoke<string>('restart_darkshadow_shell'));
      setReloadAsk(false);
    } catch (err) { setError(String(err)); }
    finally { setReloadBusy(false); }
  }

  return <section className="darkshadow-settings" aria-label="Настройки DarkShadow">
    <h3>Настройки DarkShadow</h3>
    {settings?.detection.version && <p>Версия: <code>{settings.detection.version}</code></p>}
    <p className="history-note">Неизвестные ключи сохраняются. screens.json, bar.json и desktop.json оболочка читает сама, без перезапуска. Перезапуск нужен после структурных изменений: новые файлы, QML или список приложений.</p>
    <div className="shell-restart">
      {reloadAsk ? <div role="alert">
        <p>Меню и панели закроются на несколько секунд и появятся снова. Несохранённые формы останутся здесь. Перезапустить оболочку?</p>
        <button disabled={reloadBusy} onClick={() => void restartShell()}>Да, перезапустить</button>
        <button disabled={reloadBusy} onClick={() => setReloadAsk(false)}>Отмена</button>
      </div> : <button disabled={reloadBusy} onClick={() => { setReloadStatus(''); setReloadAsk(true); }}>Перезапустить оболочку</button>}
      {reloadStatus && <p role="status">{reloadStatus}</p>}
    </div>
    {error && !preview && <p role="alert">{error}</p>}
    {conflicts.map(message => <p role="alert" key={message}>{message}</p>)}
    {settings?.detection.errors.map(message => <p role="alert" key={message}>{message}</p>)}
    {settings && !settings.detection.capabilities.schema_supported && <p role="alert">Версия схемы не поддерживается формами. JSON-файлы доступны только через текстовый редактор.</p>}
    {settings?.files.map(file => {
      if (!file.editable) return <p className="history-note" key={file.kind}><code>{file.path}</code> · {file.error ?? (file.exists ? file.format === 'version' ? 'Версия (только чтение)' : 'Только текстовый редактор — добавьте путь ниже' : 'Не найден')}</p>;
      if (file.error || !file.exists) return <p key={file.kind} role={file.error ? 'alert' : undefined}>{file.path}: {file.error ?? 'Не найден'}</p>;
      if (!settings.detection.capabilities.schema_supported) return <p className="history-note" key={file.kind}><code>{file.path}</code> · Только текстовый редактор</p>;
      let original: JsonObject;
      try { original = parse(file); }
      catch { return <p key={file.kind} role="alert">Неверный JSON: {file.path}. Используйте текстовый редактор.</p>; }
      const value = drafts[file.kind] ?? original;
      const fields = settings.schemas.find(schema => schema.kind === file.kind)?.fields ?? [];
      if (!compatible(file, fields)) return <p key={file.kind} role="alert">Схема файла не поддерживается формой: {file.path}. Откройте его в текстовом редакторе.</p>;
      return <fieldset key={file.kind} disabled={busy || preview !== null}>
        <legend>{file.path.split('/').pop()}</legend>
        {fields.map(field => {
          const current = at(value, field.path);
          if (!supported(field, current)) return null;
          return <label key={field.path}>{field.label}{field.kind === 'boolean'
            ? <input type="checkbox" aria-label={field.label} checked={Boolean(current)} onChange={event => change(file, field, event.target.checked)} />
            : field.kind === 'select' || (file.kind === 'screens' && field.path === 'main' && monitors.length > 0)
              ? <select aria-label={field.label} value={String(current)} onChange={event => change(file, field, event.target.value)}>{Array.from(new Set([String(current), ...(file.kind === 'screens' && field.path === 'main' ? monitors : field.options)])).map(option => <option key={option}>{option}</option>)}</select>
              : <input aria-label={field.label} type={field.kind === 'text' ? 'text' : 'number'} step={field.kind === 'integer' ? 1 : 'any'} min={field.min ?? undefined} max={field.max ?? undefined} value={String(current ?? '')} onChange={event => change(file, field, field.kind === 'text' ? event.target.value : event.target.value === '' ? null : Number(event.target.value))} />}</label>;
        })}
        <p className="history-note">Показаны только существующие поля поддерживаемого типа.</p>
      </fieldset>;
    })}
    <button disabled={busy || !settings?.detection.capabilities.json_forms || edits.length === 0 || invalidDraft || preview !== null} onClick={() => void prepare()}>Проверить настройки</button>
    {applied && <p role="status">{applied}</p>}
    {preview && <ChangePreviewDialog preview={preview} busy={busy} error={error} close={() => setPreview(null)} apply={() => void apply()} />}
  </section>;
}
