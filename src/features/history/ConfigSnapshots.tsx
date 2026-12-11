import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { ChangePreview, ConfigContent, ConfigEdit, ConfigRecord, FileDiff, RecoveryReport, SnapshotRecord } from '../../lib/contracts';

const statuses: Record<string, string> = { unchanged: 'Без изменений', modified: 'Изменён', added: 'Добавлен', removed: 'Удалён', permissions: 'Изменены права', symlink: 'Симлинк', unreadable: 'Не прочитан' };
const mode = (value: number | null) => value === null ? 'нет' : value.toString(8).padStart(3, '0');
type Comparison = { snapshot: SnapshotRecord; files: FileDiff[] | null; error?: string };

export function ChangePreviewDialog({ preview, close, apply, busy, error }: { preview: ChangePreview; close: () => void; apply: () => void; busy: boolean; error: string }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  const unavailable = preview.files.some(file => file.diff === null || file.binary);
  return <dialog ref={dialog} className="snapshot-dialog" aria-label="Проверка изменений" onCancel={event => { event.preventDefault(); if (!busy) close(); }}>
    <header><div><h2>Проверка изменений</h2><p>{preview.files.length} файл перед применением</p></div><button onClick={close} disabled={busy} aria-label="Закрыть проверку">Закрыть</button></header>
    <div className="comparison-body">
      {error && <p role="alert">{error}</p>}
      {unavailable && <p>Просмотр изменений недоступен для большого или двоичного файла. Применение заблокировано.</p>}
      {preview.files.map(file => <section className="file-comparison" key={file.path}>
        <div className="file-comparison-heading"><code>{file.path}</code><span>Будет изменён</span></div>
        {file.diff && <pre aria-label={`Изменения ${file.path}`}>{file.diff.split('\n').map((line, i) => <span key={i} className={line.startsWith('+') ? 'diff-add' : line.startsWith('-') ? 'diff-remove' : line.startsWith('@@') ? 'diff-hunk' : ''}>{line}{'\n'}</span>)}</pre>}
        {file.binary && <p className="history-note">Двоичный файл</p>}
      </section>)}
      <div className="preview-actions"><button onClick={close} disabled={busy}>Отмена</button><button onClick={apply} disabled={busy || unavailable}>Применить</button></div>
    </div>
  </dialog>;
}

function SnapshotComparison({ comparison, close }: { comparison: Comparison; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  return <dialog ref={dialog} className="snapshot-dialog" aria-label="Сравнение снимка" onCancel={event => { event.preventDefault(); close(); }}>
    <header><div><h2>{comparison.snapshot.label}</h2><p>Снимок и текущие файлы</p></div><button onClick={close} aria-label="Закрыть сравнение" autoFocus>Закрыть</button></header>
    <div className="comparison-body">
      {comparison.error ? <p role="alert">{comparison.error}</p> : comparison.files === null ? <p>Чтение файлов…</p> : comparison.files.map(file => <section className="file-comparison" key={file.path}>
        <div className="file-comparison-heading"><code>{file.path}</code><span>{statuses[file.status] || file.status}</span></div>
        {file.before_mode !== file.after_mode && <p className="history-note">Права: {mode(file.before_mode)} → {mode(file.after_mode)}</p>}
        {file.binary && <p className="history-note">Двоичный файл</p>}
        {file.message && <p className="history-note">{file.message}</p>}
        {file.diff && <pre aria-label={`Различия ${file.path}`}>{file.diff.split('\n').map((line, i) => <span key={i} className={line.startsWith('+') ? 'diff-add' : line.startsWith('-') ? 'diff-remove' : line.startsWith('@@') ? 'diff-hunk' : ''}>{line}{'\n'}</span>)}</pre>}
      </section>)}
    </div>
  </dialog>;
}

export function ConfigSnapshots({ appId }: { appId: string }) {
  const [data, setData] = useState<{ configs: ConfigRecord[]; snapshots: SnapshotRecord[] } | null>(null);
  const [path, setPath] = useState('');
  const [label, setLabel] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [comparison, setComparison] = useState<Comparison | null>(null);
  const [editorConfigId, setEditorConfigId] = useState<number | null>(null);
  const [editor, setEditor] = useState<ConfigContent | null>(null);
  const [editorText, setEditorText] = useState('');
  const [preview, setPreview] = useState<ChangePreview | null>(null);
  const [editorBusy, setEditorBusy] = useState(false);
  const [applied, setApplied] = useState('');
  const [recoveryErrors, setRecoveryErrors] = useState<string[]>([]);
  const scope = useRef(0);
  const comparisonRequest = useRef(0);

  async function load(epoch: number) {
    const [configs, snapshots] = await Promise.all([
      invoke<ConfigRecord[]>('list_configs', { appId }),
      invoke<SnapshotRecord[]>('list_snapshots', { appId }),
    ]);
    if (scope.current === epoch) {
      setData({ configs, snapshots });
      setEditorConfigId(currentId => currentId && configs.some(config => config.id === currentId) ? currentId : configs[0]?.id || null);
      if (configs.length > 0) {
        void invoke<RecoveryReport>('recover_transactions', {}).then(report => {
          if (scope.current === epoch) setRecoveryErrors(report?.conflicts ?? []);
        }, err => { if (scope.current === epoch) setRecoveryErrors([String(err)]); });
      }
    }
  }
  useEffect(() => {
    const epoch = ++scope.current;
    setData(null); setError(''); setPath(''); setLabel(''); setBusy(false); setEditorBusy(false); setRecoveryErrors([]); setComparison(null); setEditor(null); setEditorText(''); setEditorConfigId(null); setPreview(null); setApplied('');
    void load(epoch).catch(err => { if (scope.current === epoch) setError(String(err)); });
    return () => { ++scope.current; ++comparisonRequest.current; };
  }, [appId]);

  useEffect(() => {
    if (editorConfigId === null) { setEditor(null); return; }
    const epoch = scope.current;
    let active = true;
    setEditor(null); setApplied('');
    invoke<ConfigContent>('read_config', { configId: editorConfigId }).then(content => {
      if (active && scope.current === epoch) { setEditor(content); setEditorText(content.contents); }
    }, error => { if (active && scope.current === epoch) setError(String(error)); });
    return () => { active = false; };
  }, [editorConfigId]);

  async function mutate(command: 'register_config' | 'create_snapshot') {
    const epoch = scope.current;
    setBusy(true); setError('');
    try {
      await invoke<number>(command, command === 'register_config' ? { appId, path } : { appId, label: label.trim() });
      if (scope.current !== epoch) return;
      if (command === 'register_config') setPath(''); else setLabel('');
      await load(epoch);
    } catch (err) { if (scope.current === epoch) setError(String(err)); }
    finally { if (scope.current === epoch) setBusy(false); }
  }
  async function compare(snapshot: SnapshotRecord) {
    const epoch = scope.current;
    const request = ++comparisonRequest.current;
    setComparison({ snapshot, files: null });
    try {
      const files = await invoke<FileDiff[]>('diff_snapshot', { snapshotId: snapshot.id });
      if (scope.current === epoch && comparisonRequest.current === request) setComparison({ snapshot, files });
    } catch (err) {
      if (scope.current === epoch && comparisonRequest.current === request) setComparison({ snapshot, files: null, error: String(err) });
    }
  }

  async function prepare() {
    if (!editor || editorText === editor.contents) return;
    const epoch = scope.current;
    setEditorBusy(true); setError(''); setApplied('');
    try {
      const edits: ConfigEdit[] = [{ config_id: editor.id, contents: editorText, expected_hash: editor.hash, expected_mode: editor.mode }];
      const next = await invoke<ChangePreview>('prepare_changes', { edits });
      if (scope.current === epoch) setPreview(next);
    } catch (err) { if (scope.current === epoch) setError(String(err)); }
    finally { if (scope.current === epoch) setEditorBusy(false); }
  }

  async function apply() {
    if (!preview || editorBusy || preview.files.some(file => file.diff === null || file.binary)) return;
    const epoch = scope.current;
    setEditorBusy(true); setError('');
    try {
      await invoke('apply_changes', { previewId: preview.id });
      if (scope.current !== epoch) return;
      setPreview(null); setApplied('Изменения применены');
      if (editorConfigId !== null) {
        const content = await invoke<ConfigContent>('read_config', { configId: editorConfigId });
        if (scope.current === epoch) { setEditor(content); setEditorText(content.contents); }
      }
    } catch (err) { if (scope.current === epoch) setError(String(err)); }
    finally { if (scope.current === epoch) setEditorBusy(false); }
  }

  return <section className="config-snapshots" aria-label="Файлы и снимки">
    <h3>Файлы и снимки</h3>
    {error && !preview && <p className="snapshot-error" role="alert">{error}</p>}
    {recoveryErrors.map(message => <p role="alert" key={message}>{message}</p>)}
    <form onSubmit={event => { event.preventDefault(); void mutate('register_config'); }}>
      <input aria-label="Путь к конфигу" placeholder="Абсолютный путь к файлу" value={path} onChange={event => setPath(event.target.value)} disabled={busy || !data} />
      <button disabled={busy || !data || !path.trim()}>Добавить файл</button>
    </form>
    {data?.configs.length ? <ul className="config-paths">{data.configs.map(config => <li key={config.id}><button disabled={editorBusy || preview !== null} className={editorConfigId === config.id ? 'active' : ''} onClick={() => { setError(''); setEditorConfigId(config.id); }}><code title={config.path}>{config.path}</code></button></li>)}</ul> : <p className="history-note">Добавьте файлы для снимков</p>}
    {editor && <section className="config-editor" aria-label="Редактор конфига">
      <label htmlFor="config-content">{editor.path}</label>
      <textarea id="config-content" aria-label="Содержимое конфига" value={editorText} onChange={event => { setEditorText(event.target.value); setApplied(''); }} disabled={editorBusy} spellCheck={false} />
      <div className="editor-actions"><button onClick={() => void prepare()} disabled={editorBusy || editorText === editor.contents}>Проверить изменения</button>{applied && <span role="status">{applied}</span>}</div>
    </section>}
    <form onSubmit={event => { event.preventDefault(); void mutate('create_snapshot'); }}>
      <input aria-label="Название снимка" placeholder="Название снимка" maxLength={120} value={label} onChange={event => setLabel(event.target.value)} disabled={busy || !data?.configs.length} />
      <button aria-label="Создать снимок" disabled={busy || !data?.configs.length || !label.trim()}>Сохранить снимок</button>
    </form>
    <ul className="snapshot-list">{data?.snapshots.map(snapshot => <li key={snapshot.id}><button aria-label={`Сравнить ${snapshot.label}`} onClick={() => void compare(snapshot)}><span>{snapshot.label}</span><time dateTime={snapshot.created_at}>{new Date(snapshot.created_at).toLocaleDateString('ru-RU')}</time></button></li>)}</ul>
    {data && data.snapshots.length === 0 && <p className="history-note">Снимков пока нет</p>}
    {!data && !error && <p className="history-note">Загрузка…</p>}
    {comparison && <SnapshotComparison comparison={comparison} close={() => { ++comparisonRequest.current; setComparison(null); }} />}
    {preview && <ChangePreviewDialog preview={preview} busy={editorBusy} error={error} close={() => setPreview(null)} apply={() => void apply()} />}
  </section>;
}
